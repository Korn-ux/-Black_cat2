//! All settings live in one tauri-plugin-store file (`settings.json` in the
//! app data folder), one key per section. API keys are never stored here:
//! they stay in the OS keychain (`brain::secrets`).

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;

const FILE: &str = "settings.json";

/// Read one section. `None` if missing or unreadable.
pub fn load<T: DeserializeOwned>(app: &AppHandle, key: &str) -> Option<T> {
    let store = app.store(FILE).ok()?;
    store.get(key).and_then(|v| serde_json::from_value(v).ok())
}

/// Write one section and flush the file.
pub fn save<T: Serialize>(app: &AppHandle, key: &str, value: &T) -> Result<(), String> {
    let store = app.store(FILE).map_err(|e| e.to_string())?;
    store.set(key, serde_json::to_value(value).map_err(|e| e.to_string())?);
    store.save().map_err(|e| e.to_string())
}

/// A section, falling back to an older settings file it used to live in
/// (moved into the store on first read).
pub fn load_or_migrate<T: DeserializeOwned + Serialize + Default>(app: &AppHandle, key: &str, old_file: &str) -> T {
    if let Some(v) = load(app, key) {
        return v;
    }
    let old = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(old_file)).ok())
        .and_then(|s| serde_json::from_str::<T>(&s).ok());
    match old {
        Some(v) => {
            let _ = save(app, key, &v);
            v
        }
        None => T::default(),
    }
}

// ------------------------------------------------------------------ sections

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CharacterSettings {
    /// 0.6 – 1.6
    pub scale: f32,
    /// Walking speed multiplier, 0.5 – 2.
    pub speed: f32,
    /// Apps whose windows she never sits on (exe names, e.g. "chrome").
    pub no_perch: Vec<String>,
    pub sunglasses: bool,
}

impl Default for CharacterSettings {
    fn default() -> Self {
        Self { scale: 1.0, speed: 1.0, no_perch: Vec::new(), sunglasses: false }
    }
}

impl CharacterSettings {
    fn clamped(mut self) -> Self {
        self.scale = self.scale.clamp(0.6, 1.6);
        self.speed = self.speed.clamp(0.5, 2.0);
        self.no_perch = self
            .no_perch
            .iter()
            .map(|s| s.trim().trim_end_matches(".exe").to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.no_perch.dedup();
        self
    }
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GeneralSettings {
    /// Quiet mode: no speaking aloud, and she stays put instead of wandering.
    pub quiet: bool,
    /// First-run setup finished (or skipped).
    pub onboarded: bool,
    /// Show the floating now-playing music tag; off stays off until turned back on.
    #[serde(default = "yes")]
    pub show_player: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { quiet: false, onboarded: false, show_player: true }
    }
}

/// What the character & player windows need to know; sent as `appearance-changed`.
#[derive(Serialize, Clone)]
pub struct Appearance {
    pub character: CharacterSettings,
    pub quiet: bool,
    pub show_player: bool,
}

pub fn character(app: &AppHandle) -> CharacterSettings {
    load(app, "character").unwrap_or_default()
}

pub fn general(app: &AppHandle) -> GeneralSettings {
    load(app, "general").unwrap_or_default()
}

fn appearance(app: &AppHandle) -> Appearance {
    let g = general(app);
    Appearance { character: character(app), quiet: g.quiet, show_player: g.show_player }
}

fn broadcast(app: &AppHandle) {
    let _ = app.emit("appearance-changed", appearance(app));
}

/// Push the quiet flag into the voice side.
pub fn apply_quiet(app: &AppHandle, quiet: bool) {
    if let Some(v) = app.try_state::<crate::voice::VoiceState>() {
        v.set_quiet(quiet);
    }
}

// ------------------------------------------------------------------ windows

/// Show the settings window, optionally on a section ("brain", "voice", …).
pub fn open_window(app: &AppHandle, section: Option<&str>) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(s) = section {
            let _ = app.emit_to("settings", "settings-section", s.to_string());
        }
    }
}

// ------------------------------------------------------------------ commands

#[tauri::command]
pub fn appearance_get(app: AppHandle) -> Appearance {
    appearance(&app)
}

#[tauri::command]
pub fn character_save(app: AppHandle, settings: CharacterSettings) -> Result<(), String> {
    save(&app, "character", &settings.clamped())?;
    broadcast(&app);
    Ok(())
}

#[tauri::command]
pub fn general_get(app: AppHandle) -> GeneralSettings {
    general(&app)
}

#[tauri::command]
pub fn set_quiet(app: AppHandle, quiet: bool) -> Result<(), String> {
    let mut g = general(&app);
    g.quiet = quiet;
    save(&app, "general", &g)?;
    apply_quiet(&app, quiet);
    if let Some(item) = app.try_state::<crate::QuietItem>() {
        let _ = item.0.set_checked(quiet);
    }
    broadcast(&app);
    Ok(())
}

#[tauri::command]
pub fn set_show_player(app: AppHandle, show: bool) -> Result<(), String> {
    let mut g = general(&app);
    g.show_player = show;
    save(&app, "general", &g)?;
    if let Some(item) = app.try_state::<crate::PlayerItem>() {
        let _ = item.0.set_checked(show);
    }
    broadcast(&app);
    Ok(())
}

#[tauri::command]
pub fn finish_onboarding(app: AppHandle) -> Result<(), String> {
    let mut g = general(&app);
    g.onboarded = true;
    save(&app, "general", &g)
}

#[tauri::command]
pub fn autostart_get(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    if enabled { al.enable() } else { al.disable() }.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_settings(app: AppHandle, section: Option<String>) {
    open_window(&app, section.as_deref());
}

/// Apps with windows open right now, for the "don't sit on" picker.
#[tauri::command]
pub fn open_apps() -> Vec<String> {
    crate::ledges::open_app_names()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_settings_are_clamped_and_cleaned() {
        let c = CharacterSettings {
            scale: 9.0,
            speed: 0.0,
            no_perch: vec!["chrome.exe".into(), " ".into(), "Code".into()],
            sunglasses: true,
        }
        .clamped();
        assert_eq!(c.scale, 1.6);
        assert_eq!(c.speed, 0.5);
        assert_eq!(c.no_perch, vec!["chrome", "Code"]);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let c: CharacterSettings = serde_json::from_str(r#"{"scale":1.2}"#).unwrap();
        assert_eq!(c.speed, 1.0);
        let g: GeneralSettings = serde_json::from_str("{}").unwrap();
        assert!(!g.quiet && !g.onboarded && g.show_player);
    }
}
