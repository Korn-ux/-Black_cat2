//! Hands and eyes: tools the model can call, each checked against the user's
//! permissions before it runs, and logged.
//!
//! Events to the UI:
//! - `tool-ask`: AskDto — show Allow / Deny (answer with `tool_answer`)
//! - `tool-ask-done`: id — that question is settled (answered, timed out, stopped)
//! - `tool-step`: StepDto — a step started / finished (for the progress list)
//! - `tool-looking`: bool — she is looking at the screen
//! - `tool-stopped` — the stop key was pressed

pub mod catalog;
pub mod exec;
pub mod job_call;
pub mod project;
pub mod run_check;
mod validate;
pub mod web;
mod commands;
mod describe;
pub(crate) mod files;
mod doc_text;
mod image_gen;
mod input;
pub(crate) mod screen;
pub mod self_adapt;
mod uia;
mod focus;
mod notes;
pub(crate) mod screen_text;

use crate::brain::{ToolCall, ToolResult, ToolSpec};
use catalog::Level;
pub use commands::*;
pub use describe::describe;

/// The knowledge base folder (DocumentsBlack Cat).
pub fn notes_root(app: &AppHandle) -> Result<PathBuf, String> {
    notes::root(app)
}

/// Create every section folder (ລົດຍົນ, ງານສ້າງສັນ, ບັນທຶກ, ເອກະສານ).
pub fn ensure_note_sections(root: &std::path::Path) {
    notes::ensure_sections(root)
}

/// Notes per section, for Settings → ຄວາມຈຳ.
pub fn note_counts(root: &std::path::Path) -> Vec<(&'static str, &'static str, usize)> {
    notes::counts(root)
}
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tokio::sync::oneshot;

/// Most tool rounds per message.
pub const MAX_ROUNDS: usize = 10;
/// Most tool rounds once the user approved a screen task (plan_task).
pub const TASK_ROUNDS: usize = 30;
/// Unanswered questions count as Deny after this.
const ASK_TIMEOUT: Duration = Duration::from_secs(120);
/// Always-on stop key.
pub const STOP_SHORTCUT: &str = "Ctrl+Alt+P";
/// Also stops, but only grabbed while a task is running.
const STOP_WHILE_RUNNING: &str = "Escape";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Run without asking.
    Auto,
    /// Show Allow / Deny every time.
    Ask,
    /// Never offered to the model.
    Off,
}

pub fn default_mode(level: Level) -> Mode {
    match level {
        Level::Safe => Mode::Auto,
        Level::Ask => Mode::Ask,
        Level::Danger => Mode::Off,
    }
}

/// Ask- and danger-level tools can never run without asking.
pub fn clamp(level: Level, mode: Mode) -> Mode {
    match (level, mode) {
        (Level::Ask | Level::Danger, Mode::Auto) => Mode::Ask,
        (_, m) => m,
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ToolSettings {
    /// Overrides of the default mode, by tool name.
    pub modes: BTreeMap<String, Mode>,
}

impl ToolSettings {
    pub fn mode(&self, tool: &catalog::Tool) -> Mode {
        clamp(tool.level, self.modes.get(tool.name).copied().unwrap_or_else(|| default_mode(tool.level)))
    }
}

pub struct ToolState {
    log_path: PathBuf,
    settings: Mutex<ToolSettings>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Answer>>>,
    /// Questions from the team's background jobs (job_call.rs): a message ending doesn't deny them.
    job_asks: Mutex<HashSet<u64>>,
    /// Read-only tools the user allowed until the app closes (catalog::SESSION_OK).
    session: Mutex<HashSet<&'static str>>,
    /// The window the user was working in before Black Cat took focus.
    work_window: Mutex<Option<isize>>,
    next_id: AtomicU64,
    cancel: AtomicBool,
    running: AtomicBool,
    /// The user approved a plan_task in this message: screen tools stop asking.
    task_ok: AtomicBool,
    last_shot: Mutex<Option<exec::Shot>>,
    /// This message's steps by call id, newest status, saved with her reply.
    turn_steps: Mutex<Vec<(String, crate::brain::chats::SavedStep)>>,
}

impl ToolState {
    pub fn new(log_path: PathBuf, settings: ToolSettings) -> Self {
        Self {
            log_path,
            settings: Mutex::new(settings),
            pending: Mutex::new(HashMap::new()),
            job_asks: Mutex::new(HashSet::new()),
            session: Mutex::new(HashSet::new()),
            work_window: Mutex::new(None),
            next_id: AtomicU64::new(1),
            cancel: AtomicBool::new(false),
            running: AtomicBool::new(false),
            task_ok: AtomicBool::new(false),
            last_shot: Mutex::new(None),
            turn_steps: Mutex::new(Vec::new()),
        }
    }

    /// Tool definitions to send this turn: everything not switched off.
    pub fn offered(&self) -> Vec<ToolSpec> {
        let s = self.settings.lock().unwrap();
        catalog::TOOLS.iter().filter(|t| s.mode(t) != Mode::Off && !catalog::TEAM_ONLY.contains(&t.name)).map(catalog::Tool::spec).collect()
    }

    /// A screen task was approved in this message (more rounds allowed).
    pub fn task_approved(&self) -> bool {
        self.task_ok.load(Ordering::SeqCst)
    }

    /// The steps of the message being answered, in order.
    pub fn turn_steps(&self) -> Vec<crate::brain::chats::SavedStep> {
        self.turn_steps.lock().map(|s| s.iter().map(|(_, st)| st.clone()).collect()).unwrap_or_default()
    }

    fn note_step(&self, call_id: &str, summary: &str, status: &str, detail: &str) {
        let failed = status == "error" || status == "denied";
        let step = crate::brain::chats::SavedStep {
            summary: summary.into(),
            status: status.into(),
            detail: if failed { exec::truncate(detail, 300) } else { String::new() },
        };
        if let Ok(mut all) = self.turn_steps.lock() {
            match all.iter_mut().find(|(id, _)| id == call_id) {
                Some((_, old)) => *old = step,
                None => all.push((call_id.to_string(), step)),
            }
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn deny_all_pending(&self) {
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(Answer::Deny);
        }
    }

    fn log(&self, entry: Value) {
        let line = entry.to_string();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log_path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn setup(app: &AppHandle) -> anyhow::Result<()> {
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let settings: ToolSettings = crate::settings::load_or_migrate(app, "tools", "tools.json");
    app.manage(ToolState::new(dir.join("tool-log.jsonl"), settings));
    if let Err(e) = app.global_shortcut().register(STOP_SHORTCUT) {
        eprintln!("stop shortcut {STOP_SHORTCUT}: {e}");
    }
    Ok(())
}

/// Is this one of the stop keys?
pub fn is_stop_shortcut(shortcut: &Shortcut) -> bool {
    [STOP_SHORTCUT, STOP_WHILE_RUNNING]
        .iter()
        .filter_map(|s| s.parse::<Shortcut>().ok())
        .any(|s| s.id() == shortcut.id())
}

/// Stop everything now: the running task, open questions, and speech.
pub fn stop(app: &AppHandle) {
    let t = app.state::<ToolState>();
    t.cancel.store(true, Ordering::SeqCst);
    crate::brain::agents::cancel_all(app);
    t.deny_all_pending();
    // The stop key also takes back "allow until the app closes".
    t.session.lock().unwrap().clear();
    t.task_ok.store(false, Ordering::SeqCst);
    let _ = app.emit("tool-controlling", false);
    if let Some(v) = app.try_state::<crate::voice::VoiceState>() {
        crate::voice::stop_speaking(&v);
        // Hang up a call too.
        if crate::voice::call::CALL_GEN.load(std::sync::atomic::Ordering::SeqCst) % 2 == 1 {
            crate::voice::call::stop(app);
        }
    }
    let _ = app.emit("tool-stopped", ());
}

/// Marks a message's tool work as running; grabs Esc as a second stop key.
pub struct TaskGuard {
    app: AppHandle,
}

impl TaskGuard {
    pub fn begin(app: &AppHandle) -> Self {
        let t = app.state::<ToolState>();
        t.cancel.store(false, Ordering::SeqCst);
        t.running.store(true, Ordering::SeqCst);
        t.task_ok.store(false, Ordering::SeqCst);
        t.turn_steps.lock().map(|mut s| s.clear()).ok();
        Self { app: app.clone() }
    }

    fn grab_escape(&self) {
        let gs = self.app.global_shortcut();
        if !gs.is_registered(STOP_WHILE_RUNNING) {
            let _ = gs.register(STOP_WHILE_RUNNING);
        }
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let t = self.app.state::<ToolState>();
        t.running.store(false, Ordering::SeqCst);
        // An approved task lasts for one message only.
        if t.task_ok.swap(false, Ordering::SeqCst) {
            let _ = self.app.emit("tool-controlling", false);
        }
        t.deny_turn_pending();
        let _ = self.app.global_shortcut().unregister(STOP_WHILE_RUNNING);
        let _ = self.app.emit("tool-looking", false);
    }
}

#[derive(Serialize, Clone)]
struct AskDto {
    id: u64,
    tool: String,
    label: String,
    level: Level,
    /// What exactly will happen, in words.
    summary: String,
    args: Value,
    /// Offer "allow until the app closes" (read-only tools only).
    session_ok: bool,
    /// plan_task: the steps to approve.
    steps: Vec<String>,
    /// Why this one needs extra care (e.g. a Send or Pay button).
    warning: Option<String>,
}

/// The user's answer to an Allow / Deny card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    Deny,
    Allow,
    /// Allow this tool until the app closes (read-only tools only).
    AllowSession,
}

#[derive(Serialize, Clone)]
struct StepDto {
    step: usize,
    call_id: String,
    tool: String,
    summary: String,
    /// "asking" | "running" | "done" | "denied" | "error"
    status: &'static str,
    detail: String,
}

/// write_file with just a file name saves in the knowledge base's documents
/// folder. The full path is filled in before the approval card is shown, so
/// the user sees exactly where it goes.
fn with_default_folder(app: &AppHandle, tool: &str, mut input: Value) -> Value {
    if tool != "write_file" {
        return input;
    }
    let Ok(root) = notes::root(app) else { return input };
    let docs = root.join(notes::DOCS_FOLDER);
    if let Some(full) = input.get("path").and_then(Value::as_str).and_then(|p| files::in_docs(p, &docs)) {
        input["path"] = Value::String(full.to_string_lossy().into_owned());
    }
    input
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Check permission, run one call, log it, report progress.
pub async fn run_call(app: &AppHandle, guard: &TaskGuard, call: &ToolCall, step: usize, local_time: &str) -> ToolResult {
    let t = app.state::<ToolState>();
    let fail = |text: String| ToolResult { call_id: call.id.clone(), text, image: None, is_error: true };
    let emit_step = |summary: &str, status: &'static str, detail: &str| {
        t.note_step(&call.id, summary, status, detail);
        let _ = app.emit(
            "tool-step",
            StepDto { step, call_id: call.id.clone(), tool: call.name.clone(), summary: summary.into(), status, detail: detail.into() },
        );
    };

    let Some(tool) = catalog::find(&call.name) else {
        return fail(format!("There is no tool called {}.", call.name));
    };
    let input = match &call.input {
        Ok(v) => v.clone(),
        Err(raw) => {
            t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": call.name, "decision": "invalid", "raw": exec::truncate(raw, 500) }));
            return fail(format!("The arguments were not valid JSON: {}. Call the tool again with valid JSON.", exec::truncate(raw, 200)));
        }
    };
    let input = with_default_folder(app, tool.name, input);
    let summary = describe(tool.name, &input);
    if let Err(e) = catalog::validate(&(tool.schema)(), &input) {
        t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "args": input, "decision": "invalid", "error": e }));
        emit_step(&summary, "error", &e);
        return fail(format!("Invalid arguments: {e}."));
    }
    let mode = t.settings.lock().unwrap().mode(tool);
    if mode == Mode::Off {
        t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "args": input, "decision": "disabled" }));
        return fail("The user has turned this tool off.".into());
    }
    if t.cancelled() {
        return fail("Stopped by the user.".into());
    }
    guard.grab_escape();
    if let Some(w) = focus::foreign_foreground() {
        *t.work_window.lock().unwrap() = Some(w);
    }

    // What a click lands on: sensitive buttons (send, pay, delete, sign in)
    // ask every time, even inside an approved task.
    let target = target_name(app, tool.name, &input).await;
    let risky = target.as_deref().is_some_and(uia::sensitive);
    let summary = match &target {
        Some(name) if tool.name == "click" => format!("{summary} · “{name}”"),
        _ => summary,
    };
    let warning = risky.then(|| format!("ປຸ່ມ “{}” ອາດສົ່ງ, ຈ່າຍເງິນ, ລຶບ ຫຼື ເຂົ້າສູ່ລະບົບ. ກວດໃຫ້ແນ່ໃຈ.", target.clone().unwrap_or_default()));
    let session_ok = catalog::SESSION_OK.contains(&tool.name) && !risky;
    let allowed_for_session = session_ok && t.session.lock().unwrap().contains(tool.name);
    let in_task = !risky && t.task_ok.load(Ordering::SeqCst) && catalog::TASK_OK.contains(&tool.name);
    let decision = if mode == Mode::Ask && allowed_for_session {
        "session"
    } else if mode == Mode::Ask && in_task {
        "task"
    } else if mode == Mode::Ask {
        emit_step(&summary, "asking", "");
        let answer = ask(app, tool, &summary, &input, session_ok, warning).await;
        if answer == Answer::AllowSession && session_ok {
            t.session.lock().unwrap().insert(tool.name);
        }
        if answer == Answer::Deny {
            let why = if t.cancelled() { "stopped" } else { "denied" };
            t.log(json!({ "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level, "args": input, "decision": why }));
            emit_step(&summary, "denied", "");
            return fail(if why == "stopped" {
                "Stopped by the user.".into()
            } else {
                "The user denied this action. Don't try it again unless they ask.".into()
            });
        }
        if tool.name == "plan_task" {
            t.task_ok.store(true, Ordering::SeqCst);
            let _ = app.emit("tool-controlling", true);
        }
        "allowed"
    } else {
        "auto"
    };

    // Typing and keys go to the focused window: give focus back first.
    if matches!(tool.name, "type_text" | "press_keys") && focus::foreign_foreground().is_none() {
        let work = *t.work_window.lock().unwrap();
        if let Some(w) = work {
            focus::restore(w);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    emit_step(&summary, "running", "");
    let looking = matches!(tool.name, "screenshot" | "read_window" | "list_windows" | "read_file" | "list_folder" | "click_element");
    if looking {
        let _ = app.emit("tool-looking", true);
    }
    let (app2, name, input2, lt) = (app.clone(), tool.name, input.clone(), local_time.to_string());
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let t = app2.state::<ToolState>();
        let ctx = exec::Ctx { app: &app2, local_time: &lt, last_shot: &t.last_shot };
        exec::run(name, &input2, &ctx)
    })
    .await
    .unwrap_or_else(|e| Err(format!("tool crashed: {e}")));
    if looking {
        let _ = app.emit("tool-looking", false);
    }

    match outcome {
        Ok(out) => {
            t.log(json!({
                "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level,
                "args": input, "decision": decision, "ok": true,
                "result": exec::truncate(&out.text, 300), "image": out.image.is_some(),
            }));
            emit_step(&summary, "done", &exec::truncate(&out.text, 120));
            ToolResult { call_id: call.id.clone(), text: out.text, image: out.image, is_error: false }
        }
        Err(e) => {
            t.log(json!({
                "time": unix_now(), "local_time": local_time, "tool": tool.name, "level": tool.level,
                "args": input, "decision": decision, "ok": false, "error": e,
            }));
            emit_step(&summary, "error", &e);
            fail(e)
        }
    }
}

/// Show Allow / Deny and wait. Deny on timeout or stop.
/// The name of what a click would press, if it can be known beforehand.
async fn target_name(app: &AppHandle, tool: &str, input: &Value) -> Option<String> {
    match tool {
        "click_element" => input.get("name").and_then(Value::as_str).map(str::to_string),
        "click" => {
            let (x, y) = screen::click_point(input, &app.state::<ToolState>().last_shot)?;
            tauri::async_runtime::spawn_blocking(move || uia::name_at(x, y)).await.ok().flatten()
        }
        _ => None,
    }
}

async fn ask(app: &AppHandle, tool: &catalog::Tool, summary: &str, input: &Value, session_ok: bool, warning: Option<String>) -> Answer {
    let steps: Vec<String> = input
        .get("steps")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let t = app.state::<ToolState>();
    let id = t.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    t.pending.lock().unwrap().insert(id, tx);
    let _ = app.emit(
        "tool-ask",
        AskDto { id, tool: tool.name.into(), label: tool.label.into(), level: tool.level, summary: summary.into(), args: input.clone(), session_ok, steps, warning },
    );
    let answer = match tokio::time::timeout(ASK_TIMEOUT, rx).await {
        Ok(Ok(a)) => a,
        _ => Answer::Deny,
    };
    t.pending.lock().unwrap().remove(&id);
    let _ = app.emit("tool-ask-done", id);
    if t.cancelled() { Answer::Deny } else { answer }
}

#[cfg(test)]
mod tests;

/// Smoke test: a note and a file round-trip in a temp folder.
pub fn notes_save_for_smoke(root: &std::path::Path) -> Result<String, String> {
    notes::save(root, "cars", "Smoke", "brake pads ok", "now")?;
    if !notes::read(root, "cars/Smoke.md")?.contains("brake pads ok") {
        return Err("note did not read back".into());
    }
    let f = root.join("code").join("hello.py");
    files::write_file(&f, "print('hi')\n", false, &root.join("appdata"))?;
    if !files::read_file(&f, 1)?.contains("print('hi')") {
        return Err("file did not read back".into());
    }
    Ok("knowledge base + files".into())
}

/// Smoke test: UI Automation can list windows.
pub fn screen_text_list() -> Result<String, String> {
    screen_text::list_windows()
}
