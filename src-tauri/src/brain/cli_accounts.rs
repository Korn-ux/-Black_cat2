//! Multi-CLI account verification & profile switching across Antigravity (`agy`),
//! Claude Code (`claude`), and Codex (`codex`). Keeps Black Cat and the user's
//! system CLIs synced to the exact same active account, never guessing identity
//! from stale index files and never storing or logging raw tokens on disk.

use super::accounts::AccountStatus;
use super::agent_cli::{self, Kind};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

const BLACKCAT_KEYRING_SERVICE: &str = "com.blackcat.app";

/// One saved or discovered CLI account profile (provider-agnostic).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct CliAccount {
    pub email: String,
    pub active: bool,
    pub saved: bool,
    pub plan: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SavedIndex {
    pub active: Option<String>,
    pub saved: Vec<String>,
}

/// Remove ANSI CSI / OSC terminal escape sequences so URLs parsed from CLI
/// output are never corrupted by trailing color reset codes.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Find the first clean `https://` URL in a line after stripping ANSI codes.
pub fn find_clean_url(line: &str) -> Option<String> {
    let clean = strip_ansi(line);
    let start = clean.find("https://")?;
    let url: String = clean[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !c.is_control() && !"\"'<>)]".contains(*c))
        .collect();
    let trimmed = url.trim_end_matches(['.', ',', ';']);
    (trimmed.len() > "https://".len()).then(|| trimmed.to_string())
}

/// Parse `agy login --status` output (`Signed in as user@gmail.com (Google OAuth).`).
pub fn parse_agy_login_status(text: &str) -> Option<String> {
    let clean = strip_ansi(text);
    for line in clean.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("signed in as ") {
            let after = &line[pos + "signed in as ".len()..];
            let token: String = after
                .trim()
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | ',' | ';'))
                .collect();
            if token.contains('@') && super::agy_home::account_dir_name(&token).is_some() {
                return Some(token);
            }
        }
    }
    None
}

/// Query `agy.exe login --status` directly in the user's real environment.
/// This gives the authoritative currently authenticated Google email even when
/// a cached `access_token` has expired (since `agy` handles refresh tokens).
pub async fn query_agy_cli_email() -> Option<String> {
    let (program, mut args) = agent_cli::program(Kind::Antigravity)?;
    args.extend(["login".into(), "--status".into()]);
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(Duration::from_secs(10), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_agy_login_status(&combined)
}

/// Decode only non-secret identity fields (`email`, `chatgpt_plan_type`) from a
/// JWT `id_token` payload. Never logs, returns, or persists the token itself.
pub fn decode_jwt_identity(jwt: &str) -> (Option<String>, Option<String>) {
    let Some(payload) = jwt.split('.').nth(1) else {
        return (None, None);
    };
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim())
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload.trim()));
    let Ok(bytes) = bytes else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return (None, None);
    };
    let email = v
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.contains('@'))
        .map(String::from);
    let plan = v
        .pointer("/https:~1~1api.openai.com~1auth/chatgpt_plan_type")
        .or_else(|| v.pointer("/chatgpt_plan_type"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    (email, plan)
}

/// Extract non-secret identity metadata from `%USERPROFILE%\.codex\auth.json` text.
pub fn codex_identity_from_auth_json(json_text: &str) -> (Option<String>, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(json_text.trim()) else {
        return (None, None);
    };
    if let Some(id_tok) = v.pointer("/tokens/id_token").and_then(Value::as_str) {
        let (email, plan) = decode_jwt_identity(id_tok);
        if email.is_some() || plan.is_some() {
            return (email, plan);
        }
    }
    let email = v
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.contains('@'))
        .map(String::from);
    (email, None)
}

fn app_data_root() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.blackcat.app"))
}

fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

fn cli_index_path(prefix: &str) -> Option<PathBuf> {
    Some(app_data_root()?.join(format!("{prefix}-accounts.json")))
}

fn load_saved_index(prefix: &str) -> SavedIndex {
    let Some(p) = cli_index_path(prefix) else {
        return SavedIndex::default();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<SavedIndex>(&s).ok())
        .unwrap_or_default()
}

fn save_saved_index(prefix: &str, idx: &SavedIndex) -> Result<(), String> {
    let Some(p) = cli_index_path(prefix) else {
        return Err("LOCALAPPDATA not set".into());
    };
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(idx).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

fn profile_keyring_entry(prefix: &str, email: &str) -> Result<keyring::Entry, String> {
    let key = super::agy_home::account_dir_name(email).ok_or_else(|| "ອີເມວບໍ່ຖືກຕ້ອງ".to_string())?;
    keyring::Entry::new(BLACKCAT_KEYRING_SERVICE, &format!("{prefix}-account:{key}")).map_err(|e| e.to_string())
}

fn read_profile_secret(prefix: &str, email: &str) -> Option<Vec<u8>> {
    profile_keyring_entry(prefix, email)
        .ok()
        .and_then(|e| e.get_secret().ok())
        .filter(|b| !b.is_empty())
}

fn write_profile_secret(prefix: &str, email: &str, secret: &[u8]) -> Result<(), String> {
    profile_keyring_entry(prefix, email)?
        .set_secret(secret)
        .map_err(|e| e.to_string())
}

fn delete_profile_secret(prefix: &str, email: &str) -> Result<(), String> {
    match profile_keyring_entry(prefix, email)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn record_index_email(prefix: &str, email: &str, set_active: bool) {
    let mut idx = load_saved_index(prefix);
    if set_active {
        idx.active = Some(email.to_string());
    }
    if !idx.saved.iter().any(|e| e.eq_ignore_ascii_case(email)) {
        idx.saved.push(email.to_string());
    }
    let _ = save_saved_index(prefix, &idx);
}

fn codex_auth_path() -> Option<PathBuf> {
    Some(user_home()?.join(".codex").join("auth.json"))
}

fn claude_creds_path() -> Option<PathBuf> {
    Some(user_home()?.join(".claude").join(".credentials.json"))
}

/// Snapshot live Codex credentials (`~/.codex/auth.json`) under its verified JWT email
/// and return `(email, plan)` if available.
pub fn sync_codex_live(logged_in: bool) -> (Option<String>, Option<String>) {
    if !logged_in {
        return (None, None);
    }
    let Some(path) = codex_auth_path() else {
        return (None, None);
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return (None, None);
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return (None, None);
    };
    let (email, plan) = codex_identity_from_auth_json(text);
    if let Some(ref em) = email {
        let _ = write_profile_secret("codex", em, &bytes);
        record_index_email("codex", em, true);
    }
    (email, plan)
}

/// Snapshot live Claude credentials when logged in (`email` verified by `claude auth status`).
pub fn sync_claude_live(status: &AccountStatus) {
    if !status.logged_in {
        return;
    }
    let Some(ref em) = status.email else {
        return;
    };
    if let Some(path) = claude_creds_path() {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                let _ = write_profile_secret("claude", em, &bytes);
            }
        }
    }
    record_index_email("claude", em, true);
}

pub fn list_codex_accounts(live_email: Option<&str>, live_plan: Option<&str>) -> Vec<CliAccount> {
    merge_cli_accounts("codex", live_email, live_plan)
}

pub fn list_claude_accounts(live_email: Option<&str>, live_plan: Option<&str>) -> Vec<CliAccount> {
    merge_cli_accounts("claude", live_email, live_plan)
}

fn merge_cli_accounts(prefix: &str, live_email: Option<&str>, live_plan: Option<&str>) -> Vec<CliAccount> {
    let idx = load_saved_index(prefix);
    let active_key = live_email.map(str::to_ascii_lowercase);
    let mut map: BTreeMap<String, (String, bool, Option<String>)> = BTreeMap::new();

    for email in &idx.saved {
        let clean = email.trim();
        if clean.is_empty() {
            continue;
        }
        let saved = read_profile_secret(prefix, clean).is_some();
        map.insert(clean.to_ascii_lowercase(), (clean.to_string(), saved, None));
    }
    if let Some(act) = live_email {
        let k = act.to_ascii_lowercase();
        let entry = map.entry(k).or_insert_with(|| (act.to_string(), read_profile_secret(prefix, act).is_some(), None));
        if live_plan.is_some() {
            entry.2 = live_plan.map(String::from);
        }
    }
    let mut out: Vec<CliAccount> = map
        .into_iter()
        .map(|(k, (email, saved, plan))| CliAccount {
            email,
            active: active_key.as_deref() == Some(k.as_str()),
            saved,
            plan,
        })
        .collect();
    out.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| a.email.to_ascii_lowercase().cmp(&b.email.to_ascii_lowercase()))
    });
    out
}

/// Switch Codex's `~/.codex/auth.json` to a saved account snapshot. Returns `Ok(true)` if
/// saved credentials were restored & verified, `Ok(false)` if browser login is needed.
pub fn activate_codex_account(email: &str) -> Result<bool, String> {
    let target = email.trim();
    let Some(secret) = read_profile_secret("codex", target) else {
        return Ok(false);
    };
    let text = std::str::from_utf8(&secret).map_err(|_| "saved codex profile corrupted".to_string())?;
    let (saved_email, _) = codex_identity_from_auth_json(text);
    if !saved_email.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(target)) {
        let _ = delete_profile_secret("codex", target);
        return Ok(false);
    }
    let _ = sync_codex_live(true);
    let Some(auth_path) = codex_auth_path() else {
        return Err("USERPROFILE not set".into());
    };
    if let Some(parent) = auth_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&auth_path, &secret).map_err(|e| e.to_string())?;
    record_index_email("codex", target, true);
    Ok(true)
}

/// Switch Claude Code credentials if `.credentials.json` snapshot exists for `email`.
/// Caller should re-check `claude auth status` afterwards to confirm email switched.
pub fn activate_claude_account(email: &str) -> Result<bool, String> {
    let target = email.trim();
    let Some(secret) = read_profile_secret("claude", target) else {
        return Ok(false);
    };
    let Some(creds_path) = claude_creds_path() else {
        return Ok(false);
    };
    if let Some(parent) = creds_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&creds_path, &secret).map_err(|e| e.to_string())?;
    record_index_email("claude", target, true);
    Ok(true)
}

pub fn remove_cli_account(prefix: &str, email: &str) -> Result<(), String> {
    let target = email.trim();
    delete_profile_secret(prefix, target)?;
    let mut idx = load_saved_index(prefix);
    idx.saved.retain(|e| !e.eq_ignore_ascii_case(target));
    if idx.active.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(target)) {
        idx.active = None;
    }
    save_saved_index(prefix, &idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_extracts_clean_url() {
        let raw = "\x1b[36mVisit https://auth.openai.com/oauth/authorize?client_id=123\x1b[0m to sign in.";
        assert_eq!(
            find_clean_url(raw).as_deref(),
            Some("https://auth.openai.com/oauth/authorize?client_id=123")
        );
        let noisy = "Open: \x1b[4mhttps://claude.ai/oauth/authorize?a=1&b=2\x1b[24m.";
        assert_eq!(find_clean_url(noisy).as_deref(), Some("https://claude.ai/oauth/authorize?a=1&b=2"));
    }

    #[test]
    fn parses_agy_login_status_output() {
        assert_eq!(
            parse_agy_login_status("Signed in as hammr7186@gmail.com (Google OAuth).\n").as_deref(),
            Some("hammr7186@gmail.com")
        );
        assert_eq!(
            parse_agy_login_status("\x1b[32mSigned in as bham1669@gmail.com\x1b[0m").as_deref(),
            Some("bham1669@gmail.com")
        );
        assert_eq!(parse_agy_login_status("Not signed in."), None);
    }

    #[test]
    fn decodes_codex_jwt_email_and_plan_without_exposing_tokens() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            r#"{"email":"user@example.com","https://api.openai.com/auth":{"chatgpt_plan_type":"plus"}}"#,
        );
        let auth = serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": format!("eyJhbGciOiJub25lIn0.{payload}.sig"),
                "access_token": "secret-should-never-appear"
            }
        })
        .to_string();
        let (email, plan) = codex_identity_from_auth_json(&auth);
        assert_eq!(email.as_deref(), Some("user@example.com"));
        assert_eq!(plan.as_deref(), Some("plus"));
    }
}
