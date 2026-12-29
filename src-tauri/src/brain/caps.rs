//! What the configured model can do: see pictures, call tools. Some(false)
//! = known not to (Ollama reports its capabilities), None = can't tell.

use super::commands::BrainState;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Caps {
    pub vision: Option<bool>,
    pub tools: Option<bool>,
}

/// From Ollama's `/api/show` "capabilities" list.
pub fn from_ollama(show: &Value) -> Caps {
    match show.get("capabilities").and_then(Value::as_array) {
        Some(list) => {
            let has = |c: &str| list.iter().any(|x| x.as_str() == Some(c));
            Caps { vision: Some(has("vision")), tools: Some(has("tools")) }
        }
        None => Caps::default(),
    }
}

async fn caps(app: &AppHandle, state: &BrainState) -> Caps {
    let Some(settings) = super::mode::active(app, &state.mem()).1 else { return Caps::default() };
    if settings.is_anthropic() {
        return Caps { vision: Some(true), tools: Some(true) };
    }
    if super::agent_cli::is_subscription(&settings.provider) {
        // Pictures go through ACP (Antigravity), stream-json (Claude Code) or --image (Codex).
        return Caps { vision: Some(true), tools: Some(true) };
    }
    if settings.provider != "ollama" {
        return Caps::default();
    }
    let base = settings.base_url.trim_end_matches('/').trim_end_matches("/v1");
    let resp = state.http.post(format!("{base}/api/show")).json(&serde_json::json!({ "model": settings.model })).send().await;
    let Ok(resp) = resp else { return Caps::default() };
    from_ollama(&resp.json().await.unwrap_or_default())
}

pub(super) async fn can_see(app: &AppHandle, state: &BrainState) -> Option<bool> {
    caps(app, state).await.vision
}

#[tauri::command]
pub async fn model_can_see(app: AppHandle, state: State<'_, BrainState>) -> Result<Option<bool>, String> {
    Ok(caps(&app, &state).await.vision)
}

#[tauri::command]
pub async fn model_caps(app: AppHandle, state: State<'_, BrainState>) -> Result<Caps, String> {
    Ok(caps(&app, &state).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_ollama_capabilities() {
        assert_eq!(from_ollama(&json!({ "capabilities": ["completion", "vision"] })), Caps { vision: Some(true), tools: Some(false) });
        assert_eq!(from_ollama(&json!({ "capabilities": ["completion", "tools", "thinking"] })), Caps { vision: Some(false), tools: Some(true) });
        assert_eq!(from_ollama(&json!({ "error": "model not found" })), Caps::default());
    }
}
