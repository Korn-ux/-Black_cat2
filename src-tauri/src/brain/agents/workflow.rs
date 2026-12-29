//! Multi-agent team workflows: run a sequential pipeline of specialists
//! (each potentially on a different provider/model) where every finished step
//! automatically hands off its output as context to the next step.

use super::models::{self, BrainOverride, ToolsMode};
use super::run::{execute_job, register_job_view, set_stage, Job, RunMeta};
use super::{custom, Agent, AgentState, Stage};
use crate::brain::commands::BrainState;
use crate::brain::Settings;
use serde::Deserialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};

const MAX_STEPS: usize = 5;
const HANDOFF_MAX_CHARS: usize = 12_000;

#[derive(Deserialize, Clone, Debug)]
pub struct WorkflowStepInput {
    pub agent: String,
    pub title: String,
    pub brief: String,
    #[serde(default)]
    pub section: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub save: Option<bool>,
}

struct PreparedStep {
    agent: Agent,
    job: Job,
    settings: Settings,
    key: Option<String>,
    meta: RunMeta,
}

pub fn build_handoff_brief(base_brief: &str, prev_agent: &str, prev_draft: &str) -> String {
    let trimmed = prev_draft.trim();
    if trimmed.is_empty() {
        return base_brief.to_string();
    }
    let snippet: String = trimmed.chars().take(HANDOFF_MAX_CHARS).collect();
    let suffix = if trimmed.chars().count() > HANDOFF_MAX_CHARS {
        "\n…(truncated for brevity)"
    } else {
        ""
    };
    format!(
        "{}\n\n<previous_team_output from=\"agent-{}\">\n{}{}\n</previous_team_output>",
        base_brief.trim(),
        prev_agent,
        snippet,
        suffix
    )
}

/// Start a multi-agent workflow from `run_team_workflow` tool arguments.
pub fn start_from_tool(app: &AppHandle, input: &Value) -> Result<String, String> {
    let wf_title = input
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Team Workflow")
        .to_string();
    let raw_steps = input
        .get("steps")
        .ok_or_else(|| "steps is required".to_string())?;
    let steps: Vec<WorkflowStepInput> =
        serde_json::from_value(raw_steps.clone()).map_err(|e| format!("invalid workflow steps: {e}"))?;
    if !(2..=MAX_STEPS).contains(&steps.len()) {
        return Err(format!("workflow needs 2 to {MAX_STEPS} steps"));
    }

    let wf_id = format!(
        "wf-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    );
    let total = steps.len();
    let mut prepared = Vec::with_capacity(total);

    for (idx, step) in steps.into_iter().enumerate() {
        let raw_agent = step.agent.trim().to_string();
        let custom_opt = match Agent::from_id(&raw_agent) {
            Some(_) => None,
            None => Some(custom::find(app, &raw_agent).ok_or_else(|| {
                format!("unknown agent '{raw_agent}' in step {}", idx + 1)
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
                (a, a.id().into(), a.role().into(), None, None, None)
            }
        };
        if step.title.trim().is_empty() || step.brief.trim().chars().count() < 10 {
            return Err(format!("step {} needs a title and clear brief", idx + 1));
        }
        let mut section = step.section.trim().to_string();
        if section.is_empty() {
            section = custom_section.unwrap_or_else(|| "documents".into());
        }
        let tools_mode = models::tools_mode_for(app, &agent_id, custom_opt.as_ref());
        let project = if step.project.trim().is_empty() {
            if agent == Agent::Test {
                return Err(format!("step {} (agent-test) needs a project folder", idx + 1));
            }
            None
        } else if agent == Agent::Test || tools_mode == ToolsMode::Balanced {
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
            Some(crate::tools::project::check_root(step.project.trim(), &home)?)
        } else {
            None
        };
        if agent == Agent::Test {
            section = "documents".into();
        }
        let task_ov = if !step.provider.trim().is_empty() {
            Some(BrainOverride {
                provider: step.provider.clone(),
                base_url: step.base_url.clone(),
                model: step.model.clone(),
            })
        } else if !step.model.trim().is_empty() {
            let brain = app.state::<BrainState>();
            let mem = brain.mem();
            let (base, _) = models::resolve_worker_brain(app, &mem, &agent_id, custom_opt.as_ref(), None)?;
            Some(BrainOverride {
                provider: base.provider,
                base_url: base.base_url,
                model: step.model.clone(),
            })
        } else {
            None
        };
        let (settings, key, reviewer, reviewer_key) = {
            let brain = app.state::<BrainState>();
            let mem = brain.mem();
            let (settings, key) = models::resolve_worker_brain(app, &mem, &agent_id, custom_opt.as_ref(), task_ov)?;
            let (reviewer, reviewer_key) = models::resolve_reviewer_brain(app, &mem)
                .unwrap_or_else(|_| (settings.clone(), key.clone()));
            (settings, key, reviewer, reviewer_key)
        };
        let is_last = idx + 1 == total;
        let save_output = step.save.unwrap_or(is_last);
        prepared.push(PreparedStep {
            agent,
            job: Job {
                title: step.title.trim().to_string(),
                brief: step.brief.trim().to_string(),
                section,
                project,
                start_round: 0,
                resume_feedback: None,
                custom_label,
                custom_prompt,
            },
            settings,
            key,
            meta: RunMeta {
                agent_id,
                agent_role,
                tools_mode,
                reviewer,
                reviewer_key,
                workflow_id: Some(wf_id.clone()),
                step_info: Some(format!("ຂັ້ນ {}/{}", idx + 1, total)),
                save_output,
            },
        });
    }

    // Register all queued jobs upfront so the user immediately sees the full multi-step team plan in JobsBar.
    let mut registered = Vec::with_capacity(total);
    for step in prepared {
        let (id, cancel) = register_job_view(app, step.agent, &step.job, &step.settings, &step.meta)?;
        registered.push((id, cancel, step));
    }

    let summary_steps: Vec<String> = registered
        .iter()
        .map(|(id, _, s)| format!("#{} {} ({}/{})", id, s.meta.agent_id, s.settings.provider, s.settings.model))
        .collect();
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        run_workflow_sequence(app_clone, registered).await;
    });

    Ok(format!(
        "Started team workflow “{wf_title}” with {} sequential steps: {}. Check progress anytime with agent_jobs.",
        total,
        summary_steps.join(" → ")
    ))
}

async fn run_workflow_sequence(app: AppHandle, steps: Vec<(u64, std::sync::Arc<std::sync::atomic::AtomicBool>, PreparedStep)>) {
    let st = app.state::<AgentState>();
    let mut prev: Option<(String, String)> = None;
    let mut aborted = false;

    for (id, cancel, mut step) in steps {
        if aborted || cancel.load(Ordering::SeqCst) {
            set_stage(&app, id, Stage::Cancelled);
            st.cancels.lock().unwrap().remove(&id);
            continue;
        }
        if let Some((ref prev_agent, ref prev_draft)) = prev {
            step.job.brief = build_handoff_brief(&step.job.brief, prev_agent, prev_draft);
        }
        let watch = {
            let c = cancel.clone();
            async move {
                while !c.load(Ordering::SeqCst) {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
            }
        };
        let permit = tokio::select! {
            p = st.slots.clone().acquire_owned() => p.ok(),
            _ = watch => None,
        };
        let (stage, draft_opt) = match permit {
            None => (Stage::Cancelled, None),
            Some(_permit) => execute_job(&app, id, step.agent, &step.job, &step.settings, step.key.clone(), &step.meta, &cancel).await,
        };
        let failed_or_stopped = matches!(stage, Stage::Failed { .. } | Stage::Cancelled);
        set_stage(&app, id, stage);
        st.cancels.lock().unwrap().remove(&id);
        if failed_or_stopped {
            aborted = true;
            prev = None;
        } else if let Some(draft) = draft_opt {
            prev = Some((step.meta.agent_id.clone(), draft));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_handoff_brief_with_bounded_context() {
        let out = build_handoff_brief("Implement backend routes", "cds-architect", "# Spec\n\nUse NestJS.");
        assert!(out.contains("Implement backend routes"));
        assert!(out.contains("<previous_team_output from=\"agent-cds-architect\">"));
        assert!(out.contains("# Spec"));
    }
}
