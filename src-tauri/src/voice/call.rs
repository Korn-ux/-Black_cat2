//! Call mode: hands-free conversation. The mic stays open; a voice activity
//! detector (Silero VAD) cuts out each thing the user says; it is transcribed
//! and sent like a typed message. While she is thinking or speaking, the mic
//! audio is dropped (half-duplex), so she doesn't hear herself through the
//! speakers. Events: `call-state` = "off" | "listening" | "hearing" | "busy".

use super::{emit_error, models, VoiceState};
use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How often the mic is read.
const TICK: Duration = Duration::from_millis(100);
/// Silero works on 512-sample windows at 16 kHz.
const WINDOW: usize = 512;
/// Shorter than this is a cough or a click, not speech.
const MIN_UTTERANCE_S: f32 = 0.4;
/// Wait briefly after Black Cat stops speaking before listening again so speaker
/// echo does not immediately re-trigger VAD.
const ECHO_COOLDOWN: Duration = Duration::from_millis(350);

/// Bumped on every start/stop; a loop from an older call ends itself.
pub static CALL_GEN: AtomicU64 = AtomicU64::new(0);

pub fn is_on(gen: u64) -> bool {
    gen % 2 == 1 && CALL_GEN.load(Ordering::SeqCst) == gen
}

fn vad(model: &str) -> Option<VoiceActivityDetector> {
    let cfg = VadModelConfig {
        silero_vad: SileroVadModelConfig {
            model: Some(model.to_string()),
            threshold: 0.5,
            min_silence_duration: 0.9,
            min_speech_duration: 0.25,
            window_size: WINDOW as i32,
            max_speech_duration: 20.0,
        },
        sample_rate: super::mic::RATE as i32,
        num_threads: 1,
        ..Default::default()
    };
    VoiceActivityDetector::create(&cfg, 30.0)
}

fn state(app: &AppHandle, s: &str) {
    let _ = app.emit("call-state", s);
}

/// Start a call (downloads the tiny VAD model the first time).
pub async fn start(app: AppHandle) -> Result<(), String> {
    let (root, http, mic, asr_ok) = {
        let v = app.state::<VoiceState>();
        let s = v.settings();
        let asr_ok = v.can_hear();
        (v.root.clone(), v.http.clone(), s.mic.clone(), asr_ok)
    };
    if !asr_ok {
        emit_error(&app, "asr_missing", "");
        return Err("asr_missing".into());
    }
    let entry = models::find("silero-vad").ok_or("no VAD model in the catalog")?;
    let dir = models::ensure(&http, &root, entry, |_, _| {}).await.map_err(|e| e.to_string())?;
    let model = models::pick(&dir, &["*.onnx"]).map(models::path_str).ok_or("VAD model file missing")?;

    // Odd generation = a call is on.
    let gen = CALL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let gen = if gen % 2 == 1 { gen } else { CALL_GEN.fetch_add(1, Ordering::SeqCst) + 1 };
    {
        let v = app.state::<VoiceState>();
        v.speaker.stop();
        if let Err(e) = v.mic.start(&mic) {
            CALL_GEN.fetch_add(1, Ordering::SeqCst);
            emit_error(&app, "mic", e.to_string());
            return Err(e.to_string());
        }
    }
    state(&app, "listening");
    let app2 = app.clone();
    std::thread::Builder::new()
        .name("call".into())
        .spawn(move || run(app2, gen, model))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn stop(app: &AppHandle) {
    let gen = CALL_GEN.load(Ordering::SeqCst);
    if gen % 2 == 1 {
        CALL_GEN.fetch_add(1, Ordering::SeqCst);
    }
    let v = app.state::<VoiceState>();
    v.mic.stop();
    state(app, "off");
}

fn run(app: AppHandle, gen: u64, model: String) {
    let Some(vad) = vad(&model) else {
        emit_error(&app, "asr", "could not load the voice detector");
        stop(&app);
        return;
    };
    let mut pending: Vec<f32> = Vec::new();
    let mut last_state = "listening";
    let mut busy_until: Option<std::time::Instant> = None;
    while is_on(gen) {
        std::thread::sleep(TICK);
        let v = app.state::<VoiceState>();
        let samples = v.mic.drain();
        let thinking = app.try_state::<crate::brain::commands::BrainState>().is_some_and(|b| b.is_busy());
        let active_busy = thinking || v.speaker.is_speaking() || v.listening.load(Ordering::SeqCst);
        if active_busy {
            busy_until = Some(std::time::Instant::now() + ECHO_COOLDOWN);
        }
        let in_cooldown = busy_until.is_some_and(|t| std::time::Instant::now() < t);
        // Half-duplex + echo tail cooldown: drop audio while she thinks/talks and briefly after.
        if active_busy || in_cooldown {
            pending.clear();
            vad.reset();
            if last_state != "busy" {
                last_state = "busy";
                state(&app, "busy");
            }
            continue;
        }
        pending.extend(samples);
        let whole = pending.len() / WINDOW * WINDOW;
        for chunk in pending[..whole].chunks(WINDOW) {
            vad.accept_waveform(chunk);
        }
        pending.drain(..whole);

        let now = if vad.detected() { "hearing" } else { "listening" };
        if now != last_state {
            last_state = now;
            state(&app, now);
        }

        while !vad.is_empty() {
            let Some(seg) = vad.front() else { break };
            let audio = seg.samples().to_vec();
            vad.pop();
            if (audio.len() as f32) < super::mic::RATE as f32 * MIN_UTTERANCE_S {
                continue;
            }
            match v.transcribe(&app, &audio) {
                Ok(text) if !text.trim().is_empty() => {
                    let _ = app.emit("voice-transcript", text);
                    last_state = "busy";
                    state(&app, "busy");
                }
                Ok(_) => {}
                Err(e) => emit_error(&app, "asr", e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// TTS a sentence with silence around it → VAD finds one utterance → ASR hears it.
    /// `cargo test --release --lib real_call_pipeline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_call_pipeline() {
        use crate::voice::engines::{Asr, SherpaTts, Tts};
        use crate::voice::{mic, models};
        let root = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.blackcat.app").join("models");
        let http = reqwest::Client::new();
        let get = |id: &str| {
            let e = models::find(id).unwrap();
            (e, tauri::async_runtime::block_on(models::ensure(&http, &root, e, |_, _| {})).unwrap())
        };
        let (vad_e, vad_dir) = get("silero-vad");
        let _ = vad_e;
        let (tts_e, tts_dir) = get("kitten-en");
        let (asr_e, asr_dir) = get("omnilingual-300m");

        let audio = SherpaTts::load(tts_e, &tts_dir, 0, 1.0).unwrap().synth("Hello Black Cat, can you open YouTube for me?").unwrap();
        let mut pcm = vec![0.0f32; mic::RATE as usize]; // 1 s silence
        pcm.extend(mic::resample(&audio.samples, audio.rate, mic::RATE));
        pcm.extend(vec![0.0f32; mic::RATE as usize * 2]);

        let vad = super::vad(&models::path_str(models::pick(&vad_dir, &["*.onnx"]).unwrap())).unwrap();
        let mut segments = Vec::new();
        for chunk in pcm.chunks(super::WINDOW) {
            if chunk.len() == super::WINDOW {
                vad.accept_waveform(chunk);
            }
            while let Some(seg) = vad.front() {
                segments.push(seg.samples().to_vec());
                vad.pop();
            }
        }
        println!("{} segment(s): {:?} s", segments.len(), segments.iter().map(|s| s.len() as f32 / 16000.0).collect::<Vec<_>>());
        assert_eq!(segments.len(), 1);
        let asr = Asr::load(asr_e, &asr_dir, "").unwrap();
        let heard = asr.transcribe(&segments[0]);
        println!("heard: {heard:?}");
        assert!(heard.to_lowercase().contains("youtube"), "{heard}");
    }
}
