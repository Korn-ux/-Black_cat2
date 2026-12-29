//! Sign in, switch account and sign out of the monthly-plan CLIs, from
//! Settings → Brain. Each CLI does its own sign-in in the browser; Black Cat only
//! starts its commands and reads whether it is signed in. No password or
//! token passes through Black Cat, and its output is never shown as-is (it could
//! hold part of a key): only the fields below.

use super::agent_cli::{self, Kind};
use super::cli_accounts::{self, CliAccount};
use serde::Serialize;
use serde_json::Value;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// A sign-in left open in the browser this long is given up.
const LOGIN_SECS: u64 = 600;
const QUICK_SECS: u64 = 30;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct AccountStatus {
    pub installed: bool,
    pub logged_in: bool,
    /// "plan" (subscription), "api" (pay-per-use key), "other" or "none".
    pub method: String,
    pub email: Option<String>,
    pub plan: Option<String>,
}

#[derive(Default)]
pub struct LoginState {
    cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    code_tx: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
}

fn kind(provider: &str) -> Result<Kind, String> {
    Kind::from_id(provider).ok_or_else(|| format!("{provider} is not a monthly-plan brain"))
}

fn status_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity => &["models"],
        Kind::GeminiCli => &["--version"],
        Kind::ClaudeCli => &["auth", "status"],
        Kind::CodexCli => &["login", "status"],
    }
}

fn login_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity | Kind::GeminiCli => &[],
        Kind::ClaudeCli => &["auth", "login"],
        Kind::CodexCli => &["login"],
    }
}

fn logout_args(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Antigravity | Kind::GeminiCli => &[],
        Kind::ClaudeCli => &["auth", "logout"],
        Kind::CodexCli => &["logout"],
    }
}

fn first_str(v: &Value, ptrs: &[&str]) -> Option<String> {
    ptrs.iter().find_map(|p| v.pointer(p).and_then(Value::as_str)).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// `claude auth status` (JSON; exit 0 = signed in). Only `authMethod` is
/// documented, so email and plan are read from the likely field names.
pub fn parse_claude(out: &str, ok: bool) -> AccountStatus {
    let v: Value = serde_json::from_str(out.trim()).unwrap_or_default();
    let method = match first_str(&v, &["/authMethod"]).as_deref() {
        Some("claude.ai") | Some("oauth_token") => "plan",
        Some("api_key") | Some("api_key_helper") => "api",
        Some("none") | None => "none",
        Some(_) => "other",
    };
    let logged_in = ok && method != "none";
    AccountStatus {
        installed: true,
        logged_in,
        method: if logged_in { method } else { "none" }.into(),
        email: first_str(&v, &["/email", "/emailAddress", "/account/email", "/account/emailAddress", "/user/email"]).filter(|_| logged_in),
        plan: first_str(&v, &["/subscriptionType", "/subscription", "/plan", "/account/subscriptionType"]).filter(|_| logged_in),
    }
}

/// `codex login status`: "Logged in using ChatGPT", "Logged in using an API
/// key - sk-…" or "Not logged in". Only the kind is kept, never the text.
pub fn parse_codex(out: &str) -> AccountStatus {
    let l = out.to_lowercase();
    let method = if l.contains("not logged in") || !l.contains("logged in") {
        "none"
    } else if l.contains("chatgpt") {
        "plan"
    } else if l.contains("api key") {
        "api"
    } else {
        "other"
    };
    AccountStatus { installed: true, logged_in: method != "none", method: method.into(), email: None, plan: None }
}

/// `%USERPROFILE%\.gemini\google_accounts.json` (`{"active": "user@gmail.com"}`).
pub fn parse_agy_accounts(json_text: &str) -> AccountStatus {
    let v: Value = serde_json::from_str(json_text.trim()).unwrap_or_default();
    match first_str(&v, &["/active"]) {
        Some(email) => AccountStatus {
            installed: true,
            logged_in: true,
            method: "plan".into(),
            email: Some(email),
            plan: Some("Antigravity".into()),
        },
        None => AccountStatus { installed: true, method: "none".into(), ..Default::default() },
    }
}

/// The first web address in a line (the sign-in page, if the browser didn't open).
pub fn find_url(line: &str) -> Option<String> {
    cli_accounts::find_clean_url(line)
}

fn command(k: Kind, args: &[&str]) -> Result<tokio::process::Command, String> {
    let (program, mut pre) = agent_cli::program(k).ok_or("not installed")?;
    pre.extend(args.iter().map(|s| s.to_string()));
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(pre).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(cmd)
}

/// Run a short command: (exit ok, stdout, stderr).
async fn quick(k: Kind, args: &[&str]) -> Result<(bool, String, String), String> {
    let out = tokio::time::timeout(Duration::from_secs(QUICK_SECS), command(k, args)?.output())
        .await
        .map_err(|_| "ບໍ່ຕອບພາຍໃນ 30 ວິ".to_string())?
        .map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((out.status.success(), text(&out.stdout), text(&out.stderr)))
}

/// Force Google OAuth URLs to show the account picker every time when switching.
pub fn force_select_account(url: &str) -> String {
    if !url.contains("accounts.google.com") || url.contains("prompt=select_account") {
        return url.to_string();
    }
    if url.contains("prompt=") {
        let mut out = String::with_capacity(url.len() + 16);
        let mut rest = url;
        while let Some(i) = rest.find("prompt=") {
            out.push_str(&rest[..i]);
            out.push_str("prompt=select_account");
            let after = &rest[i + "prompt=".len()..];
            rest = match after.find('&') {
                Some(amp) => &after[amp..],
                None => "",
            };
        }
        out.push_str(rest);
        return out;
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}prompt=select_account")
}

/// Force Google OAuth URLs to show the account picker every time when switching,
/// and optionally prefill `login_hint` when signing into a specific existing account.
pub fn force_select_account_with_hint(url: &str, login_hint: Option<&str>) -> String {
    let mut out = force_select_account(url);
    if let Some(hint) = login_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if out.contains("accounts.google.com") && !out.contains("login_hint=") {
            let encoded = pct_encode(hint);
            let sep = if out.contains('?') { '&' } else { '?' };
            out = format!("{out}{sep}login_hint={encoded}");
        }
    }
    out
}

fn pct_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Parse the authenticated Google email from `agy.exe`'s log output
/// (`OAuth: authenticated successfully as user@gmail.com` or `applyAuthResult: email=user@gmail.com, ...`).
pub fn extract_agy_log_email(text: &str) -> Option<String> {
    if let Some(e) = cli_accounts::parse_agy_login_status(text) {
        return Some(e);
    }
    for line in text.lines().rev() {
        if let Some(i) = line.find("authenticated successfully as ") {
            let rest = line[i + "authenticated successfully as ".len()..].trim();
            let email: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != ',' && *c != ';').collect();
            if email.contains('@') {
                return Some(email);
            }
        }
        if let Some(i) = line.find("applyAuthResult: email=") {
            let rest = line[i + "applyAuthResult: email=".len()..].trim();
            let email: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != ',' && *c != ';').collect();
            if email.contains('@') {
                return Some(email);
            }
        }
    }
    None
}

/// Query Google's userinfo endpoint using the live `access_token` inside `agy.exe`'s
/// Windows Credential Manager entry (fallback when `agy login --status` isn't available).
async fn fetch_google_email_from_keyring() -> Option<String> {
    let secret = super::agy_home::read_agy_keyring()?;
    let token = super::agy_home::extract_access_token(&secret)?;
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let resp = client
        .get("https://www.googleapis.com/oauth2/v2/userinfo")
        .bearer_auth(&token)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    first_str(&v, &["/email"])
}

/// Resolve the authoritative currently authenticated Google email:
/// 1) `agy login --status`, 2) Google userinfo, 3) `~/.gemini/google_accounts.json` / index.
async fn verify_agy_live_email() -> Option<String> {
    if !super::agy_home::has_live_keyring() {
        return None;
    }
    if let Some(cli_email) = cli_accounts::query_agy_cli_email().await {
        return Some(cli_email);
    }
    if let Some(userinfo_email) = fetch_google_email_from_keyring().await {
        return Some(userinfo_email);
    }
    super::agy_home::current_active_email()
}

async fn status(k: Kind) -> AccountStatus {
    if agent_cli::program(k).is_none() {
        return AccountStatus { method: "none".into(), ..Default::default() };
    }
    if k == Kind::Antigravity {
        let has_kr = super::agy_home::has_live_keyring();
        let email = if has_kr {
            verify_agy_live_email().await
        } else {
            cli_accounts::query_agy_cli_email().await
        };
        if !has_kr && email.is_none() {
            return AccountStatus { installed: true, method: "none".into(), ..Default::default() };
        }
        if let Some(ref e) = email {
            super::agy_home::reconcile_live_email(Some(e));
        }
        return AccountStatus {
            installed: true,
            logged_in: true,
            method: "plan".into(),
            email,
            plan: Some("Antigravity".into()),
        };
    }
    if k == Kind::GeminiCli {
        return gemini_cli_status();
    }
    match quick(k, status_args(k)).await {
        Ok((ok, out, err)) => match k {
            Kind::Antigravity | Kind::GeminiCli => AccountStatus { installed: true, method: "none".into(), ..Default::default() },
            Kind::ClaudeCli => {
                let s = parse_claude(&out, ok);
                cli_accounts::sync_claude_live(&s);
                s
            }
            Kind::CodexCli => {
                let mut s = parse_codex(&format!("{out}\n{err}"));
                if s.logged_in {
                    let (em, pl) = cli_accounts::sync_codex_live(true);
                    s.email = em;
                    s.plan = pl;
                }
                s
            }
        },
        Err(e) => {
            eprintln!("{} status: {e}", k.name());
            AccountStatus { installed: true, method: "none".into(), ..Default::default() }
        }
    }
}

#[tauri::command]
pub async fn plan_account(provider: String) -> Result<AccountStatus, String> {
    Ok(status(kind(&provider)?).await)
}

fn spawn_code_writer(
    state: &State<'_, LoginState>,
    stdin_opt: Option<tokio::process::ChildStdin>,
) -> tokio::sync::oneshot::Receiver<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if let Ok(mut c) = state.cancel.lock() {
        *c = Some(tx);
    }
    let (code_tx, mut code_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Ok(mut c) = state.code_tx.lock() {
        *c = Some(code_tx);
    }
    if let Some(mut stdin) = stdin_opt {
        tokio::spawn(async move {
            while let Some(code) = code_rx.recv().await {
                let line = format!("{}\n", code.trim());
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stdin.flush().await;
            }
        });
    }
    rx
}

fn clear_login_handles(state: &State<'_, LoginState>) {
    if let Ok(mut c) = state.cancel.lock() {
        c.take();
    }
    if let Ok(mut c) = state.code_tx.lock() {
        c.take();
    }
}

fn watch_cli_urls(
    app: &AppHandle,
    stdout: Option<tokio::process::ChildStdout>,
    stderr: Option<tokio::process::ChildStderr>,
    login_hint: Option<String>,
) {
    let browser_opened = Arc::new(AtomicBool::new(false));
    for stream in [
        stdout.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        stderr.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let app = app.clone();
        let hint = login_hint.clone();
        let opened = browser_opened.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = find_url(&line) {
                    let forced = force_select_account_with_hint(&url, hint.as_deref());
                    let _ = app.emit("plan-login-url", &forced);
                    if !opened.swap(true, Ordering::SeqCst) {
                        let _ = app.opener().open_url(&forced, None::<&str>);
                    }
                }
            }
        });
    }
}

/// Start the CLI's sign-in and wait for it to finish.
#[tauri::command]
pub async fn plan_login(app: AppHandle, state: State<'_, LoginState>, provider: String) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    if k == Kind::Antigravity {
        return login_antigravity(app, state, None).await;
    }
    if k == Kind::GeminiCli {
        let st = gemini_cli_status();
        if st.logged_in {
            return Ok(st);
        }
        return Err("ເປີດ Terminal ແລ້ວພິມ gemini ເພື່ອ login ດ້ວຍບັນຊີ Google ກ່ອນ, ແລ້ວກົດ ↻ ໃນໜ້ານີ້".into());
    }
    login_cli_other(app, state, k, None).await
}

async fn login_cli_other(
    app: AppHandle,
    state: State<'_, LoginState>,
    k: Kind,
    email_hint: Option<String>,
) -> Result<AccountStatus, String> {
    let mut owned_args: Vec<String> = login_args(k).iter().map(|s| (*s).to_string()).collect();
    if k == Kind::ClaudeCli {
        owned_args.push("--claudeai".into());
        if let Some(ref hint) = email_hint {
            if !hint.trim().is_empty() {
                owned_args.push("--email".into());
                owned_args.push(hint.trim().to_string());
            }
        }
    }
    let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
    let mut cmd = command(k, &arg_refs)?;
    cmd.stdin(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut rx = spawn_code_writer(&state, child.stdin.take());
    watch_cli_urls(&app, child.stdout.take(), child.stderr.take(), email_hint);

    let outcome = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(LOGIN_SECS), child.wait()) => match r {
            Ok(Ok(st)) if st.success() => Ok(()),
            Ok(Ok(_)) => Err("ການ login ບໍ່ສຳເລັດ — ລອງໃໝ່ອີກເທື່ອ".to_string()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("ໝົດເວລາ: ບໍ່ໄດ້ login ພາຍໃນ 10 ນາທີ".to_string()),
        },
        _ = &mut rx => Err("ຍົກເລີກແລ້ວ".to_string()),
    };
    let _ = child.kill().await;
    clear_login_handles(&state);
    outcome?;
    Ok(status(k).await)
}

/// Sign in to Antigravity using `agy login --no-browser` so Black Cat controls the
/// browser OAuth URL (`prompt=select_account` + optional `login_hint`), avoids
/// double browser tabs, supports pasted auth codes, and verifies identity with
/// `agy login --status`.
async fn login_antigravity(
    app: AppHandle,
    state: State<'_, LoginState>,
    login_hint: Option<String>,
) -> Result<AccountStatus, String> {
    let previous = verify_agy_live_email().await;
    if let Some(ref prev) = previous {
        let _ = super::agy_home::snapshot_verified_profile(prev);
    }
    super::agy_home::delete_agy_keyring()?;
    let _ = super::agy_home::clear_auth(false);

    let mut cmd = command(Kind::Antigravity, &["login", "--no-browser"])?;
    cmd.stdin(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut rx = spawn_code_writer(&state, child.stdin.take());
    watch_cli_urls(&app, child.stdout.take(), child.stderr.take(), login_hint.clone());

    let outcome = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(LOGIN_SECS), child.wait()) => match r {
            Ok(Ok(_)) if super::agy_home::has_live_keyring() || cli_accounts::query_agy_cli_email().await.is_some() => Ok(()),
            Ok(Ok(_)) => Err("ຍັງບໍ່ໄດ້ login (ກົດລອງໃໝ່ອີກເທື່ອ)".to_string()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("ໝົດເວລາ: ບໍ່ໄດ້ login ພາຍໃນ 10 ນາທີ".to_string()),
        },
        _ = &mut rx => Err("ຍົກເລີກແລ້ວ".to_string()),
    };
    let _ = child.kill().await;
    clear_login_handles(&state);

    if let Err(err) = outcome {
        if let Some(ref prev) = previous {
            let _ = super::agy_home::activate_saved_account(prev, None);
        }
        return Err(err);
    }

    let live_email = match cli_accounts::query_agy_cli_email().await {
        Some(e) => Some(e),
        None => verify_agy_live_email().await,
    };
    let resolved = live_email.as_deref().or(login_hint.as_deref());
    super::agy_home::clear_logged_out_marker();
    let _ = super::agy_home::save_logged_in_account(resolved);
    let _ = super::agy_home::prepare();
    Ok(status(Kind::Antigravity).await)
}

#[tauri::command]
pub fn plan_login_code(state: State<'_, LoginState>, code: String) -> Result<(), String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err("ກະລຸນາວາງລະຫັດ (code) ກ່ອນ".into());
    }
    let tx = state.code_tx.lock().ok().and_then(|c| c.clone()).ok_or("ບໍ່ມີການ login ທີ່ກຳລັງລໍຖ້າຢູ່")?;
    tx.send(trimmed.to_string()).map_err(|_| "ສົ່ງລະຫັດບໍ່ໄດ້: ລອງກົດ login ໃໝ່".to_string())
}

#[tauri::command]
pub async fn google_accounts() -> Result<Vec<super::agy_home::GoogleAccount>, String> {
    let live = verify_agy_live_email().await;
    Ok(super::agy_home::list_google_accounts_with_live(live.as_deref()))
}

#[tauri::command]
pub async fn google_account_switch(
    app: AppHandle,
    state: State<'_, LoginState>,
    email: String,
) -> Result<AccountStatus, String> {
    let cur = verify_agy_live_email().await;
    if super::agy_home::activate_saved_account(&email, cur.as_deref())? {
        // Verify that the restored credential actually authenticates as `email`!
        let verified = verify_agy_live_email().await;
        if verified.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(email.trim())) {
            return Ok(status(Kind::Antigravity).await);
        }
        // Stale/corrupted keyring slot from an earlier bug: purge it and re-auth that email.
        super::agy_home::purge_saved_secret(&email);
    }
    login_antigravity(app, state, Some(email)).await
}

#[tauri::command]
pub async fn google_account_add(
    app: AppHandle,
    state: State<'_, LoginState>,
) -> Result<AccountStatus, String> {
    login_antigravity(app, state, None).await
}

#[tauri::command]
pub async fn google_account_remove(email: String) -> Result<AccountStatus, String> {
    super::agy_home::remove_saved_account(&email)?;
    Ok(status(Kind::Antigravity).await)
}

/// Unified multi-account list for any monthly-plan CLI (`antigravity`, `claude-cli`, `codex-cli`).
#[tauri::command]
pub async fn cli_accounts(provider: String) -> Result<Vec<CliAccount>, String> {
    let k = kind(&provider)?;
    match k {
        Kind::Antigravity => {
            let live = verify_agy_live_email().await;
            Ok(super::agy_home::list_google_accounts_with_live(live.as_deref())
                .into_iter()
                .map(|g| CliAccount {
                    email: g.email,
                    active: g.active,
                    saved: g.saved,
                    plan: Some("Antigravity".into()),
                })
                .collect())
        }
        Kind::CodexCli => {
            let st = status(Kind::CodexCli).await;
            Ok(cli_accounts::list_codex_accounts(st.email.as_deref(), st.plan.as_deref()))
        }
        Kind::ClaudeCli => {
            let st = status(Kind::ClaudeCli).await;
            Ok(cli_accounts::list_claude_accounts(st.email.as_deref(), st.plan.as_deref()))
        }
        Kind::GeminiCli => {
            let st = gemini_cli_status();
            Ok(st
                .email
                .into_iter()
                .map(|email| CliAccount { email, active: true, saved: false, plan: st.plan.clone() })
                .collect())
        }
    }
}

/// Unified account switch for any monthly-plan CLI.
#[tauri::command]
pub async fn cli_account_switch(
    app: AppHandle,
    state: State<'_, LoginState>,
    provider: String,
    email: String,
) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    match k {
        Kind::Antigravity => google_account_switch(app, state, email).await,
        Kind::GeminiCli => Ok(gemini_cli_status()),
        Kind::CodexCli => {
            if cli_accounts::activate_codex_account(&email)? {
                let st = status(Kind::CodexCli).await;
                if st.logged_in && st.email.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(email.trim())) {
                    return Ok(st);
                }
            }
            let _ = quick(Kind::CodexCli, logout_args(Kind::CodexCli)).await;
            login_cli_other(app, state, Kind::CodexCli, Some(email)).await
        }
        Kind::ClaudeCli => {
            if cli_accounts::activate_claude_account(&email)? {
                let st = status(Kind::ClaudeCli).await;
                if st.logged_in && st.email.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(email.trim())) {
                    return Ok(st);
                }
            }
            let _ = quick(Kind::ClaudeCli, logout_args(Kind::ClaudeCli)).await;
            login_cli_other(app, state, Kind::ClaudeCli, Some(email)).await
        }
    }
}

#[tauri::command]
pub async fn cli_account_remove(provider: String, email: String) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    match k {
        Kind::Antigravity => google_account_remove(email).await,
        Kind::CodexCli => {
            cli_accounts::remove_cli_account("codex", &email)?;
            Ok(status(Kind::CodexCli).await)
        }
        Kind::ClaudeCli => {
            cli_accounts::remove_cli_account("claude", &email)?;
            Ok(status(Kind::ClaudeCli).await)
        }
        Kind::GeminiCli => Ok(gemini_cli_status()),
    }
}

fn gemini_cli_status() -> AccountStatus {
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
    let gdir = home.map(|h| h.join(".gemini"));
    let has_oauth = gdir.as_ref().is_some_and(|d| d.join("oauth_creds.json").is_file());
    let email = gdir
        .as_ref()
        .and_then(|d| std::fs::read_to_string(d.join("google_accounts.json")).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("active").and_then(Value::as_str).map(str::to_string))
        .filter(|e| !e.trim().is_empty());
    if has_oauth || email.is_some() {
        return AccountStatus {
            installed: true,
            logged_in: true,
            method: "plan".into(),
            email,
            plan: Some("Gemini CLI".into()),
        };
    }
    if std::env::var("GEMINI_API_KEY").ok().is_some_and(|k| !k.trim().is_empty()) {
        return AccountStatus {
            installed: true,
            logged_in: true,
            method: "api".into(),
            email: None,
            plan: Some("API key".into()),
        };
    }
    AccountStatus { installed: true, method: "none".into(), ..Default::default() }
}

#[tauri::command]
pub fn plan_login_cancel(state: State<'_, LoginState>) {
    if let Some(tx) = state.cancel.lock().ok().and_then(|mut c| c.take()) {
        let _ = tx.send(());
    }
}

#[tauri::command]
pub async fn plan_logout(provider: String) -> Result<AccountStatus, String> {
    let k = kind(&provider)?;
    if k == Kind::Antigravity {
        super::agy_home::delete_agy_keyring()?;
        super::agy_home::clear_active_in_index();
        super::agy_home::clear_auth(true).map_err(|e| e.to_string())?;
        return Ok(status(k).await);
    }
    if k == Kind::GeminiCli {
        if let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) {
            let _ = std::fs::remove_file(home.join(".gemini").join("oauth_creds.json"));
        }
        return Ok(gemini_cli_status());
    }
    if k == Kind::CodexCli {
        let _ = cli_accounts::sync_codex_live(true);
    }
    quick(k, logout_args(k)).await?;
    Ok(status(k).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_status_json() {
        let s = parse_claude(r#"{"loggedIn":true,"authMethod":"claude.ai","email":"a@b.c","subscriptionType":"max"}"#, true);
        assert_eq!((s.logged_in, s.method.as_str(), s.email.as_deref(), s.plan.as_deref()), (true, "plan", Some("a@b.c"), Some("max")));
        let api = parse_claude(r#"{"authMethod":"api_key"}"#, true);
        assert_eq!((api.logged_in, api.method.as_str()), (true, "api"));
        let none = parse_claude(r#"{"authMethod":"none","email":"old@x.y"}"#, false);
        assert_eq!((none.logged_in, none.method.as_str(), none.email), (false, "none", None));
        assert!(!parse_claude("not json", true).logged_in);
        assert_eq!(parse_claude(r#"{"authMethod":"claude.ai","account":{"email":"n@e.st"}}"#, true).email.as_deref(), Some("n@e.st"));
    }

    #[test]
    fn codex_status_text_never_kept() {
        assert_eq!(parse_codex("Logged in using ChatGPT\n").method, "plan");
        let api = parse_codex("Logged in using an API key - sk-proj-***abcd\n");
        assert_eq!((api.method.as_str(), api.email, api.plan), ("api", None, None));
        assert!(!parse_codex("Not logged in\n").logged_in);
        assert!(!parse_codex("").logged_in);
    }

    #[test]
    fn sign_in_page_is_found_in_a_line() {
        assert_eq!(
            find_url("If the browser didn't open, visit: https://auth.openai.com/oauth/authorize?a=1&b=2 then wait").as_deref(),
            Some("https://auth.openai.com/oauth/authorize?a=1&b=2")
        );
        assert_eq!(find_url("open \"https://claude.ai/oauth?x=y\"").as_deref(), Some("https://claude.ai/oauth?x=y"));
        assert_eq!(find_url("no link here"), None);
        assert_eq!(find_url("https://"), None);
    }

    #[test]
    fn only_plan_brains_have_accounts() {
        assert!(kind("antigravity").is_ok() && kind("gemini-cli").is_ok() && kind("claude-cli").is_ok() && kind("codex-cli").is_ok());
        assert!(kind("gemini").is_err());
        assert_eq!(login_args(Kind::ClaudeCli), &["auth", "login"]);
        assert_eq!(logout_args(Kind::CodexCli), &["logout"]);
    }

    #[test]
    fn forces_google_select_account_prompt() {
        assert_eq!(
            force_select_account("https://accounts.google.com/o/oauth2/v2/auth?client_id=123&scope=email"),
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=123&scope=email&prompt=select_account"
        );
        assert_eq!(
            force_select_account("https://accounts.google.com/o/oauth2/v2/auth?prompt=consent&client_id=123"),
            "https://accounts.google.com/o/oauth2/v2/auth?prompt=select_account&client_id=123"
        );
        assert_eq!(
            force_select_account("https://accounts.google.com/o/oauth2/v2/auth?prompt=select_account"),
            "https://accounts.google.com/o/oauth2/v2/auth?prompt=select_account"
        );
        assert_eq!(
            force_select_account("https://claude.ai/oauth?a=1"),
            "https://claude.ai/oauth?a=1"
        );
        assert_eq!(
            force_select_account_with_hint(
                "https://accounts.google.com/o/oauth2/v2/auth?client_id=123",
                Some("user@gmail.com")
            ),
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=123&prompt=select_account&login_hint=user%40gmail.com"
        );
    }

    #[test]
    fn agy_accounts_json() {
        let s = parse_agy_accounts(r#"{"active":"bham1669@gmail.com","old":["x@y.z"]}"#);
        assert_eq!((s.installed, s.logged_in, s.method.as_str(), s.email.as_deref(), s.plan.as_deref()), (true, true, "plan", Some("bham1669@gmail.com"), Some("Antigravity")));
        assert!(!parse_agy_accounts("{}").logged_in);
    }

    #[test]
    fn extracts_email_from_agy_log_lines() {
        let log1 = "I1207 09:21:28.791 server_oauth.go:221] applyAuthResult: email=bham1669@gmail.com, authMethod=consumer, quotaProject=\n\
                    I1207 09:21:28.791 server_oauth.go:226] OAuth: authenticated successfully as bham1669@gmail.com\n";
        assert_eq!(extract_agy_log_email(log1).as_deref(), Some("bham1669@gmail.com"));

        let log2 = "I1207 09:21:28.791 server_oauth.go:221] applyAuthResult: email=work@example.com, authMethod=consumer\n";
        assert_eq!(extract_agy_log_email(log2).as_deref(), Some("work@example.com"));

        assert_eq!(extract_agy_log_email("no auth yet"), None);
    }

    /// Reads the real Codex sign-in state (changes nothing):
    /// cargo test --lib real_codex_account -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_codex_account() {
        let s = tauri::async_runtime::block_on(status(Kind::CodexCli));
        println!("{s:?}");
        assert!(s.installed);
    }
}
