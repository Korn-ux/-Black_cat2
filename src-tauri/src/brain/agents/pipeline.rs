//! One job through the team: the specialist drafts (with read-only tools),
//! the verifier and agent-devil check it, the specialist fixes what they
//! found (at most MAX_FIXES times). Saving is the caller's part.

use super::{devil, verify, Agent, Stage};
use crate::brain::errors::{classify, BrainError};
use crate::brain::filter::ReplyFilter;
use crate::brain::usage::Usage;
use crate::brain::{ChatReply, ChatRequest, Msg, Provider, Role, ToolCall, ToolResult, ToolSpec};
use std::time::Duration;

/// Times a draft can go back to be fixed.
pub const MAX_FIXES: usize = 2;
/// Tool rounds per draft (reading news, pages, notes).
pub const TOOL_ROUNDS: usize = 6;
const DRAFT_TOKENS: u32 = 8_000;
const REVIEW_TOKENS: u32 = 1_500;

pub use crate::brain::compact::compact_old_results;
#[cfg(test)]
pub use crate::brain::compact::OLD_RESULT_CHARS;

/// What the pipeline needs from the app (faked in tests).
#[async_trait::async_trait]
pub trait JobIo: Send + Sync {
    /// Run one of the team's tools (asks the user when its level says so).
    async fn tool(&self, call: &ToolCall) -> ToolResult;
    fn stage(&self, stage: Stage);
    /// Tokens a request used (counted in the month's spending).
    fn usage(&self, u: &Usage);
    /// Tokens split by worker vs reviewer (`agent-devil`), defaulting to `usage`.
    fn usage_for(&self, _is_reviewer: bool, u: &Usage) {
        self.usage(u);
    }
    fn cancelled(&self) -> bool;
    /// Persist progress after a completed stage so the job can resume on failure.
    fn checkpoint(&self, _round: usize, _draft: Option<&str>, _problems: &[String]) {}
}

/// How a job can end before it is saved.
#[derive(Debug, Clone, PartialEq)]
pub enum JobError {
    Cancelled,
    Brain(BrainError),
}

/// The work after the last check.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub draft: String,
    /// What the checks still found after the last fix (empty = passed).
    pub problems_left: Vec<String>,
    /// All unique problems caught by verify/agent-devil across rounds (for Reflexion playbooks).
    pub problems_found: Vec<String>,
    /// How many times it went back to be fixed.
    pub fixes: usize,
}

pub async fn produce(provider: &dyn Provider, agent: Agent, brief: &str, tools: &[ToolSpec], io: &dyn JobIo) -> Result<Outcome, JobError> {
    produce_from(provider, agent, brief, tools, io, 0, None, None).await
}

/// Run the pipeline starting from a saved checkpoint (`start_round` and optional
/// prior `(draft, problems)`). If `problems` is empty and `draft` is present,
/// skips straight to reviewing that draft.
#[allow(clippy::too_many_arguments)]
pub async fn produce_from(
    provider: &dyn Provider,
    agent: Agent,
    brief: &str,
    tools: &[ToolSpec],
    io: &dyn JobIo,
    start_round: usize,
    initial_feedback: Option<(String, Vec<String>)>,
    custom_prompt: Option<&str>,
) -> Result<Outcome, JobError> {
    produce_multi(
        provider,
        provider,
        agent,
        agent.id(),
        agent.role(),
        agent.tool_rounds(),
        brief,
        tools,
        io,
        start_round,
        initial_feedback,
        custom_prompt,
    )
    .await
}

/// Multi-model pipeline: worker specialist and `agent-devil` critic can run on
/// separate providers/models, with configurable tool-round budget and custom identity.
#[allow(clippy::too_many_arguments)]
pub async fn produce_multi(
    worker: &dyn Provider,
    reviewer: &dyn Provider,
    agent: Agent,
    agent_id: &str,
    agent_role: &str,
    tool_rounds: usize,
    brief: &str,
    tools: &[ToolSpec],
    io: &dyn JobIo,
    start_round: usize,
    initial_feedback: Option<(String, Vec<String>)>,
    custom_prompt: Option<&str>,
) -> Result<Outcome, JobError> {
    let mut feedback = initial_feedback;
    let mut round = start_round.min(MAX_FIXES);
    let mut problems_found: Vec<String> = Vec::new();
    loop {
        let draft = match &feedback {
            Some((existing, probs)) if probs.is_empty() && !existing.is_empty() => existing.clone(),
            _ => {
                io.stage(Stage::Working { round });
                let d = draft(worker, agent, tool_rounds, brief, feedback.as_ref(), tools, io, custom_prompt).await?;
                io.checkpoint(round, Some(&d), &[]);
                d
            }
        };
        let mut problems = verify::check(&draft);
        io.stage(Stage::Reviewing { round });
        let verdict = review(reviewer, agent_id, agent_role, brief, &draft, io).await?;
        let pass = verdict.pass && problems.is_empty();
        problems.extend(verdict.problems);
        for p in &problems {
            if !problems_found.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                problems_found.push(p.clone());
            }
        }
        if pass || round == MAX_FIXES {
            return Ok(Outcome {
                draft,
                problems_left: if pass { Vec::new() } else { problems },
                problems_found,
                fixes: round,
            });
        }
        round += 1;
        io.checkpoint(round, Some(&draft), &problems);
        feedback = Some((draft, problems));
    }
}

/// The first message a specialist gets: the brief, and on a fix round the
/// last draft with what to change.
pub fn work_request(brief: &str, feedback: Option<&(String, Vec<String>)>) -> String {
    let mut s = format!("<brief>\n{}\n</brief>", brief.trim());
    if let Some((draft, problems)) = feedback {
        s.push_str(&format!(
            "\n\nYour last draft was sent back. Deliver the whole piece again with these fixed:\n{}\n\n<last_draft>\n{}\n</last_draft>",
            problems.iter().map(|p| format!("- {p}")).collect::<Vec<_>>().join("\n"),
            draft.trim()
        ));
    }
    s
}

#[allow(clippy::too_many_arguments)]
async fn draft(
    provider: &dyn Provider,
    agent: Agent,
    tool_rounds: usize,
    brief: &str,
    feedback: Option<&(String, Vec<String>)>,
    tools: &[ToolSpec],
    io: &dyn JobIo,
    custom_prompt: Option<&str>,
) -> Result<String, JobError> {
    let mut req = ChatRequest {
        system_stable: custom_prompt.map(str::to_string).unwrap_or_else(|| agent.system_prompt()),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, work_request(brief, feedback))],
        max_tokens: DRAFT_TOKENS,
        tools: tools.to_vec(),
    };
    let mut rounds = 0;
    loop {
        compact_old_results(&mut req.messages);
        let reply = ask(provider, &req, io, false).await?;
        if reply.calls.is_empty() || rounds >= tool_rounds {
            return Ok(ReplyFilter::clean(&reply.text).0);
        }
        rounds += 1;
        let mut asst = Msg::new(Role::Assistant, reply.text.clone());
        asst.calls = reply.calls.clone();
        asst.raw = reply.raw.clone();
        req.messages.push(asst);
        let mut results = Msg::new(Role::User, "");
        for call in &reply.calls {
            let r = if reply.truncated {
                ToolResult { call_id: call.id.clone(), text: "Your output was cut off, so this call was not run.".into(), image: None, is_error: true }
            } else {
                io.tool(call).await
            };
            results.results.push(r);
        }
        if io.cancelled() {
            return Err(JobError::Cancelled);
        }
        req.messages.push(results);
        if rounds == tool_rounds {
            // Last round: write the piece with what was found.
            req.tools.clear();
            req.messages.push(Msg::new(Role::User, "No more tools now: deliver the finished piece."));
        }
    }
}

async fn review(provider: &dyn Provider, agent_id: &str, agent_role: &str, brief: &str, draft: &str, io: &dyn JobIo) -> Result<devil::Verdict, JobError> {
    let req = ChatRequest {
        system_stable: devil::SYSTEM.to_string(),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, devil::request_for(agent_id, agent_role, brief, draft))],
        max_tokens: REVIEW_TOKENS,
        tools: Vec::new(),
    };
    let reply = ask(provider, &req, io, true).await?;
    Ok(devil::Verdict::parse(&reply.text))
}

/// One request with automatic retry on transient errors; gives up as soon as cancelled.
async fn ask(provider: &dyn Provider, req: &ChatRequest, io: &dyn JobIo, is_reviewer: bool) -> Result<ChatReply, JobError> {
    let mut tries = 0usize;
    loop {
        if io.cancelled() {
            return Err(JobError::Cancelled);
        }
        let watch = async {
            while !io.cancelled() {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        let reply = tokio::select! {
            r = provider.chat(req.clone(), &|_| {}) => r,
            _ = watch => return Err(JobError::Cancelled),
        };
        match reply {
            Ok(r) => {
                io.usage_for(is_reviewer, &r.usage);
                return Ok(r);
            }
            Err(e) => {
                let err = classify(&e);
                if let Some(pause) = crate::brain::wait::retry_pause_transient(&err, tries) {
                    eprintln!("team job transient error: {err:?}; retrying in {pause:?}");
                    tries += 1;
                    let cancel_wait = async {
                        while !io.cancelled() {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    };
                    tokio::select! {
                        _ = tokio::time::sleep(pause) => continue,
                        _ = cancel_wait => return Err(JobError::Cancelled),
                    }
                }
                return Err(JobError::Brain(err));
            }
        }
    }
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
