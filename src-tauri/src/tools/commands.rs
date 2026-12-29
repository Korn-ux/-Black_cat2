//! Tauri commands for the settings window, the Allow/Deny card and the log.

use super::*;


#[derive(Serialize)]
pub struct ToolView {
    name: &'static str,
    label: &'static str,
    level: Level,
    mode: Mode,
    /// Modes the user may pick for this tool.
    choices: Vec<Mode>,
}

#[tauri::command]
pub fn tools_get(state: State<'_, ToolState>) -> Vec<ToolView> {
    let s = state.settings.lock().unwrap();
    catalog::TOOLS
        .iter()
        .map(|t| ToolView {
            name: t.name,
            label: t.label,
            level: t.level,
            mode: s.mode(t),
            choices: match t.level {
                Level::Safe => vec![Mode::Auto, Mode::Ask, Mode::Off],
                Level::Ask | Level::Danger => vec![Mode::Ask, Mode::Off],
            },
        })
        .collect()
}

#[tauri::command]
pub fn tools_save(app: AppHandle, state: State<'_, ToolState>, modes: BTreeMap<String, Mode>) -> Result<(), String> {
    let mut clean = BTreeMap::new();
    for (name, mode) in modes {
        let tool = catalog::find(&name).ok_or_else(|| format!("unknown tool {name}"))?;
        let mode = clamp(tool.level, mode);
        if mode != default_mode(tool.level) {
            clean.insert(name, mode);
        }
    }
    let settings = ToolSettings { modes: clean };
    crate::settings::save(&app, "tools", &settings)?;
    *state.settings.lock().unwrap() = settings;
    Ok(())
}

#[tauri::command]
pub fn tool_answer(state: State<'_, ToolState>, id: u64, allow: bool, session: Option<bool>) {
    if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
        let _ = tx.send(match (allow, session.unwrap_or(false)) {
            (false, _) => Answer::Deny,
            (true, false) => Answer::Allow,
            (true, true) => Answer::AllowSession,
        });
    }
}

#[tauri::command]
pub fn tools_stop(app: AppHandle) {
    stop(&app);
}

/// Latest log entries, newest first.
#[tauri::command]
pub fn tool_log_recent(state: State<'_, ToolState>, limit: Option<usize>) -> Vec<Value> {
    let text = std::fs::read_to_string(&state.log_path).unwrap_or_default();
    text.lines()
        .rev()
        .take(limit.unwrap_or(50).min(500))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[tauri::command]
pub fn open_tool_log(app: AppHandle, state: State<'_, ToolState>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !state.log_path.exists() {
        std::fs::write(&state.log_path, "").map_err(|e| e.to_string())?;
    }
    app.opener().open_path(state.log_path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

