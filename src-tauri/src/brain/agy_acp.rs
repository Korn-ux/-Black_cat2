//! Antigravity through its Agent Client Protocol server (`agy acp`), used
//! only for messages with pictures: its print mode takes text alone, while
//! ACP prompts can carry images (checked with agy 1.5.12).
//!
//! JSON-RPC 2.0, one message per line over stdin/stdout: initialize ->
//! session/new -> (session/set_model) -> session/prompt, then text arrives
//! as session/update notifications until the prompt's reply. The same rule
//! as print mode holds: any tool call, permission request or file/terminal
//! request from the agent ends the process at once (see agent_cli.rs).

use super::agent_cli::{self, Kind};
use super::errors::BrainError;
use super::usage::Usage;
use super::{ChatReply, ImageData};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Fixed flags only; the prompt goes through stdin.
pub const ARGS: &[&str] = &["acp", "--sandbox", "--disable-telemetry"];

/// The requests, in order. Ids are fixed so replies can be matched.
pub const ID_INIT: u64 = 1;
pub const ID_NEW: u64 = 2;
pub const ID_MODEL: u64 = 3;
pub const ID_PROMPT: u64 = 4;

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string() + "\n"
}

pub fn init_msg() -> String {
    // No file or terminal access offered: the agent has to ask us, and asking ends it.
    request(ID_INIT, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false } }))
}

pub fn new_msg(cwd: &str) -> String {
    request(ID_NEW, "session/new", json!({ "cwd": cwd, "mcpServers": [] }))
}

pub fn model_msg(session: &str, model: &str) -> String {
    request(ID_MODEL, "session/set_model", json!({ "sessionId": session, "modelId": model }))
}

pub fn prompt_msg(session: &str, text: &str, images: &[&ImageData]) -> String {
    let mut prompt = vec![json!({ "type": "text", "text": text })];
    prompt.extend(images.iter().map(|i| json!({ "type": "image", "mimeType": i.media_type, "data": i.base64 })));
    request(ID_PROMPT, "session/prompt", json!({ "sessionId": session, "prompt": prompt }))
}

#[derive(Debug, PartialEq)]
pub enum Acp {
    /// A reply to one of our requests.
    Reply { id: u64, result: Value },
    Failed { id: u64, message: String },
    Text(String),
    /// The agent tried to act (tool call, permission, files, terminal): stop it.
    Tool(String),
    /// Some other request from the agent we must answer (with "not supported").
    Ask(Value),
    Ignore,
}

/// One line from the server.
pub fn parse(line: &str) -> Acp {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Acp::Ignore };
    let method = v.get("method").and_then(Value::as_str);
    match (method, v.get("id")) {
        (None, Some(id)) => {
            let id = id.as_u64().unwrap_or(0);
            match v.get("error") {
                Some(e) => {
                    let msg = e.get("message").and_then(Value::as_str).unwrap_or_default();
                    let data = e.get("data").map(|d| d.to_string()).unwrap_or_default();
                    Acp::Failed { id, message: format!("{msg} {data}").trim().to_string() }
                }
                None => Acp::Reply { id, result: v.get("result").cloned().unwrap_or(Value::Null) },
            }
        }
        (Some(m), Some(id)) => {
            if m == "session/request_permission" || m.starts_with("fs/") || m.starts_with("terminal/") {
                Acp::Tool(m.to_string())
            } else {
                Acp::Ask(id.clone())
            }
        }
        (Some("session/update"), None) => {
            let u = v.pointer("/params/update").cloned().unwrap_or(Value::Null);
            match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or_default() {
                "agent_message_chunk" => match u.pointer("/content/text").and_then(Value::as_str) {
                    Some(t) if u.pointer("/content/type").and_then(Value::as_str) == Some("text") => Acp::Text(t.to_string()),
                    _ => Acp::Ignore,
                },
                "tool_call" | "tool_call_update" => {
                    let what = ["/title", "/kind", "/toolCallId"].iter().find_map(|p| u.pointer(p).and_then(Value::as_str)).unwrap_or("tool_call");
                    Acp::Tool(what.to_string())
                }
                _ => Acp::Ignore,
            }
        }
        _ => Acp::Ignore,
    }
}

/// Token counts from the prompt's reply.
pub fn usage(result: &Value) -> Usage {
    let n = |k: &str| result.pointer(&format!("/usage/{k}")).and_then(Value::as_u64).unwrap_or(0);
    let cached = n("cachedReadTokens");
    Usage { input: n("inputTokens").saturating_sub(cached), output: n("outputTokens"), cache_read: cached, cache_write: 0 }
}

pub struct AcpRun {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
    /// Model id for session/set_model, if not the account's default.
    pub model: Option<String>,
    pub text: String,
    pub images: Vec<ImageData>,
    pub quiet: Duration,
}

pub async fn run(run: &AcpRun, on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
    let cli = Kind::Antigravity;
    let mut cmd = tokio::process::Command::new(&run.program);
    cmd.args(&run.args)
        .current_dir(&run.dir)
        .envs(run.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let started = std::time::Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BrainError::AgentCli(agent_cli::error_detail("missing", cli, "")).into())
        }
        Err(e) => return Err(e.into()),
    };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_task = tokio::spawn(async move {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf).await;
        buf
    });
    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    // Write errors are ignored: a server that died shows up as the end of its output.
    let _ = stdin.write_all(init_msg().as_bytes()).await;

    let images: Vec<&ImageData> = run.images.iter().collect();
    let mut session = String::new();
    let mut reply = ChatReply::default();
    let mut done = false;
    let mut failure = None;
    loop {
        let line = match tokio::time::timeout(run.quiet, lines.next_line()).await {
            Err(_) => {
                let _ = child.kill().await;
                return Err(BrainError::Timeout(run.quiet.as_secs()).into());
            }
            Ok(Ok(Some(l))) => l,
            Ok(_) => break,
        };
        let next = match parse(&line) {
            Acp::Reply { id: ID_INIT, .. } => Some(new_msg(&run.dir.to_string_lossy())),
            Acp::Reply { id: ID_NEW, result } => {
                reply.startup_ms.get_or_insert(started.elapsed().as_millis() as u64);
                session = result.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_string();
                Some(match &run.model {
                    Some(m) => model_msg(&session, m),
                    None => prompt_msg(&session, &run.text, &images),
                })
            }
            Acp::Reply { id: ID_MODEL, .. } => Some(prompt_msg(&session, &run.text, &images)),
            Acp::Reply { id: ID_PROMPT, result } => {
                reply.usage.add(&usage(&result));
                done = true;
                None
            }
            Acp::Reply { .. } => None,
            Acp::Failed { message, .. } => {
                failure = Some(message);
                break;
            }
            Acp::Text(t) => {
                reply.text.push_str(&t);
                on_chunk(t);
                None
            }
            Acp::Tool(what) => {
                let _ = child.kill().await;
                eprintln!("Antigravity (ACP) tried to use a tool ({what}); stopped");
                return Err(BrainError::AgentCli(agent_cli::error_detail("tool", cli, &what)).into());
            }
            Acp::Ask(id) => Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "not supported" } }).to_string() + "\n"),
            Acp::Ignore => None,
        };
        if let Some(msg) = next {
            let _ = stdin.write_all(msg.as_bytes()).await;
        }
        if done {
            break;
        }
    }
    // The server keeps running between prompts: end it.
    let _ = child.kill().await;
    let stderr = err_task.await.unwrap_or_default();
    if let Some(e) = failure {
        return Err(BrainError::AgentCli(agent_cli::classify(cli, &format!("{e} {stderr}"))).into());
    }
    if reply.text.trim().is_empty() {
        let said = if stderr.trim().is_empty() { "no answer".to_string() } else { stderr.lines().rev().take(4).collect::<Vec<_>>().join(" ") };
        eprintln!("Antigravity (ACP) gave no answer: {said}");
        return Err(BrainError::AgentCli(agent_cli::classify(cli, &said)).into());
    }
    reply.calls = agent_cli::extract_tool_calls(&reply.text);
    Ok(reply)
}

#[cfg(test)]
#[path = "agy_acp_tests.rs"]
mod tests;
