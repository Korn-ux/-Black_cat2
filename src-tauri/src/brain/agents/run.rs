//! The team's job queue: dispatch_agent starts a job in the background
//! (at most MAX_RUNNING at once), each change of stage goes to the UI as
//! "agent-jobs", the stop key cancels them all. Jobs live for the session.

use super::models::{self, BrainOverride, ToolsMode};
use super::pipeline::{self, JobError, JobIo};
use super::{note_content_named, Agent, JobView, Stage, MAX_RUNNING};
use crate::brain::commands::BrainState;
use crate::brain::usage::Usage;
use crate::brain::{make_team_provider, Settings, ToolCall, ToolResult};
use crate::tools::job_call::{self, JobCtx, SaveError};
use crate::tools::ToolState;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;

/// Unfinished jobs allowed at once (running + waiting).
const MAX_OPEN: usize = 6;

pub struct AgentState {
    jobs: Mutex<Vec<JobView>>,
    pub(super) cancels: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next: AtomicU64,
    pub(super) slots: Arc<Semaphore>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self { jobs: Mutex::new(Vec::new()), cancels: Mutex::new(HashMap::new()), next: AtomicU64::new(1), slots: Arc::new(Semaphore::new(MAX_RUNNING)) }
    }
}

impl AgentState {
    fn list(&self) -> Vec<JobView> {
        self.jobs.lock().map(|j| j.clone()).unwrap_or_default()
    }

    fn open_jobs(&self) -> usize {
        self.list().iter().filter(|j| !j.stage.finished()).count()
    }
}

/// Extra execution options for multi-model & workflow jobs.
#[derive(Clone)]
pub struct RunMeta {
    pub agent_id: String,
    pub agent_role: String,
    pub tools_mode: ToolsMode,
    pub reviewer: Settings,
    pub reviewer_key: Option<String>,
    pub workflow_id: Option<String>,
    pub step_info: Option<String>,
    pub save_output: bool,
}

impl RunMeta {
    pub fn for_single(
        app: &AppHandle,
        agent: Agent,
        agent_id: String,
        agent_role: String,
        tools_mode: ToolsMode,
    ) -> Self {
        let brain = app.state::<BrainState>();
        let mem = brain.mem();
        let (reviewer, reviewer_key) = models::resolve_reviewer_brain(app, &mem).unwrap_or_else(|_| {
            (
                Settings {
                    provider: String::new(),
                    base_url: String::new(),
                    model: String::new(),
                    share_apps: false,
                },
                None,
            )
        });
        Self {
            agent_id: if agent_id.is_empty() { agent.id().into() } else { agent_id },
            agent_role: if agent_role.is_empty() { agent.role().into() } else { agent_role },
            tools_mode,
            reviewer,
            reviewer_key,
            workflow_id: None,
            step_info: None,
            save_output: true,
        }
    }
}

pub(super) fn set_stage(app: &AppHandle, id: u64, stage: Stage) {
    let st = app.state::<AgentState>();
    if let Ok(mut jobs) = st.jobs.lock() {
        if let Some(j) = jobs.iter_mut().find(|j| j.id == id) {
            // A cancelled job stays cancelled.
            if j.stage == Stage::Cancelled {
                return;
            }
            j.stage = stage;
        }
    }
    let _ = app.emit("agent-jobs", st.list());
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Parse optional per-dispatch `{ provider, model }` override.
fn task_brain_override(app: &AppHandle, input: &Value, raw_agent: &str, custom_opt: Option<&super::custom::CustomAgent>) -> Option<BrainOverride> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let (p, m) = (s("provider"), s("model"));
    if p.is_empty() && m.is_empty() {
        return None;
    }
    if !p.is_empty() {
        return Some(BrainOverride { provider: p, base_url: s("base_url"), model: m });
    }
    // Only `model` passed: keep that agent's configured provider (or active brain's provider).
    let brain = app.state::<BrainState>();
    let mem = brain.mem();
    let (base, _) = models::resolve_worker_brain(app, &mem, raw_agent, custom_opt, None).ok()?;
    Some(BrainOverride { provider: base.provider, base_url: base.base_url, model: m })
}

/// The dispatch_agent tool. Blocking context (the tool thread): starts the job and returns.
pub fn dispatch(app: &AppHandle, input: &Value) -> Result<String, String> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let raw_agent = s("agent");
    let custom_opt = match Agent::from_id(&raw_agent) {
        Some(_) => None,
        None => Some(super::custom::find(app, &raw_agent).ok_or_else(|| {
            format!("unknown agent '{raw_agent}'; use dev, design, creative, research, test or a custom agent id")
        })?),
    };
    let (agent, agent_id, agent_role, custom_label, custom_prompt, custom_section) = match custom_opt {
        Some(ref c) => (
            Agent::Research,
            c.id.clone(),
            c.role.clone(),
            Some(c.label.clone()),
            Some(c.system_prompt()),
            Some(c.default_section.clone()),
        ),
        None => {
            let a = Agent::from_id(&raw_agent).unwrap();
            (a, a.id().to_string(), a.role().to_string(), None, None, None)
        }
    };
    let (title, brief, mut section) = (s("title"), s("brief"), s("section"));
    if section.is_empty() {
        if let Some(cs) = custom_section {
            section = cs;
        }
    }
    if title.is_empty() || brief.chars().count() < 10 {
        return Err("give the job a title and a brief with what to make".into());
    }
    let tools_mode = models::tools_mode_for(app, &agent_id, custom_opt.as_ref());
    let project = match (agent, tools_mode, s("project").as_str()) {
        (Agent::Test, _, "") => return Err("a test job needs the project's folder (project: full path); ask the user where it is".into()),
        (_, _, "") => None,
        (Agent::Test, _, raw) | (_, ToolsMode::Balanced, raw) => {
            let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default();
            Some(crate::tools::project::check_root(raw, &home)?)
        }
        _ => None,
    };
    if agent == Agent::Test {
        section = "documents".into();
    }
    let task_ov = task_brain_override(app, input, &agent_id, custom_opt.as_ref());
    let (settings, key, reviewer, reviewer_key) = {
        let brain = app.state::<BrainState>();
        let mem = brain.mem();
        let (settings, key) = models::resolve_worker_brain(app, &mem, &agent_id, custom_opt.as_ref(), task_ov)?;
        let (reviewer, reviewer_key) = models::resolve_reviewer_brain(app, &mem)
            .unwrap_or_else(|_| (settings.clone(), key.clone()));
        (settings, key, reviewer, reviewer_key)
    };
    let display_agent = custom_label.clone().unwrap_or_else(|| format!("agent-{}", agent.id()));
    let model_tag = format!("{}/{}", settings.provider, settings.model);
    let meta = RunMeta {
        agent_id,
        agent_role,
        tools_mode,
        reviewer,
        reviewer_key,
        workflow_id: None,
        step_info: None,
        save_output: true,
    };
    let id = start_with_meta(
        app,
        agent,
        Job {
            title: title.clone(),
            brief,
            section,
            project,
            start_round: 0,
            resume_feedback: None,
            custom_label,
            custom_prompt,
        },
        settings,
        key,
        meta,
    )?;
    let waiting = app.state::<AgentState>().open_jobs() > MAX_RUNNING;
    Ok(format!(
        "Job {id} started: {display_agent} ({model_tag}) is working on “{title}” in the background{}. agent-devil checks it, then the user is asked before it is saved. \
         Tell the user in one short sentence; you'll see progress with agent_jobs.",
        if waiting { " (it waits for a free place first)" } else { "" }
    ))
}

pub struct Job {
    pub title: String,
    pub brief: String,
    pub section: String,
    /// agent-test: the project folder.
    pub project: Option<std::path::PathBuf>,
    /// Resume point from a saved checkpoint (0 = fresh).
    pub start_round: usize,
    /// Prior draft & reviewer problems when resuming from a checkpoint.
    pub resume_feedback: Option<(String, Vec<String>)>,
    /// Custom specialist label & system prompt (None = built-in agent).
    pub custom_label: Option<String>,
    pub custom_prompt: Option<String>,
}

/// Queue a job on `settings`' brain and start it in the background; returns its id.
pub fn start(app: &AppHandle, agent: Agent, job: Job, settings: Settings, key: Option<String>) -> Result<u64, String> {
    let tools_mode = models::tools_mode_for(app, agent.id(), None);
    let mut meta = RunMeta::for_single(app, agent, agent.id().into(), agent.role().into(), tools_mode);
    if meta.reviewer.provider.is_empty() {
        meta.reviewer = settings.clone();
        meta.reviewer_key = key.clone();
    }
    start_with_meta(app, agent, job, settings, key, meta)
}

/// Queue a job with full multi-model & workflow metadata.
pub fn start_with_meta(
    app: &AppHandle,
    agent: Agent,
    job: Job,
    settings: Settings,
    key: Option<String>,
    meta: RunMeta,
) -> Result<u64, String> {
    let (id, cancel) = register_job_view(app, agent, &job, &settings, &meta)?;
    tauri::async_runtime::spawn(run_job(app.clone(), id, agent, job, settings, key, meta, cancel));
    Ok(id)
}

pub(super) fn register_job_view(
    app: &AppHandle,
    agent: Agent,
    job: &Job,
    settings: &Settings,
    meta: &RunMeta,
) -> Result<(u64, Arc<AtomicBool>), String> {
    let st = app.state::<AgentState>();
    if st.open_jobs() >= MAX_OPEN {
        return Err(format!("your team already has {MAX_OPEN} jobs open; wait for some to finish"));
    }
    let id = st.next.fetch_add(1, Ordering::SeqCst);
    let cancel = Arc::new(AtomicBool::new(false));
    st.cancels.lock().unwrap().insert(id, cancel.clone());
    let label_str = job.custom_label.clone().unwrap_or_else(|| agent.label().to_string());
    st.jobs.lock().unwrap().push(JobView {
        id,
        agent,
        agent_id: meta.agent_id.clone(),
        label: label_str,
        title: job.title.clone(),
        section: job.section.clone(),
        provider: settings.provider.clone(),
        model: settings.model.clone(),
        workflow_id: meta.workflow_id.clone(),
        step_info: meta.step_info.clone(),
        stage: Stage::Queued,
        started: unix_now(),
    });
    let _ = app.emit("agent-jobs", st.list());
    Ok((id, cancel))
}

/// Where job `id` is now.
pub fn stage_of(app: &AppHandle, id: u64) -> Option<Stage> {
    app.state::<AgentState>().list().into_iter().find(|j| j.id == id).map(|j| j.stage)
}

/// Cancel one job (the jobs bar's ✕, or the smoke test).
pub fn cancel_job(app: &AppHandle, id: u64) {
    cancel(app, &app.state::<AgentState>(), id);
}

async fn run_job(
    app: AppHandle,
    id: u64,
    agent: Agent,
    job: Job,
    settings: Settings,
    key: Option<String>,
    meta: RunMeta,
    cancel: Arc<AtomicBool>,
) {
    let st = app.state::<AgentState>();
    let watch = {
        let c = cancel.clone();
        async move {
            while !c.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    };
    let permit = tokio::select! {
        p = st.slots.clone().acquire_owned() => p.ok(),
        _ = watch => None,
    };
    let stage = match permit {
        None => Stage::Cancelled,
        Some(_permit) => execute_job(&app, id, agent, &job, &settings, key, &meta, &cancel).await.0,
    };
    set_stage(&app, id, stage);
    st.cancels.lock().unwrap().remove(&id);
}

/// Execute one job (either standalone or as a workflow step), returning `(Stage, Option<final_draft>)`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_job(
    app: &AppHandle,
    id: u64,
    agent: Agent,
    job: &Job,
    settings: &Settings,
    key: Option<String>,
    meta: &RunMeta,
    cancel: &Arc<AtomicBool>,
) -> (Stage, Option<String>) {
    let http = app.state::<BrainState>().http.clone();
    let worker = make_team_provider(http.clone(), settings, key);
    let reviewer = make_team_provider(http, &meta.reviewer, meta.reviewer_key.clone());
    let names = models::tools_for_agent(agent, meta.tools_mode, job.project.is_some());
    let tools = app.state::<ToolState>().offered_for(&names);
    let who = job.custom_label.clone().unwrap_or_else(|| agent.label().to_string());
    let ctx = JobCtx::new(who.clone(), names, cancel.clone(), job.project.clone());
    let io = AppIo {
        app: app.clone(),
        id,
        meta: meta.clone(),
        job_title: job.title.clone(),
        job_brief: job.brief.clone(),
        job_section: job.section.clone(),
        job_project: job.project.as_ref().map(|p| p.to_string_lossy().into_owned()),
        custom_label: job.custom_label.clone(),
        custom_prompt: job.custom_prompt.clone(),
        ctx,
        settings: settings.clone(),
    };
    let cp_id = crate::brain::checkpoint::job_checkpoint_id(id);
    io.checkpoint(job.start_round, job.resume_feedback.as_ref().map(|(d, _)| d.as_str()), job.resume_feedback.as_ref().map(|(_, p)| p.as_slice()).unwrap_or(&[]));
    let mut brief = match &job.project {
        Some(p) => format!("{}\n\nProject folder: {}", job.brief, crate::tools::project::display(p)),
        None => job.brief.clone(),
    };
    // Inject relevant distilled Playbooks from past Reflexion runs (SQLite FTS5).
    {
        let brain = app.state::<BrainState>();
        let mem = brain.mem();
        let query = format!("{} {}", job.title, job.brief);
        if let Ok(pbs) = mem.relevant_playbooks(&meta.agent_id, &query, 5) {
            brief.push_str(&crate::brain::evolution::format_playbooks(&pbs));
        }
    }
    let tool_rounds = if agent == Agent::Test || meta.tools_mode == ToolsMode::Balanced {
        16
    } else {
        agent.tool_rounds()
    };
    let mut final_draft = None;
    let stage = match pipeline::produce_multi(
        &*worker,
        &*reviewer,
        agent,
        &meta.agent_id,
        &meta.agent_role,
        tool_rounds,
        &brief,
        &tools,
        &io,
        job.start_round,
        job.resume_feedback.clone(),
        job.custom_prompt.as_deref(),
    )
    .await
    {
        Err(JobError::Cancelled) => Stage::Cancelled,
        Err(JobError::Brain(e)) => {
            let brain = app.state::<BrainState>();
            let mem = brain.mem();
            let _ = mem.record_job_evolution(&meta.agent_id, &job.title, &job.brief, false, 0, &[], &[]);
            Stage::Failed { why: e.to_string(), error: Some(e) }
        }
        Ok(outcome) => {
            // Record eval telemetry & zero-waste Reflexion playbooks in memory.db.
            {
                let brain = app.state::<BrainState>();
                let mem = brain.mem();
                let _ = mem.record_job_evolution(
                    &meta.agent_id,
                    &job.title,
                    &job.brief,
                    outcome.problems_left.is_empty(),
                    outcome.fixes,
                    &outcome.problems_found,
                    &outcome.problems_left,
                );
            }
            final_draft = Some(outcome.draft.clone());
            if !meta.save_output {
                Stage::Done { path: String::new(), problems: outcome.problems_left.len() }
            } else {
                set_stage(app, id, Stage::Saving);
                let content = note_content_named(&meta.agent_id, &outcome);
                let page = matches!(agent, Agent::Dev | Agent::Design)
                    .then(|| super::web_page_in(&outcome.draft))
                    .flatten()
                    .or_else(|| super::web_page_in(&outcome.draft));
                match job_call::save(app, &who, &job.section, &job.title, &content, page.as_deref(), cancel).await {
                    Ok(path) => Stage::Done { path: path.to_string_lossy().into_owned(), problems: outcome.problems_left.len() },
                    Err(SaveError::Denied) => Stage::NotSaved,
                    Err(SaveError::Cancelled) => Stage::Cancelled,
                    Err(SaveError::Failed(why)) => Stage::Failed { error: None, why },
                }
            }
        }
    };
    let brain = app.state::<BrainState>();
    let mem = brain.mem();
    match &stage {
        Stage::Failed { why, .. } => {
            if let Ok(Some((_, json))) = mem.load_checkpoint(&cp_id) {
                let _ = mem.save_checkpoint(&cp_id, "job", &job.title, 0, &json, why);
            }
        }
        _ => {
            let _ = mem.delete_checkpoint(&cp_id);
        }
    }
    crate::brain::checkpoint::emit_checkpoints(app, &mem);
    (stage, final_draft)
}

struct AppIo {
    app: AppHandle,
    id: u64,
    meta: RunMeta,
    job_title: String,
    job_brief: String,
    job_section: String,
    job_project: Option<String>,
    custom_label: Option<String>,
    custom_prompt: Option<String>,
    ctx: JobCtx,
    settings: Settings,
}

#[async_trait::async_trait]
impl JobIo for AppIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        job_call::run(&self.app, &self.ctx, call).await
    }

    fn stage(&self, stage: Stage) {
        set_stage(&self.app, self.id, stage);
    }

    fn usage(&self, u: &Usage) {
        if !u.is_empty() {
            let _ = self.app.state::<BrainState>().mem().add_usage(&self.settings.provider, &self.settings.model, u);
        }
    }

    fn usage_for(&self, is_reviewer: bool, u: &Usage) {
        if !u.is_empty() {
            let s = if is_reviewer && !self.meta.reviewer.provider.is_empty() {
                &self.meta.reviewer
            } else {
                &self.settings
            };
            let _ = self.app.state::<BrainState>().mem().add_usage(&s.provider, &s.model, u);
        }
    }

    fn cancelled(&self) -> bool {
        self.ctx.cancel.load(Ordering::SeqCst)
    }

    fn checkpoint(&self, round: usize, draft: Option<&str>, problems: &[String]) {
        let cp = crate::brain::checkpoint::JobCheckpoint {
            agent: self.meta.agent_id.clone(),
            title: self.job_title.clone(),
            brief: self.job_brief.clone(),
            section: self.job_section.clone(),
            project: self.job_project.clone(),
            round,
            draft: draft.map(str::to_string),
            problems: problems.to_vec(),
            custom_label: self.custom_label.clone(),
            custom_prompt: self.custom_prompt.clone(),
            provider: Some(self.settings.provider.clone()),
            base_url: Some(self.settings.base_url.clone()),
            model: Some(self.settings.model.clone()),
            tools_mode: Some(self.meta.tools_mode.as_str().to_string()),
        };
        if let Ok(json) = serde_json::to_string(&cp) {
            let cp_id = crate::brain::checkpoint::job_checkpoint_id(self.id);
            let _ = self.app.state::<BrainState>().mem().save_checkpoint(&cp_id, "job", &self.job_title, 0, &json, "");
        }
    }
}

/// The stop key: cancel every job.
pub fn cancel_all(app: &AppHandle) {
    let Some(st) = app.try_state::<AgentState>() else { return };
    let ids: Vec<u64> = st.cancels.lock().map(|c| c.keys().copied().collect()).unwrap_or_default();
    for id in ids {
        cancel(app, &st, id);
    }
}

fn cancel(app: &AppHandle, st: &AgentState, id: u64) {
    if let Some(c) = st.cancels.lock().unwrap().get(&id) {
        c.store(true, Ordering::SeqCst);
    }
    let open = st.list().iter().any(|j| j.id == id && !j.stage.finished());
    if open {
        set_stage(app, id, Stage::Cancelled);
    }
}

/// The agent_jobs tool: this session's jobs, newest last.
pub fn jobs_text(app: &AppHandle) -> String {
    let jobs = app.state::<AgentState>().list();
    if jobs.is_empty() {
        return "Your team has no jobs this session.".into();
    }
    let lines: Vec<String> = jobs
        .iter()
        .map(|j| {
            let id_name = if j.agent_id.is_empty() { j.agent.id() } else { j.agent_id.as_str() };
            let m = if j.model.is_empty() {
                String::new()
            } else {
                format!(" [{}/{}]", j.provider, j.model)
            };
            let wf = j.step_info.as_deref().map(|s| format!(" ({s})")).unwrap_or_default();
            format!("- job {} · agent-{id_name}{m}{wf} · “{}”: {}", j.id, j.title, j.stage.describe())
        })
        .collect();
    format!("Your team's jobs this session:\n{}", lines.join("\n"))
}

#[tauri::command]
pub fn agent_jobs_list(state: State<'_, AgentState>) -> Vec<JobView> {
    state.list()
}

#[tauri::command]
pub fn agent_job_cancel(app: AppHandle, state: State<'_, AgentState>, id: u64) {
    cancel(&app, &state, id);
}

/// Resume a failed or interrupted team job (built-in or custom, multi-model preserved).
#[tauri::command]
pub fn agent_job_resume(app: AppHandle, id: String) -> Result<u64, String> {
    let brain = app.state::<BrainState>();
    let (cp, settings, key, reviewer, reviewer_key) = {
        let mem = brain.mem();
        let Some((kind, json)) = mem.load_checkpoint(&id).map_err(|e| e.to_string())? else {
            return Err("ບໍ່ພົບ checkpoint ຂອງວຽກນີ້".into());
        };
        if kind != "job" {
            return Err("checkpoint ນີ້ບໍ່ແມ່ນວຽກຂອງທີມ".into());
        }
        let cp: crate::brain::checkpoint::JobCheckpoint = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        let cp_ov = cp.provider.as_deref().filter(|p| !p.trim().is_empty()).map(|p| BrainOverride {
            provider: p.to_string(),
            base_url: cp.base_url.clone().unwrap_or_default(),
            model: cp.model.clone().unwrap_or_default(),
        });
        let custom_opt = super::custom::find(&app, &cp.agent);
        let (settings, key) = models::resolve_worker_brain(&app, &mem, &cp.agent, custom_opt.as_ref(), cp_ov)?;
        let (reviewer, reviewer_key) = models::resolve_reviewer_brain(&app, &mem)
            .unwrap_or_else(|_| (settings.clone(), key.clone()));
        let _ = mem.delete_checkpoint(&id);
        crate::brain::checkpoint::emit_checkpoints(&app, &mem);
        (cp, settings, key, reviewer, reviewer_key)
    };
    let custom_opt = super::custom::find(&app, &cp.agent);
    let (agent, agent_role, custom_label, custom_prompt) = match Agent::from_id(&cp.agent) {
        Some(a) => (a, a.role().to_string(), cp.custom_label, cp.custom_prompt),
        None => {
            let role = custom_opt.as_ref().map(|c| c.role.clone()).unwrap_or_else(|| "specialist".into());
            let label = cp.custom_label.or_else(|| custom_opt.as_ref().map(|c| c.label.clone()));
            let prompt = cp.custom_prompt.or_else(|| custom_opt.as_ref().map(|c| c.system_prompt()));
            (Agent::Research, role, label, prompt)
        }
    };
    let tools_mode = cp
        .tools_mode
        .as_deref()
        .map(ToolsMode::from_str_opt)
        .unwrap_or_else(|| models::tools_mode_for(&app, &cp.agent, custom_opt.as_ref()));
    let resume_feedback = cp.draft.map(|d| (d, cp.problems));
    let meta = RunMeta {
        agent_id: cp.agent,
        agent_role,
        tools_mode,
        reviewer,
        reviewer_key,
        workflow_id: None,
        step_info: None,
        save_output: true,
    };
    start_with_meta(
        &app,
        agent,
        Job {
            title: cp.title,
            brief: cp.brief,
            section: cp.section,
            project: cp.project.map(std::path::PathBuf::from),
            start_round: cp.round,
            resume_feedback,
            custom_label,
            custom_prompt,
        },
        settings,
        key,
        meta,
    )
}
