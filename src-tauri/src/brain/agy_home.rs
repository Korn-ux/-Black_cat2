//! Antigravity runs in a clean home folder of its own.
//!
//! The user's `~/.gemini` holds their MCP servers, plugins and hooks. Started
//! from there, `agy` launched every one of them on each message (npx, PowerShell,
//! Flutter's dart server…): seconds of delay and console windows flashing up,
//! and none of it is wanted, since its own tools are off anyway. So Black Cat
//! points HOME/USERPROFILE at `%LOCALAPPDATA%\com.blackcat.app\agy-home`, which
//! holds only the sign-in files (copied when the user's copy is newer or when
//! the active Google account changed) and a settings.json that just picks the
//! sign-in type.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Windows Credential Manager target used by `agy.exe` >=1.6 (`zalando/go-keyring`: service="gemini", user="antigravity-unified").
const AGY_UNIFIED_KEYRING_TARGET: &str = "gemini:antigravity-unified";
const AGY_UNIFIED_KEYRING_USER: &str = "antigravity-unified";
/// Legacy Windows Credential Manager target used by older `agy.exe` (<=1.5).
const AGY_KEYRING_TARGET: &str = "gemini:antigravity";
const AGY_KEYRING_USER: &str = "antigravity";
const BLACKCAT_KEYRING_SERVICE: &str = "com.blackcat.app";

/// Zero-byte marker created by `agy` >=1.6 so it uses unified keyring auth.
const UNIFIED_MARKER: &str = "antigravity-unified-session";
/// Sign-in files copied from the user's `~/.gemini`.
const AUTH_FILES: &[&str] = &["oauth_creds.json", "google_accounts.json", "installation_id", UNIFIED_MARKER];
/// Marker file written when the user explicitly signs out inside Black Cat so
/// `prepare()` does not immediately re-copy the old account from `~/.gemini`.
const LOGGED_OUT_MARKER: &str = ".blackcat_logged_out";
/// No MCP servers, plugins or hooks: only how to sign in.
const SETTINGS: &str = "{\"security\":{\"auth\":{\"selectedType\":\"oauth-personal\"}}}\n";

/// One Google account known to Black Cat (saved in `agy-accounts/` or discovered in `~/.gemini`).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct GoogleAccount {
    pub email: String,
    pub active: bool,
    /// True when Black Cat has saved credentials for 1-click instant switching.
    pub saved: bool,
}

/// Path to Black Cat's isolated Antigravity home folder.
pub fn home_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.blackcat.app").join("agy-home"))
}

fn real_gemini_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".gemini"))
}

/// Safe folder name for an email address (rejects traversal/invalid input).
pub fn account_dir_name(email: &str) -> Option<String> {
    let trimmed = email.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || !trimmed.contains('@')
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return None;
    }
    let safe: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '@') {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(safe)
}

fn read_accounts_json(dir: &Path) -> (Option<String>, Vec<String>) {
    let Ok(text) = std::fs::read_to_string(dir.join("google_accounts.json")) else {
        return (None, Vec::new());
    };
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return (None, Vec::new());
    };
    let active = v
        .get("active")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let old = v
        .get("old")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    (active, old)
}

/// Non-secret index of saved Google accounts (emails only; tokens stay in Windows Credential Manager).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AccountIndex {
    pub active: Option<String>,
    pub saved: Vec<String>,
}

/// Path to Black Cat's non-secret Google account email index.
pub fn index_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.blackcat.app").join("agy-accounts.json"))
}

fn agy_unified_keyring_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new_with_target(AGY_UNIFIED_KEYRING_TARGET, "gemini", AGY_UNIFIED_KEYRING_USER)
}

fn agy_keyring_entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new_with_target(AGY_KEYRING_TARGET, "gemini", AGY_KEYRING_USER)
}

fn uses_unified_session() -> bool {
    real_gemini_dir().is_some_and(|d| d.join(UNIFIED_MARKER).is_file())
}

fn saved_keyring_entry(email: &str) -> Result<keyring::Entry, String> {
    let key = account_dir_name(email).ok_or_else(|| "ອີເມວບໍ່ຖືກຕ້ອງ".to_string())?;
    keyring::Entry::new(BLACKCAT_KEYRING_SERVICE, &format!("agy-account:{key}")).map_err(|e| e.to_string())
}

/// Read `agy.exe`'s live OAuth credential bytes from Windows Credential Manager.
/// Tries `gemini:antigravity-unified` (`agy` >=1.6) first, then legacy `gemini:antigravity`.
pub fn read_agy_keyring() -> Option<Vec<u8>> {
    for entry in [agy_unified_keyring_entry(), agy_keyring_entry()] {
        if let Ok(bytes) = entry.and_then(|e| e.get_secret()) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

/// True when `agy.exe` currently has a live credential in Windows Credential Manager.
pub fn has_live_keyring() -> bool {
    read_agy_keyring().is_some()
}

/// Write raw credential bytes into `agy.exe`'s Windows Credential Manager entry.
pub fn write_agy_keyring(secret: &[u8]) -> Result<(), String> {
    let entry = if uses_unified_session() {
        agy_unified_keyring_entry()
    } else {
        agy_keyring_entry()
    };
    entry
        .and_then(|e| e.set_secret(secret))
        .map_err(|e| e.to_string())
}

/// Delete `agy.exe`'s live credentials (unified and legacy) from Windows Credential Manager so `agy` signs out.
pub fn delete_agy_keyring() -> Result<(), String> {
    let mut first_err: Option<String> = None;
    for entry in [agy_unified_keyring_entry(), agy_keyring_entry()] {
        match entry.and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e.to_string());
                }
            }
        }
    }
    if let Some(e) = first_err {
        Err(e)
    } else {
        Ok(())
    }
}

fn read_saved_keyring(email: &str) -> Option<Vec<u8>> {
    saved_keyring_entry(email)
        .ok()
        .and_then(|e| e.get_secret().ok())
        .filter(|b| !b.is_empty())
}

fn write_saved_keyring(email: &str, secret: &[u8]) -> Result<(), String> {
    saved_keyring_entry(email)?
        .set_secret(secret)
        .map_err(|e| e.to_string())
}

fn delete_saved_keyring(email: &str) -> Result<(), String> {
    match saved_keyring_entry(email)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn load_index(path: &Path) -> AccountIndex {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<AccountIndex>(&s).ok())
        .unwrap_or_default()
}

fn save_index(path: &Path, idx: &AccountIndex) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(idx).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Current active Google email from Black Cat's index (only when live keyring exists;
/// callers with access to `agy login --status` should prefer `accounts::status` / `reconcile_live_email`).
pub fn current_active_email() -> Option<String> {
    if !has_live_keyring() {
        return None;
    }
    if let Some(d) = real_gemini_dir() {
        if let Some(e) = active_email(&d) {
            return Some(e);
        }
    }
    index_path()
        .map(|p| load_index(&p))
        .and_then(|idx| idx.active)
        .filter(|s| !s.trim().is_empty())
}

/// Snapshot `agy.exe`'s currently active Windows Credential Manager token under
/// `verified_email` (never guessing from stale `idx.active`).
pub fn snapshot_verified_profile(verified_email: &str) -> Option<String> {
    let email = verified_email.trim();
    if account_dir_name(email).is_none() {
        return None;
    }
    let secret = read_agy_keyring()?;
    write_saved_keyring(email, &secret).ok()?;
    if let Some(p) = index_path() {
        let mut idx = load_index(&p);
        idx.active = Some(email.to_string());
        if !idx.saved.iter().any(|e| e.eq_ignore_ascii_case(email)) {
            idx.saved.push(email.to_string());
        }
        let _ = save_index(&p, &idx);
    }
    Some(email.to_string())
}

/// Sync `agy-accounts.json` and `google_accounts.json` when an external tool
/// (`agy` in terminal/IDE) changed the live Google account. Never overwrites
/// another saved account's keyring entry.
pub fn reconcile_live_email(live_email: Option<&str>) {
    let Some(email) = live_email.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    if !has_live_keyring() {
        return;
    }
    let _ = snapshot_verified_profile(email);
    sync_active_email_files(email);
}

/// Update `google_accounts.json` (`active` + `old`) in both `~/.gemini` and `agy-home/.gemini`
/// so Black Cat and the user's system `agy` stay on the exact same Google account.
pub fn sync_active_email_files(email: &str) {
    let clean = email.trim();
    if account_dir_name(clean).is_none() {
        return;
    }
    if let Some(real) = real_gemini_dir() {
        let _ = write_active_in_google_accounts_json(&real, clean);
    }
    if let Some(home) = home_dir() {
        let g = home.join(".gemini");
        let _ = write_active_in_google_accounts_json(&g, clean);
    }
}

fn write_active_in_google_accounts_json(dir: &Path, active: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("google_accounts.json");
    let (prev_active, mut old) = read_accounts_json(dir);
    if let Some(prev) = prev_active {
        if !prev.eq_ignore_ascii_case(active) && !old.iter().any(|e| e.eq_ignore_ascii_case(&prev)) {
            old.push(prev);
        }
    }
    old.retain(|e| !e.eq_ignore_ascii_case(active));
    let payload = serde_json::json!({ "active": active, "old": old });
    std::fs::write(path, serde_json::to_string_pretty(&payload).unwrap_or_default())
}

/// Extract an OAuth `access_token` from `agy.exe`'s keyring JSON payload (if present).
pub fn extract_access_token(secret: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(secret).ok()?;
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    for key in ["access_token", "accessToken", "token"] {
        if let Some(t) = v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            return Some(t.to_string());
        }
    }
    None
}

/// Clear `agy.exe`'s cached project/onboarding metadata inside `agy-home` so
/// switching Google accounts never reuses stale state from the previous account.
pub fn clear_cli_cache() {
    if let Some(home) = home_dir() {
        clear_cli_cache_in(&home);
    }
}

fn clear_cli_cache_in(home: &Path) {
    let cache = home.join(".gemini").join("antigravity-cli").join("cache");
    if cache.is_dir() {
        let _ = std::fs::remove_dir_all(&cache);
    }
}

/// Save a freshly logged-in Google account from `agy.exe`'s keyring into Black Cat's
/// saved accounts and mark it active. Never falls back to stale `~/.gemini` email.
pub fn save_logged_in_account(email: Option<&str>) -> Option<String> {
    let secret = read_agy_keyring()?;
    let resolved = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)?;
    let _ = write_saved_keyring(&resolved, &secret);
    if let Some(p) = index_path() {
        let mut idx = load_index(&p);
        idx.active = Some(resolved.clone());
        if !idx.saved.iter().any(|e| e.eq_ignore_ascii_case(&resolved)) {
            idx.saved.push(resolved.clone());
        }
        let _ = save_index(&p, &idx);
    }
    clear_logged_out_marker();
    clear_cli_cache();
    sync_active_email_files(&resolved);
    Some(resolved)
}

/// List all known Google accounts, using verified `live_email` as truth when present.
pub fn list_google_accounts_with_live(live_email: Option<&str>) -> Vec<GoogleAccount> {
    if let Some(e) = live_email {
        reconcile_live_email(Some(e));
    }
    let idx = index_path().map(|p| load_index(&p)).unwrap_or_default();
    let real = real_gemini_dir();
    let live = has_live_keyring() || live_email.is_some();
    let active_now = if live {
        live_email.map(String::from).or_else(current_active_email)
    } else {
        None
    };
    let saved_check = |email: &str| read_saved_keyring(email).is_some();
    merge_google_accounts(&idx, real.as_deref(), active_now.as_deref(), saved_check)
}

fn merge_google_accounts(
    idx: &AccountIndex,
    real: Option<&Path>,
    active_now: Option<&str>,
    has_saved_secret: impl Fn(&str) -> bool,
) -> Vec<GoogleAccount> {
    let active_key = active_now.map(str::to_ascii_lowercase);
    let mut map: BTreeMap<String, (String, bool)> = BTreeMap::new();

    for email in &idx.saved {
        let clean = email.trim();
        if clean.is_empty() {
            continue;
        }
        let saved = has_saved_secret(clean);
        map.insert(clean.to_ascii_lowercase(), (clean.to_string(), saved));
    }

    if let Some(dir) = real {
        let (act, old) = read_accounts_json(dir);
        for e in act.into_iter().chain(old.into_iter()) {
            let k = e.to_ascii_lowercase();
            map.entry(k).or_insert_with(|| {
                let saved = has_saved_secret(&e);
                (e, saved)
            });
        }
    }

    if let Some(act) = active_now {
        let k = act.to_ascii_lowercase();
        map.entry(k).or_insert_with(|| (act.to_string(), has_saved_secret(act)));
    }

    let mut list: Vec<GoogleAccount> = map
        .into_iter()
        .map(|(k, (email, saved))| GoogleAccount {
            email,
            active: active_key.as_deref() == Some(k.as_str()),
            saved,
        })
        .collect();

    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| a.email.to_ascii_lowercase().cmp(&b.email.to_ascii_lowercase()))
    });
    list
}

/// Switch `agy.exe`'s live Windows Credential Manager entry to a saved Google account.
/// Snapshots `current_verified_email` first (only if verified!) so another slot is never
/// overwritten by mistake. Returns `Ok(false)` if not saved yet.
pub fn activate_saved_account(email: &str, current_verified_email: Option<&str>) -> Result<bool, String> {
    let target = email.trim();
    let Some(secret) = read_saved_keyring(target) else {
        return Ok(false);
    };
    if let Some(cur) = current_verified_email.map(str::trim).filter(|s| !s.is_empty()) {
        if !cur.eq_ignore_ascii_case(target) {
            let _ = snapshot_verified_profile(cur);
        }
    }
    write_agy_keyring(&secret)?;
    clear_logged_out_marker();
    clear_cli_cache();
    sync_active_email_files(target);
    if let Some(p) = index_path() {
        let mut idx = load_index(&p);
        idx.active = Some(target.to_string());
        if !idx.saved.iter().any(|e| e.eq_ignore_ascii_case(target)) {
            idx.saved.push(target.to_string());
        }
        save_index(&p, &idx)?;
    }
    Ok(true)
}

/// Drop a corrupted/stale saved keyring slot so the user gets prompted to sign into it fresh.
pub fn purge_saved_secret(email: &str) {
    let _ = delete_saved_keyring(email.trim());
}

/// Remove a saved Google account profile from Windows Credential Manager and the index.
pub fn remove_saved_account(email: &str) -> Result<(), String> {
    let target = email.trim();
    delete_saved_keyring(target)?;
    let was_active = current_active_email().is_some_and(|a| a.eq_ignore_ascii_case(target));
    if was_active {
        delete_agy_keyring()?;
        let _ = clear_auth(true);
    }
    if let Some(p) = index_path() {
        let mut idx = load_index(&p);
        idx.saved.retain(|e| !e.eq_ignore_ascii_case(target));
        if idx.active.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(target)) {
            idx.active = None;
        }
        save_index(&p, &idx)?;
    }
    Ok(())
}

/// Clear active active-session marker in index on explicit logout (keeps saved profiles).
pub fn clear_active_in_index() {
    if let Some(p) = index_path() {
        let mut idx = load_index(&p);
        idx.active = None;
        let _ = save_index(&p, &idx);
    }
}

/// The clean home, ready to use, or None (then `agy` runs as before).
pub fn prepare() -> Option<PathBuf> {
    let real = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".gemini");
    let home = home_dir()?;
    match prepare_in(&real, &home) {
        Ok(()) => Some(home),
        Err(e) => {
            eprintln!("Antigravity clean home not ready ({e}); using the normal one");
            None
        }
    }
}

/// Environment for `agy` started in `home`.
pub fn env(home: &Path) -> Vec<(String, String)> {
    let h = home.to_string_lossy().into_owned();
    vec![("USERPROFILE".into(), h.clone()), ("HOME".into(), h)]
}

/// Remove cached Google OAuth credentials from Black Cat's clean home and mark
/// it signed out (or ready for a fresh login when `mark_logged_out` is false).
pub fn clear_auth(mark_logged_out: bool) -> std::io::Result<PathBuf> {
    let home = home_dir().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA not set"))?;
    clear_auth_in(&home, mark_logged_out)?;
    Ok(home)
}

/// Clear the logged-out marker after a fresh sign-in succeeds in `agy-home`.
pub fn clear_logged_out_marker() {
    if let Some(home) = home_dir() {
        let _ = std::fs::remove_file(home.join(".gemini").join(LOGGED_OUT_MARKER));
    }
}

pub fn extract_revoke_token(json_text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json_text.trim()).ok()?;
    for key in ["refresh_token", "access_token"] {
        if let Some(t) = v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            return Some(t.to_string());
        }
    }
    None
}

fn clear_auth_in(home: &Path, mark_logged_out: bool) -> std::io::Result<()> {
    let g = home.join(".gemini");
    std::fs::create_dir_all(&g)?;
    for f in AUTH_FILES {
        let p = g.join(f);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
    let marker = g.join(LOGGED_OUT_MARKER);
    if mark_logged_out {
        std::fs::write(&marker, "1")?;
    } else if marker.is_file() {
        let _ = std::fs::remove_file(&marker);
    }
    let settings = g.join("settings.json");
    if std::fs::read_to_string(&settings).ok().as_deref() != Some(SETTINGS) {
        std::fs::write(&settings, SETTINGS)?;
    }
    clear_cli_cache_in(home);
    Ok(())
}

fn active_email(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("google_accounts.json")).ok()?;
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    v.get("active").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn prepare_in(real: &Path, home: &Path) -> std::io::Result<()> {
    let g = home.join(".gemini");
    std::fs::create_dir_all(&g)?;
    let settings = g.join("settings.json");
    if std::fs::read_to_string(&settings).ok().as_deref() != Some(SETTINGS) {
        std::fs::write(&settings, SETTINGS)?;
    }
    // If the user explicitly logged out in Black Cat, keep the clean home empty
    // until they sign in again (so the old ~/.gemini account isn't copied back).
    if g.join(LOGGED_OUT_MARKER).is_file() {
        return Ok(());
    }
    // If the user switched Google accounts in ~/.gemini (newer google_accounts.json
    // with a different active email), force-sync all auth files even if agy-home's
    // old oauth_creds.json had a more recent refresh mtime.
    let real_acct = real.join("google_accounts.json");
    let dst_acct = g.join("google_accounts.json");
    let account_switched = real_acct.is_file()
        && newer(&real_acct, &dst_acct)
        && active_email(real) != active_email(&g);

    for f in AUTH_FILES {
        let (src, dst) = (real.join(f), g.join(f));
        if src.is_file() && (account_switched || newer(&src, &dst)) {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// `src` is newer than `dst` (or `dst` is missing). A token `agy` refreshed in
/// the clean home is newer, so the user's older copy doesn't overwrite it.
fn newer(src: &Path, dst: &Path) -> bool {
    let m = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (m(src), m(dst)) {
        (_, None) => true,
        (Some(s), Some(d)) => s > d,
        (None, Some(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("blackcat-agy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_sign_in_files_and_plain_settings_are_set_up() {
        let (real, home) = (temp("real"), temp("home"));
        std::fs::write(real.join("oauth_creds.json"), "creds").unwrap();
        std::fs::write(real.join(UNIFIED_MARKER), "").unwrap();
        std::fs::write(real.join("settings.json"), "{\"hooks\":{}}").unwrap();
        std::fs::create_dir_all(real.join("config")).unwrap();
        std::fs::write(real.join("config").join("mcp_config.json"), "{}").unwrap();

        prepare_in(&real, &home).unwrap();
        let g = home.join(".gemini");
        assert_eq!(std::fs::read_to_string(g.join("oauth_creds.json")).unwrap(), "creds");
        assert!(g.join(UNIFIED_MARKER).is_file(), "unified session marker is copied");
        assert_eq!(std::fs::read_to_string(g.join("settings.json")).unwrap(), SETTINGS);
        assert!(!g.join("config").exists(), "no MCP servers or plugins");
        assert!(!g.join("google_accounts.json").exists(), "missing files are skipped");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_refreshed_token_in_the_clean_home_is_kept() {
        let (real, home) = (temp("real2"), temp("home2"));
        std::fs::write(real.join("oauth_creds.json"), "old").unwrap();
        prepare_in(&real, &home).unwrap();
        // agy refreshes the token later, in the clean home.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(home.join(".gemini").join("oauth_creds.json"), "refreshed").unwrap();

        prepare_in(&real, &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".gemini").join("oauth_creds.json")).unwrap(), "refreshed");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn clear_auth_blocks_recopy_and_account_switch_overwrites_stale_token() {
        let (real, home) = (temp("real3"), temp("home3"));
        std::fs::write(real.join("oauth_creds.json"), "acctA-token").unwrap();
        std::fs::write(real.join("google_accounts.json"), r#"{"active":"a@gmail.com"}"#).unwrap();
        prepare_in(&real, &home).unwrap();

        // Logout inside Black Cat: clears creds and prevents re-copying acctA.
        clear_auth_in(&home, true).unwrap();
        prepare_in(&real, &home).unwrap();
        assert!(!home.join(".gemini").join("oauth_creds.json").exists());

        // Clear marker and simulate switching to acctB in real ~/.gemini even when home had a newer token.
        clear_auth_in(&home, false).unwrap();
        prepare_in(&real, &home).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(home.join(".gemini").join("oauth_creds.json"), "acctA-refreshed").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(real.join("google_accounts.json"), r#"{"active":"b@gmail.com"}"#).unwrap();
        std::fs::write(real.join("oauth_creds.json"), "acctB-token").unwrap();

        prepare_in(&real, &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".gemini").join("oauth_creds.json")).unwrap(), "acctB-token");

        let _ = std::fs::remove_dir_all(&real);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn extracts_refresh_or_access_token_for_revoke() {
        assert_eq!(extract_revoke_token(r#"{"refresh_token":"rt1","access_token":"at1"}"#).as_deref(), Some("rt1"));
        assert_eq!(extract_revoke_token(r#"{"access_token":"at2"}"#).as_deref(), Some("at2"));
        assert_eq!(extract_revoke_token("{}"), None);
    }

    #[test]
    fn env_points_both_home_variables_at_it() {
        let e = env(Path::new("C:\\x"));
        assert!(e.contains(&("USERPROFILE".into(), "C:\\x".into())));
        assert!(e.contains(&("HOME".into(), "C:\\x".into())));
    }

    #[test]
    fn merges_saved_keyring_profiles_and_existing_old_google_accounts() {
        let real = temp("real_m2");
        std::fs::write(real.join("google_accounts.json"), r#"{"active":"a@gmail.com","old":["old@gmail.com"]}"#).unwrap();

        let idx = AccountIndex {
            active: Some("a@gmail.com".into()),
            saved: vec!["a@gmail.com".into(), "work@gmail.com".into()],
        };
        let list = merge_google_accounts(&idx, Some(&real), Some("a@gmail.com"), |e| {
            e.eq_ignore_ascii_case("a@gmail.com") || e.eq_ignore_ascii_case("work@gmail.com")
        });
        assert_eq!(list.len(), 3);
        assert_eq!(list[0], GoogleAccount { email: "a@gmail.com".into(), active: true, saved: true });
        assert_eq!(list[1], GoogleAccount { email: "work@gmail.com".into(), active: false, saved: true });
        assert_eq!(list[2], GoogleAccount { email: "old@gmail.com".into(), active: false, saved: false });

        // Rejects path traversal
        assert!(account_dir_name("../evil@gmail.com").is_none());
        assert!(account_dir_name("not-an-email").is_none());

        let _ = std::fs::remove_dir_all(&real);
    }

    #[test]
    fn sync_google_accounts_json_keeps_history_and_updates_active() {
        let dir = temp("sync_ga");
        std::fs::write(dir.join("google_accounts.json"), r#"{"active":"a@gmail.com","old":["legacy@gmail.com"]}"#).unwrap();
        write_active_in_google_accounts_json(&dir, "b@gmail.com").unwrap();
        let (act, old) = read_accounts_json(&dir);
        assert_eq!(act.as_deref(), Some("b@gmail.com"));
        assert!(old.contains(&"a@gmail.com".to_string()) && old.contains(&"legacy@gmail.com".to_string()));
        write_active_in_google_accounts_json(&dir, "a@gmail.com").unwrap();
        let (act2, old2) = read_accounts_json(&dir);
        assert_eq!(act2.as_deref(), Some("a@gmail.com"));
        assert!(!old2.iter().any(|e| e.eq_ignore_ascii_case("a@gmail.com")));
        assert!(old2.iter().any(|e| e.eq_ignore_ascii_case("b@gmail.com")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Read-only live check against Windows Credential Manager (`gemini:antigravity`).
    /// cargo test --lib real_agy_keyring_readable -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_agy_keyring_readable() {
        let len = read_agy_keyring().map(|b| b.len());
        println!("gemini:antigravity keyring bytes={len:?}, active={:?}", current_active_email());
        assert!(len.is_some(), "expected live gemini:antigravity entry in Windows Credential Manager");
    }
}
