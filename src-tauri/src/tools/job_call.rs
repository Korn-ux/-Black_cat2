//! Tool calls from the team's background jobs (brain::agents). Same rules
//! as Black Cat's own calls: the user's mode for each tool, a card for
//! "ask", every call logged. Differences: each agent has its own short list
//! of tools (Agent::tools); nothing touches the screen; the questions aren't
//! tied to a chat message; the card names who asks. The tester reads one
//! project folder after one card per job, and asks for every command and link.

use super::{catalog, describe, exec, notes, project, run_check, web, AskDto, Answer, Mode, ToolState};
use crate::brain::{ToolCall, ToolResult};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

/// A job may wait a while for the user (they may be away from the computer).
const JOB_ASK_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, PartialEq)]
enum Refusal {
    Off,
    Denied,
    Cancelled,
}

/// Reading the project folder: asked once per job.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grant {
    Unasked,
    Yes,
    No,
}

/// One job's side of the tool calls.
pub struct JobCtx {
    /// Shown on the cards, e.g. "ທີມທົດສອບ".
    pub who: String,
    /// The tools this agent may call.
    pub tools: Vec<&'static str>,
    pub cancel: Arc<AtomicBool>,
    /// Optional project folder (canonical) for project_* / run_check tools.
    pub project: Option<PathBuf>,
    grant: Mutex<Grant>,
}

impl JobCtx {
    pub fn new(who: impl Into<String>, tools: Vec<&'static str>, cancel: Arc<AtomicBool>, project: Option<PathBuf>) -> Self {
        Self { who: who.into(), tools, cancel, project, grant: Mutex::new(Grant::Unasked) }
    }
}

impl ToolState {
    /// Specs of `names` the user hasn't switched off (team-only tools included).
    pub fn offered_for(&self, names: &[&str]) -> Vec<crate::brain::ToolSpec> {
        let s = self.settings.lock().unwrap();
        catalog::TOOLS.iter().filter(|t| names.contains(&t.name) && s.mode(t) != Mode::Off).map(catalog::Tool::spec).collect()
    }
}

/// Run one of the job's tools.
pub async fn run(app: &AppHandle, job: &JobCtx, call: &ToolCall) -> ToolResult {
    let t = app.state::<ToolState>();
    let who = job.who.as_str();
    let fail = |text: String| ToolResult { call_id: call.id.clone(), text, image: None, is_error: true };
    if !job.tools.contains(&call.name.as_str()) {
        return fail(format!("{} is not one of your tools. You can use: {}.", call.name, job.tools.join(", ")));
    }
    let Some(tool) = catalog::find(&call.name) else { return fail(format!("There is no tool called {}.", call.name)) };
    let input = match &call.input {
        Ok(v) => v.clone(),
        Err(raw) => return fail(format!("The arguments were not valid JSON: {}.", exec::truncate(raw, 200))),
    };
    if let Err(e) = catalog::validate(&(tool.schema)(), &input) {
        return fail(format!("Invalid arguments: {e}."));
    }
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if tool.name == "write_file" && super::self_adapt::is_immutable_core(std::path::Path::new(&s("path"))) {
        return fail("Refusing to modify Black Cat's Immutable Core safety file: only the human developer may edit core guardrails.".into());
    }
    let reading = matches!(tool.name, "project_files" | "project_read");
    let needs_project = reading || tool.name == "run_check";
    let root = match (&job.project, needs_project) {
        (None, true) => return fail("No project folder was given for this job, so its files can't be read or tested.".into()),
        (Some(r), _) => Some(r.clone()),
        (None, false) => None,
    };
    let folder = root.as_deref().map(project::display).unwrap_or_default();

    let permitted = if reading {
        read_grant(app, job, tool, &folder).await
    } else {
        let summary = match tool.name {
            "run_check" => format!("`{}` · {folder}", s("command")),
            _ => card_summary(tool.name, &input),
        };
        let warning = (tool.name == "run_check").then(|| "ຄຳສັ່ງນີ້ແລ່ນ script ຂອງໂປຣເຈັກ: ອະນຸຍາດສະເພາະໂປຣເຈັກທີ່ເຈົ້າໄວ້ໃຈ.".to_string());
        permit(app, who, tool, &input, summary, warning, &job.cancel).await
    };
    let decision = match permitted {
        Ok(d) => d,
        Err(r) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": format!("{r:?}").to_lowercase() }));
            return fail(match r {
                Refusal::Off => "The user has turned this tool off.".into(),
                Refusal::Denied if reading => "The user said no to reading this project. Don't ask again; report what you could do without it.".into(),
                Refusal::Denied => "The user said no to this. Carry on without it.".into(),
                Refusal::Cancelled => "Stopped by the user.".into(),
            });
        }
    };

    let outcome: Result<String, String> = match tool.name {
        "run_check" => run_check::run(root.as_deref().unwrap_or(std::path::Path::new(".")), &s("command"), &job.cancel).await,
        _ => {
            let (app2, name, input2, root2) = (app.clone(), tool.name, input.clone(), root.clone());
            tauri::async_runtime::spawn_blocking(move || {
                let s = |k: &str| input2.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                match (name, root2) {
                    ("project_files", Some(r)) => project::list(&r, &s("path")),
                    ("project_read", Some(r)) => {
                        project::read(&r, &s("path"), input2.get("start_line").and_then(Value::as_u64).unwrap_or(1) as usize)
                    }
                    ("probe_url", _) => web::probe(&s("url"), &s("method")),
                    _ => {
                        let t = app2.state::<ToolState>();
                        let ctx = exec::Ctx { app: &app2, local_time: "", last_shot: &t.last_shot };
                        exec::run(name, &input2, &ctx).map(|o| o.text)
                    }
                }
            })
            .await
            .unwrap_or_else(|e| Err(format!("tool crashed: {e}")))
        }
    };
    match outcome {
        Ok(text) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": decision, "ok": true, "result": exec::truncate(&text, 300) }));
            ToolResult { call_id: call.id.clone(), text, image: None, is_error: false }
        }
        Err(e) => {
            t.log(json!({ "time": now(), "by": who, "tool": tool.name, "args": input, "decision": decision, "ok": false, "error": e }));
            fail(e)
        }
    }
}

/// The project folder may be read after one "yes" per job (a "no" sticks).
async fn read_grant(app: &AppHandle, job: &JobCtx, tool: &catalog::Tool, folder: &str) -> Result<&'static str, Refusal> {
    let state = *job.grant.lock().unwrap();
    match state {
        Grant::Yes => return Ok("project grant"),
        Grant::No => return Err(Refusal::Denied),
        Grant::Unasked => {}
    }
    let summary = format!("ຂໍອ່ານໄຟລ໌ໃນ {folder} ຈົນວຽກນີ້ຈົບ (ອ່ານຢ່າງດຽວ; ໄຟລ໌ລັບເຊັ່ນ .env ແລະ key ຍັງຖືກປະຕິເສດ)");
    let r = permit(app, &job.who, tool, &json!({ "path": folder }), summary, None, &job.cancel).await;
    match &r {
        Ok(_) => *job.grant.lock().unwrap() = Grant::Yes,
        Err(Refusal::Denied | Refusal::Off) => *job.grant.lock().unwrap() = Grant::No,
        Err(Refusal::Cancelled) => {}
    }
    r.map(|_| "allowed")
}


/// Why a finished job wasn't saved.
#[derive(Debug, PartialEq)]
pub enum SaveError {
    Denied,
    Cancelled,
    Failed(String),
}

/// Save a finished job as a note, after asking (save_note's own mode). A
/// whole web page in it (`page`) is also saved as its own .html file in the
/// documents folder, under the same card. Returns the file to show first.
pub async fn save(
    app: &AppHandle,
    who: &str,
    section: &str,
    title: &str,
    content: &str,
    page: Option<&str>,
    cancel: &AtomicBool,
) -> Result<PathBuf, SaveError> {
    let t = app.state::<ToolState>();
    let tool = catalog::find("save_note").ok_or_else(|| SaveError::Failed("save_note is missing".into()))?;
    let page_name = page.map(|_| format!("{}.html", notes::safe_name(title)));
    let input = json!({ "section": section, "title": title, "content": content, "page_file": page_name });
    let decision = match permit(app, who, tool, &input, card_summary("save_note", &input), None, cancel).await {
        Ok(d) => d,
        Err(Refusal::Cancelled) => return Err(SaveError::Cancelled),
        Err(r) => {
            t.log(json!({ "time": now(), "by": who, "tool": "save_note", "args": { "section": section, "title": title }, "decision": format!("{r:?}").to_lowercase() }));
            return Err(if r == Refusal::Off { SaveError::Failed("ການບັນທຶກໂນດຖືກປິດໄວ້ໃນ ສິດ".into()) } else { SaveError::Denied });
        }
    };
    let root = notes::root(app).map_err(SaveError::Failed)?;
    let local_time = chrono_free_local_time();
    let path = notes::save(&root, section, title, content, &local_time).map_err(SaveError::Failed)?;
    t.log(json!({ "time": now(), "by": who, "tool": "save_note", "args": { "section": section, "title": title }, "decision": decision, "ok": true, "result": path.display().to_string() }));
    crate::docs::wrote_by_team(app, &path);
    let (Some(page), Some(name)) = (page, page_name) else { return Ok(path) };
    let app_data = app.path().app_data_dir().map_err(|e| SaveError::Failed(e.to_string()))?;
    let file = free_name(&root.join(notes::DOCS_FOLDER), &name);
    match super::files::write_file(&file, page, false, &app_data) {
        Ok(_) => {
            t.log(json!({ "time": now(), "by": who, "tool": "write_file", "args": { "path": file.display().to_string() }, "decision": decision, "ok": true }));
            crate::docs::wrote_by_team(app, &file);
            Ok(file)
        }
        // The note holds the page too: report it, keep the note.
        Err(e) => {
            t.log(json!({ "time": now(), "by": who, "tool": "write_file", "args": { "path": file.display().to_string() }, "decision": decision, "ok": false, "error": e }));
            Ok(path)
        }
    }
}

/// `name` in `dir`, or "name (2).ext", "name (3).ext"… if taken (never overwrites).
pub fn free_name(dir: &std::path::Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = name.rsplit_once('.').map_or((name, ""), |(s, e)| (s, e));
    (2..1000)
        .map(|n| dir.join(if ext.is_empty() { format!("{stem} ({n})") } else { format!("{stem} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// The user's setting for this tool, and a card when it says "ask".
async fn permit(app: &AppHandle, who: &str, tool: &catalog::Tool, input: &Value, summary: String, warning: Option<String>, cancel: &AtomicBool) -> Result<&'static str, Refusal> {
    let mode = app.state::<ToolState>().settings.lock().unwrap().mode(tool);
    if cancel.load(Ordering::SeqCst) {
        return Err(Refusal::Cancelled);
    }
    match mode {
        Mode::Off => Err(Refusal::Off),
        Mode::Auto => Ok("auto"),
        Mode::Ask => match ask(app, who, tool, input, summary, warning, cancel).await {
            Answer::Deny if cancel.load(Ordering::SeqCst) => Err(Refusal::Cancelled),
            Answer::Deny => Err(Refusal::Denied),
            _ => Ok("allowed"),
        },
    }
}

/// The Allow / Deny card, labelled with who asks. Deny on timeout, stop or cancel.
async fn ask(app: &AppHandle, who: &str, tool: &catalog::Tool, input: &Value, summary: String, warning: Option<String>, cancel: &AtomicBool) -> Answer {
    let t = app.state::<ToolState>();
    let id = t.next_id.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    t.pending.lock().unwrap().insert(id, tx);
    t.job_asks.lock().unwrap().insert(id);
    let _ = app.emit(
        "tool-ask",
        AskDto {
            id,
            tool: tool.name.into(),
            label: format!("{who} · {}", tool.label),
            level: tool.level,
            summary,
            args: input.clone(),
            session_ok: false,
            steps: Vec::new(),
            warning,
        },
    );
    let watch = async {
        while !cancel.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    };
    let answer = tokio::select! {
        r = tokio::time::timeout(JOB_ASK_TIMEOUT, rx) => match r { Ok(Ok(a)) => a, _ => Answer::Deny },
        _ = watch => Answer::Deny,
    };
    t.pending.lock().unwrap().remove(&id);
    t.job_asks.lock().unwrap().remove(&id);
    let _ = app.emit("tool-ask-done", id);
    answer
}

/// The card's line: for a save, where it goes and how it starts.
fn card_summary(tool: &str, input: &Value) -> String {
    if tool != "save_note" {
        return describe(tool, input);
    }
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    let folder = notes::SECTIONS.iter().find(|(k, _)| *k == s("section")).map_or(s("section"), |(_, f)| *f);
    let start: String = s("content").lines().filter(|l| !l.trim().is_empty()).take(3).collect::<Vec<_>>().join(" · ");
    let page = match s("page_file") {
        "" => String::new(),
        name => format!(" + {name} → Documents\\Black Cat\\{}", notes::DOCS_FOLDER),
    };
    format!("“{}” → Documents\\Black Cat\\{folder}{page} · {}", s("title"), exec::truncate(&start, 140))
}

impl ToolState {
    /// A message ended: deny its open questions, not the team's.
    pub(super) fn deny_turn_pending(&self) {
        let jobs = self.job_asks.lock().unwrap().clone();
        let mut pending = self.pending.lock().unwrap();
        let ids: Vec<u64> = pending.keys().filter(|id| !jobs.contains(id)).copied().collect();
        for id in ids {
            if let Some(tx) = pending.remove(&id) {
                let _ = tx.send(Answer::Deny);
            }
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Notes put the save time in their header; the UI's local time isn't at
/// hand in a background job, so this is the UTC time, marked as such.
fn chrono_free_local_time() -> String {
    let secs = now() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

/// Days since 1970-01-01 to (year, month, day) (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_412), (2025, 11, 20));
        assert_eq!(civil(19_782), (2024, 2, 29));
    }

    #[test]
    fn the_save_card_says_where_and_how_it_starts() {
        let s = card_summary("save_note", &json!({ "section": "creative", "title": "ລົດຄັນສຸດທ້າຍ", "content": "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ..." }));
        assert!(s.contains("ລົດຄັນສຸດທ້າຍ") && s.contains("ງານສ້າງສັນ") && s.contains("Logline"), "{s}");
        assert!(card_summary("fetch_url", &json!({ "url": "https://example.com" })).contains("https://example.com"));
        let with_page = card_summary("save_note", &json!({ "section": "documents", "title": "ແຜນ", "content": "x", "page_file": "ແຜນ.html" }));
        assert!(with_page.contains("+ ແຜນ.html") && with_page.contains("ເອກະສານ"), "{with_page}");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let d = super::project::tempdir::Dir::new("names");
        assert_eq!(free_name(d.path(), "ແຜນ.html"), d.path().join("ແຜນ.html"));
        std::fs::write(d.path().join("ແຜນ.html"), "a").unwrap();
        assert_eq!(free_name(d.path(), "ແຜນ.html"), d.path().join("ແຜນ (2).html"));
        std::fs::write(d.path().join("ແຜນ (2).html"), "b").unwrap();
        assert_eq!(free_name(d.path(), "ແຜນ.html"), d.path().join("ແຜນ (3).html"));
    }
}
