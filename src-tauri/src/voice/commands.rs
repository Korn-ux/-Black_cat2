//! Tauri commands for the settings window, onboarding and the on-screen mic.

use super::{call, engines, mic, models, ptt_down, ptt_up, register_shortcut, reload_voice, sentences};
use super::{VoiceSettings, VoiceState, ELEVEN_KEY};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize)]
pub struct ModelView {
    id: String,
    label: String,
    langs: Vec<String>,
    size: u64,
    license: String,
    installed: bool,
}

#[derive(Serialize)]
pub struct VoiceView {
    settings: VoiceSettings,
    asr: Vec<ModelView>,
    tts: Vec<ModelView>,
    has_eleven_key: bool,
    /// The brain's Gemini key, which the Lao voice uses.
    has_gemini_key: bool,
    downloading: Vec<String>,
    speaking: bool,
}

fn view(v: &VoiceState, entries: impl Iterator<Item = &'static models::ModelEntry>) -> Vec<ModelView> {
    entries
        .map(|e| ModelView {
            id: e.id.clone(),
            label: e.label.clone(),
            langs: e.langs.clone(),
            size: e.total_size(),
            license: e.license.clone(),
            installed: models::is_installed(&v.root, e),
        })
        .collect()
}

#[tauri::command]
pub fn voice_get(state: State<'_, VoiceState>) -> VoiceView {
    VoiceView {
        settings: state.settings(),
        asr: view(&state, engines::asr_entries()),
        tts: view(&state, engines::tts_entries()),
        has_eleven_key: crate::brain::secrets::get(ELEVEN_KEY).is_some(),
        has_gemini_key: crate::brain::secrets::get("gemini").is_some(),
        downloading: state.downloading.lock().unwrap().iter().cloned().collect(),
        speaking: state.speaker.is_speaking(),
    }
}

#[tauri::command]
pub fn voice_save(
    app: AppHandle,
    state: State<'_, VoiceState>,
    settings: VoiceSettings,
    eleven_key: Option<String>,
) -> Result<(), String> {
    if let Some(key) = eleven_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        crate::brain::secrets::set(ELEVEN_KEY, key)?;
    }
    let old = state.settings();
    if old.shortcut != settings.shortcut {
        if let Err(e) = register_shortcut(&app, Some(&old.shortcut), &settings.shortcut) {
            let _ = register_shortcut(&app, None, &old.shortcut);
            return Err(format!("shortcut: {e}"));
        }
    }
    crate::settings::save(&app, "voice", &settings)?;
    state.speaker.set_volume(settings.volume);
    let asr_changed = old.asr_model != settings.asr_model || old.language != settings.language;
    *state.settings.lock().unwrap() = settings;
    if asr_changed {
        *state.asr.lock().unwrap() = None;
    }
    reload_voice(&app);
    Ok(())
}

#[tauri::command]
pub fn voice_forget_eleven_key() -> Result<(), String> {
    crate::brain::secrets::delete(ELEVEN_KEY)
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    id: &'a str,
    done: u64,
    total: u64,
}

/// Download, verify and unpack a model, reporting `voice-download` progress.
#[tauri::command]
pub async fn voice_download(app: AppHandle, id: String) -> Result<(), String> {
    let entry = models::find(&id).ok_or_else(|| format!("unknown model {id}"))?;
    let (root, http) = {
        let v = app.state::<VoiceState>();
        if !v.downloading.lock().unwrap().insert(id.clone()) {
            return Err("already downloading".into());
        }
        (v.root.clone(), v.http.clone())
    };
    let last = std::sync::atomic::AtomicU64::new(0);
    let progress_app = app.clone();
    let result = models::ensure(&http, &root, entry, |done, total| {
        // Every ~1 MB is plenty for a progress bar.
        if done - last.load(Ordering::Relaxed) >= 1 << 20 || done == total {
            last.store(done, Ordering::Relaxed);
            let _ = progress_app.emit("voice-download", Progress { id: &entry.id, done, total });
        }
    })
    .await;
    app.state::<VoiceState>().downloading.lock().unwrap().remove(&id);
    result.map_err(|e| e.to_string())?;
    if entry.kind == "tts" {
        reload_voice(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn voice_mics() -> Vec<String> {
    mic::input_devices()
}

#[derive(Serialize)]
pub struct MicCheck {
    /// Loudest moment, 0..1.
    peak: f32,
    /// Something was clearly heard.
    heard: bool,
    /// What was said, if a speech model is installed.
    text: Option<String>,
}

/// Record a few seconds from `mic` (settings/onboarding "test mic").
#[tauri::command]
pub async fn voice_mic_check(app: AppHandle, mic: String, seconds: Option<f32>) -> Result<MicCheck, String> {
    let secs = seconds.unwrap_or(3.0).clamp(1.0, 8.0);
    {
        let v = app.state::<VoiceState>();
        if v.listening.load(Ordering::SeqCst) {
            return Err("busy listening".into());
        }
        v.speaker.stop();
        v.mic.start(&mic).map_err(|e| e.to_string())?;
    }
    tokio::time::sleep(std::time::Duration::from_secs_f32(secs)).await;
    let samples = app.state::<VoiceState>().mic.stop();
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0);
    let heard = peak > 0.05;
    let app2 = app.clone();
    let text = tauri::async_runtime::spawn_blocking(move || {
        let v = app2.state::<VoiceState>();
        if !heard {
            return None;
        }
        v.asr().ok().map(|a| a.transcribe(&samples)).filter(|t| !t.is_empty())
    })
    .await
    .ok()
    .flatten();
    Ok(MicCheck { peak, heard, text })
}

/// Start a hands-free call.
#[tauri::command]
pub async fn call_start(app: AppHandle) -> Result<(), String> {
    call::start(app).await
}

#[tauri::command]
pub fn call_stop(app: AppHandle) {
    call::stop(&app);
}

/// Hold-to-talk from the on-screen mic button.
#[tauri::command]
pub fn voice_ptt_start(app: AppHandle) {
    ptt_down(&app);
}

#[tauri::command]
pub fn voice_ptt_stop(app: AppHandle) {
    ptt_up(&app);
}

#[tauri::command]
pub fn voice_stop(state: State<'_, VoiceState>) {
    state.speaker.stop();
}

/// Say a sample line with the current voice (settings "test" button).
#[tauri::command]
pub fn voice_test(state: State<'_, VoiceState>, text: String) -> Result<(), String> {
    if !state.speaker.has_voice() {
        return Err("no voice loaded".into());
    }
    state.speaker.stop();
    let mut s = sentences::Sentencer::default();
    for line in s.push(&text).into_iter().chain(s.finish()) {
        state.speaker.say(line);
    }
    Ok(())
}
