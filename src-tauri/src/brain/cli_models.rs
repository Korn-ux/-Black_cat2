//! Model lists for the plan CLIs in the settings picker. Antigravity says
//! which models it offers (`agy models`), so new ones show up without an app
//! update; the built-in list (Kind::models) is the fallback, and the only
//! list for Claude Code (aliases) and Codex (no listing command).

use super::agent_cli::{model_arg, program, Kind};
use std::process::Stdio;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// `agy models` output: one "id<TAB>label" per line, after a status line.
pub fn parse_agy_models(out: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for line in out.lines() {
        let Some((id, _label)) = line.split_once('\t') else { continue };
        let id = id.trim();
        if model_arg(id).as_deref() == Some(id) && !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// `gemini --list-models` output: lines starting with a model id followed by ` (...)`.
pub fn parse_gemini_models(out: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for line in out.lines() {
        // Model headers start at column 0 (indented lines are Description / Context limit).
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let Some((id, _rest)) = line.split_once(" (") else { continue };
        let id = id.trim();
        if id == "auto" {
            if !ids.iter().any(|x| x == "auto") {
                ids.push("auto".to_string());
            }
            continue;
        }
        if model_arg(id).as_deref() == Some(id) && !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// The picker's choices: live list for Antigravity and Gemini CLI, built-in fallback otherwise.
pub async fn models(kind: Kind) -> Vec<String> {
    match kind {
        Kind::Antigravity => match agy_models().await {
            Some(live) if !live.is_empty() => std::iter::once("default".to_string()).chain(live).collect(),
            _ => kind.models(),
        },
        Kind::GeminiCli => match gemini_models().await {
            Some(live) if !live.is_empty() => live,
            _ => kind.models(),
        },
        _ => kind.models(),
    }
}

async fn gemini_models() -> Option<Vec<String>> {
    let (exe, mut args) = program(Kind::GeminiCli)?;
    args.push("--list-models".into());
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(LIST_TIMEOUT, cmd.output()).await.ok()?.ok()?;
    out.status.success().then(|| parse_gemini_models(&String::from_utf8_lossy(&out.stdout)))
}

async fn agy_models() -> Option<Vec<String>> {
    let (exe, mut args) = program(Kind::Antigravity)?;
    args.push("models".into());
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    // The same clean home as for chatting (sign-in only, no MCP servers or hooks).
    if let Some(home) = super::agy_home::prepare() {
        cmd.envs(super::agy_home::env(&home));
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(LIST_TIMEOUT, cmd.output()).await.ok()?.ok()?;
    out.status.success().then(|| parse_agy_models(&String::from_utf8_lossy(&out.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_agy_models() {
        let out = "Fetching available models...\n\
                   gemini-4-neon-high\tGemini 4 Neon (High)\n\
                   gemini-pro-orchestrator-neon\tOrchestrator (Neon)\n\
                   claude-opus-5-5-high\tClaude Opus 5.5 (High)\n\
                   gemini-4-neon-high\tGemini 4 Neon (High)\n\
                   bad id; rm -rf\tEvil\n\
                   \n";
        assert_eq!(parse_agy_models(out), ["gemini-4-neon-high", "gemini-pro-orchestrator-neon", "claude-opus-5-5-high"]);
        assert!(parse_agy_models("Not signed in").is_empty());
    }

    #[test]
    fn reads_gemini_models() {
        let out = "Available Gemini Models:\n\n\
                   auto (Auto)\n  Description: Let Gemini CLI decide\n\n\
                   gemini-2.5-pro (gemini-2.5-pro)\n  Context limit: 1M\n\n\
                   gemini-3.5-flash (gemini-3.5-flash)\n";
        assert_eq!(parse_gemini_models(out), ["auto", "gemini-2.5-pro", "gemini-3.5-flash"]);
    }

    /// Real CLI: `cargo test --lib real_agy_models -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_agy_models() {
        let list = tauri::async_runtime::block_on(models(Kind::Antigravity));
        println!("{list:#?}");
        assert_eq!(list[0], "default");
        assert!(list.len() > 5);
    }
}
