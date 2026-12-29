//! Voice: push-to-talk listening (ASR) and speaking (TTS), on-device with
//! sherpa-onnx. Models download on first use (see `voice-models.lock.json`).
//!
//! Events to the UI:
//! - `voice-state`: "idle" | "listening" | "transcribing"
//! - `voice-transcript`: what the user said (the UI sends it as a chat message)
//! - `voice-speaking`: bool, `voice-level`: 0..1 every 50 ms (mouth)
//! - `voice-error`: { kind, detail }, `voice-unsupported`: sentence text
//! - `voice-download`: { id, done, total }

pub mod call;
pub mod commands;
pub mod engines;
pub mod gemini_asr;
pub mod gemini_tts;
mod hearing;
pub mod mic;
pub mod models;
pub mod sentences;
pub mod speaker;

use engines::{Asr, ElevenLabs, SherpaTts, Tts};
use serde::{Deserialize, Serialize};
use speaker::{Speaker, SpeakerEvent};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Keychain entry name for the ElevenLabs key (same store as LLM keys).
const ELEVEN_KEY: &str = "elevenlabs";
/// Shorter than this is a mis-press, not speech.
const MIN_SPEECH_SECONDS: f32 = 0.3;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct VoiceSettings {
    /// Read replies aloud.
    pub speak: bool,
    /// Catalog id of the speech recognizer.
    pub asr_model: String,
    /// Catalog id of the voice, "elevenlabs", or "" for none.
    pub tts_voice: String,
    /// Speaker number inside multi-voice models.
    pub speaker: i32,
    pub speed: f32,
    /// Language hint for recognizers that take one ("" = auto).
    pub language: String,
    /// Hold to talk, e.g. "Ctrl+Alt+Space".
    pub shortcut: String,
    pub eleven_voice_id: String,
    /// Microphone name ("" = Windows default).
    pub mic: String,
    /// Her speaking volume, 0..1.
    pub volume: f32,
    /// Voice for Lao sentences: "gemini" (cloud, Gemini key) or "" (Lao stays text).
    pub lao_voice: String,
    /// Gemini prebuilt voice name, e.g. "Leda".
    pub gemini_voice: String,
    pub gemini_tts_model: String,
    /// Who turns speech into text: "gemini" (cloud, Gemini key; the local model
    /// writes Lao in other scripts) or "" (the local model only).
    pub lao_asr: String,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            speak: true,
            asr_model: "omnilingual-300m".into(),
            tts_voice: "kitten-en".into(),
            speaker: 0,
            speed: 1.0,
            language: String::new(),
            shortcut: "Ctrl+Alt+Space".into(),
            eleven_voice_id: String::new(),
            mic: String::new(),
            volume: 1.0,
            lao_voice: "gemini".into(),
            gemini_voice: gemini_tts::DEFAULT_VOICE.into(),
            gemini_tts_model: gemini_tts::DEFAULT_MODEL.into(),
            lao_asr: "gemini".into(),
        }
    }
}

pub struct VoiceState {
    root: PathBuf,
    settings: Mutex<VoiceSettings>,
    mic: mic::Mic,
    speaker: Speaker,
    asr: Mutex<Option<Arc<Asr>>>,
    listening: AtomicBool,
    downloading: Mutex<HashSet<String>>,
    http: reqwest::Client,
    /// Quiet mode: replies aren't read aloud.
    quiet: AtomicBool,
}

#[derive(Serialize, Clone)]
struct VoiceError {
    kind: &'static str,
    detail: String,
}

fn emit_error(app: &AppHandle, kind: &'static str, detail: impl Into<String>) {
    let _ = app.emit("voice-error", VoiceError { kind, detail: detail.into() });
}

impl VoiceState {
    pub fn new(app: &AppHandle, data_dir: &std::path::Path) -> Self {
        let settings: VoiceSettings = crate::settings::load_or_migrate(app, "voice", "voice.json");
        let ev_app = app.clone();
        let speaker = Speaker::new(Arc::new(move |ev| {
            let _ = match ev {
                SpeakerEvent::Speaking(b) => ev_app.emit("voice-speaking", b),
                SpeakerEvent::Level(l) => ev_app.emit("voice-level", l),
                SpeakerEvent::Unsupported(t) => ev_app.emit("voice-unsupported", t),
                SpeakerEvent::Error(e) => {
                    match e.strip_prefix(gemini_tts::ERR_PREFIX) {
                        Some(kind) => emit_error(&ev_app, "lao_voice", kind),
                        None => emit_error(&ev_app, "tts", e),
                    }
                    Ok(())
                }
            };
        }));
        speaker.set_volume(settings.volume);
        Self {
            root: data_dir.join("models"),
            settings: Mutex::new(settings),
            mic: mic::Mic::new(),
            speaker,
            asr: Mutex::new(None),
            listening: AtomicBool::new(false),
            downloading: Mutex::new(HashSet::new()),
            http: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(10))
                .tcp_keepalive(std::time::Duration::from_secs(30))
                .pool_idle_timeout(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
            quiet: AtomicBool::new(crate::settings::general(app).quiet),
        }
    }

    pub fn set_quiet(&self, quiet: bool) {
        self.quiet.store(quiet, Ordering::SeqCst);
        if quiet {
            self.speaker.stop();
        }
    }

    pub fn settings(&self) -> VoiceSettings {
        self.settings.lock().unwrap().clone()
    }

    /// The recognizer for the current settings, loading it if needed (slow: seconds).
    fn asr(&self) -> anyhow::Result<Arc<Asr>> {
        let s = self.settings();
        let mut slot = self.asr.lock().unwrap();
        if let Some(a) = slot.as_ref().filter(|a| a.id == s.asr_model) {
            return Ok(a.clone());
        }
        let entry = models::find(&s.asr_model)
            .ok_or_else(|| anyhow::anyhow!("unknown speech model {}", s.asr_model))?;
        if !models::is_installed(&self.root, entry) {
            anyhow::bail!("asr_missing");
        }
        let asr = Arc::new(Asr::load(entry, &models::model_dir(&self.root, entry), &s.language)?);
        *slot = Some(asr.clone());
        Ok(asr)
    }

    /// Load (or unload) the voices for the current settings: the main voice,
    /// plus Gemini for Lao sentences.
    fn load_voice(&self) -> anyhow::Result<()> {
        let s = self.settings();
        let lao: Option<Arc<dyn Tts>> = match (s.lao_voice.as_str(), crate::brain::secrets::get("gemini")) {
            ("gemini", Some(key)) => Some(Arc::new(gemini_tts::GeminiTts::new(
                self.http.clone(),
                key,
                &s.gemini_tts_model,
                &s.gemini_voice,
            ))),
            _ => None,
        };
        // The main voice failing to load mustn't take the Lao voice down with it.
        let main = self.load_main_voice(&s);
        let voice: Option<Arc<dyn Tts>> = match (&lao, main.as_ref().ok().cloned().flatten()) {
            (None, None) => None,
            (None, Some(m)) => Some(m),
            (lao, main) => Some(Arc::new(gemini_tts::MixedTts { lao: lao.clone(), main })),
        };
        self.speaker.set_voice(voice);
        main.map(|_| ())
    }

    fn load_main_voice(&self, s: &VoiceSettings) -> anyhow::Result<Option<Arc<dyn Tts>>> {
        Ok(match s.tts_voice.as_str() {
            "" => None,
            "elevenlabs" => {
                let key = crate::brain::secrets::get(ELEVEN_KEY)
                    .ok_or_else(|| anyhow::anyhow!("no ElevenLabs key"))?;
                if s.eleven_voice_id.trim().is_empty() {
                    anyhow::bail!("no ElevenLabs voice id");
                }
                Some(Arc::new(ElevenLabs {
                    http: self.http.clone(),
                    key,
                    voice_id: s.eleven_voice_id.trim().to_string(),
                }))
            }
            id => {
                let entry = models::find(id).ok_or_else(|| anyhow::anyhow!("unknown voice {id}"))?;
                if !models::is_installed(&self.root, entry) {
                    return Ok(None);
                }
                let dir = models::model_dir(&self.root, entry);
                Some(Arc::new(SherpaTts::load(entry, &dir, s.speaker, s.speed)?))
            }
        })
    }
}

/// Create the voice state, load models in the background, register the hotkey.
pub fn setup(app: &AppHandle) -> anyhow::Result<()> {
    let dir = app.path().app_data_dir()?;
    app.manage(VoiceState::new(app, &dir));
    reload_voice(app);
    let shortcut = app.state::<VoiceState>().settings().shortcut;
    if let Err(e) = register_shortcut(app, None, &shortcut) {
        eprintln!("push-to-talk shortcut {shortcut}: {e}");
    }
    Ok(())
}

pub(crate) fn reload_voice(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = app.state::<VoiceState>().load_voice() {
            emit_error(&app, "tts", e.to_string());
        }
    });
}

fn register_shortcut(app: &AppHandle, old: Option<&str>, new: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old.filter(|o| !o.is_empty()) {
        let _ = gs.unregister(old);
    }
    if new.trim().is_empty() {
        return Ok(());
    }
    gs.register(new.trim()).map_err(|e| e.to_string())
}

/// Silence any speech now (used by the stop key).
pub fn stop_speaking(v: &VoiceState) {
    v.speaker.stop();
}

/// Global-shortcut plugin handler: hold = listen, release = transcribe.
pub fn on_shortcut(app: &AppHandle, state: ShortcutState) {
    match state {
        ShortcutState::Pressed => ptt_down(app),
        ShortcutState::Released => ptt_up(app),
    }
}

fn ptt_down(app: &AppHandle) {
    // In a call the mic is already open and listening.
    if call::CALL_GEN.load(Ordering::SeqCst) % 2 == 1 {
        return;
    }
    let v = app.state::<VoiceState>();
    if v.listening.swap(true, Ordering::SeqCst) {
        return; // key repeat
    }
    v.speaker.stop(); // barge-in
    let s = v.settings();
    if !v.can_hear() {
        v.listening.store(false, Ordering::SeqCst);
        emit_error(app, "asr_missing", s.asr_model);
        return;
    }
    if let Err(e) = v.mic.start(&s.mic) {
        v.listening.store(false, Ordering::SeqCst);
        emit_error(app, "mic", e.to_string());
        return;
    }
    let _ = app.emit("voice-state", "listening");
    // Warm the recognizer up while the user talks.
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app2.state::<VoiceState>().warm_up();
    });
}

fn ptt_up(app: &AppHandle) {
    let v = app.state::<VoiceState>();
    if !v.listening.swap(false, Ordering::SeqCst) {
        return;
    }
    let samples = v.mic.stop();
    if (samples.len() as f32) < mic::RATE as f32 * MIN_SPEECH_SECONDS {
        let _ = app.emit("voice-state", "idle");
        return;
    }
    let _ = app.emit("voice-state", "transcribing");
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let v = app.state::<VoiceState>();
        let result = v.transcribe(&app, &samples);
        let _ = app.emit("voice-state", "idle");
        match result {
            Ok(text) if !text.is_empty() => {
                let _ = app.emit("voice-transcript", text);
            }
            Ok(_) => emit_error(&app, "heard_nothing", ""),
            Err(e) if e.to_string() == "asr_missing" => emit_error(&app, "asr_missing", ""),
            Err(e) => emit_error(&app, "asr", e.to_string()),
        }
    });
}

// ------------------------------------------------------------------ chat hook

/// Speaks a streaming chat reply sentence by sentence.
pub struct ReplySpeech {
    app: AppHandle,
    sentencer: Mutex<sentences::Sentencer>,
    active: bool,
    queued: AtomicBool,
}

impl ReplySpeech {
    pub fn begin(app: &AppHandle) -> Self {
        let active = app.try_state::<VoiceState>().is_some_and(|v| {
            v.speaker.stop(); // a new message interrupts the old answer
            // In a call she always answers out loud.
            let in_call = call::CALL_GEN.load(Ordering::SeqCst) % 2 == 1;
            (v.settings().speak || in_call) && v.speaker.has_voice() && !v.quiet.load(Ordering::SeqCst)
        });
        Self { app: app.clone(), sentencer: Mutex::default(), active, queued: AtomicBool::new(false) }
    }

    pub fn push(&self, visible: &str) {
        if !self.active {
            return;
        }
        let done = self.sentencer.lock().unwrap().push(visible);
        let v = self.app.state::<VoiceState>();
        for s in done {
            self.queued.store(true, Ordering::SeqCst);
            v.speaker.say(s);
        }
    }

    pub fn finish(&self) {
        if !self.active {
            return;
        }
        if let Some(s) = self.sentencer.lock().unwrap().finish() {
            self.queued.store(true, Ordering::SeqCst);
            self.app.state::<VoiceState>().speaker.say(s);
        }
    }

    /// Whether any of the reply was sent to the voice.
    pub fn spoke(&self) -> bool {
        self.queued.load(Ordering::SeqCst)
    }

    /// Stop talking (e.g. the request failed halfway).
    pub fn cancel(&self) {
        if self.active {
            self.app.state::<VoiceState>().speaker.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sherpa_links() {
        // An empty config fails to load, but proves the native libs link.
        let tts = sherpa_onnx::OfflineTts::create(&Default::default());
        assert!(tts.is_none());
    }

    /// Downloads the default models into the app data folder (the same place
    /// the app uses), then: TTS a sentence → resample → ASR it back.
    /// `cargo test --lib real_voice -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_voice() {
        use super::engines::{Asr, SherpaTts, Tts};
        use super::models;
        let root = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.blackcat.app").join("models");
        let http = reqwest::Client::new();
        let s = super::VoiceSettings::default();
        let mut dirs = Vec::new();
        for id in [&s.tts_voice, &s.asr_model] {
            let e = models::find(id).unwrap();
            let t = std::time::Instant::now();
            let dir = tauri::async_runtime::block_on(models::ensure(&http, &root, e, |d, t| {
                if d % (32 << 20) < 65536 { println!("  {id}: {} / {} MB", d >> 20, t >> 20); }
            }))
            .unwrap();
            println!("{id} ready in {:?} at {}", t.elapsed(), dir.display());
            dirs.push((e, dir));
        }
        let (tts_e, tts_dir) = &dirs[0];
        let t = std::time::Instant::now();
        let tts = SherpaTts::load(tts_e, tts_dir, s.speaker, 1.0).unwrap();
        println!("tts loaded in {:?}", t.elapsed());
        let text = "Hello, my name is Black Cat. Nice to meet you.";
        // (Kitten: fast enough to keep up with the reply on a laptop CPU.)
        let t = std::time::Instant::now();
        let audio = tts.synth(text).unwrap();
        let secs = audio.samples.len() as f32 / audio.rate as f32;
        println!("synth {secs:.2}s of audio @{} Hz in {:?}", audio.rate, t.elapsed());
        assert!(secs > 1.0);
        assert!(!tts.can_say("ສະບາຍດີ"));

        let (asr_e, asr_dir) = &dirs[1];
        let t = std::time::Instant::now();
        let asr = Asr::load(asr_e, asr_dir, "").unwrap();
        println!("asr loaded in {:?}", t.elapsed());
        let pcm = super::mic::resample(&audio.samples, audio.rate, super::mic::RATE);
        let t = std::time::Instant::now();
        let heard = asr.transcribe(&pcm);
        println!("asr in {:?}: {heard:?}", t.elapsed());
        let h = heard.to_lowercase();
        assert!(h.contains("hello") || h.contains("name") || h.contains("meet"), "{heard}");
    }

    #[test]
    fn default_models_exist_in_catalog() {
        let s = super::VoiceSettings::default();
        assert!(super::models::find(&s.asr_model).is_some());
        assert!(super::models::find(&s.tts_voice).is_some());
    }
}
