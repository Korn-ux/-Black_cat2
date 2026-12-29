//! Runs an agent CLI (see `agent_cli.rs`) as a `Provider`: one process per
//! request, its JSON events read line by line, the process killed at the
//! first sign of a tool call, when the user presses stop (the future is
//! dropped) or when it goes quiet for too long.

use super::agent_cli::{self, Event, Kind, RunFiles};
use super::errors::BrainError;
use super::{ChatReply, ChatRequest, Provider};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// No output for this long = give up (these CLIs think before they speak).
const QUIET_SECS: u64 = 240;

pub struct SubscriptionProvider {
    pub kind: Kind,
    pub model: String,
    /// No output for this long = give up.
    quiet: Duration,
}

/// Background team jobs write long pieces after reading a lot: they may think longer.
const TEAM_QUIET_SECS: u64 = 480;

impl SubscriptionProvider {
    pub fn new(kind: Kind, model: impl Into<String>) -> Self {
        Self { kind, model: model.into(), quiet: Duration::from_secs(QUIET_SECS) }
    }

    /// For the team (brain::agents): waits up to TEAM_QUIET_SECS for output.
    pub fn patient(mut self) -> Self {
        self.quiet = Duration::from_secs(TEAM_QUIET_SECS);
        self
    }
}

/// Collect every image in the request: both user-attached pictures and
/// screenshots returned by tool calls (`screenshot`).
fn collect_images(req: &ChatRequest) -> Vec<&super::ImageData> {
    req.messages
        .iter()
        .flat_map(|m| m.images.iter().chain(m.results.iter().filter_map(|r| r.image.as_ref())))
        .collect()
}

#[async_trait::async_trait]
impl Provider for SubscriptionProvider {
    async fn chat(&self, req: ChatRequest, on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
        // Tools in `req` are offered via the system prompt and parsed from `<tool_call>` tags.
        let images = collect_images(&req);
        let missing = || BrainError::AgentCli(agent_cli::error_detail("missing", self.kind, ""));
        let (program, mut args) = agent_cli::program(self.kind).ok_or_else(missing)?;
        let dir = RunDir::new()?;
        let files = RunFiles::in_dir(&dir.0);
        std::fs::write(&files.system, agent_cli::system_text(&req))?;
        if self.kind == Kind::GeminiCli {
            std::fs::write(&files.policy, agent_cli::GEMINI_DENY_ALL)?;
        }
        let has_tools = !req.tools.is_empty();
        // Antigravity: a clean home, so it doesn't start the user's MCP servers,
        // plugins and hooks on every message (see agy_home.rs).
        // Gemini CLI: GEMINI_SYSTEM_MD replaces its coding-agent system prompt.
        let env = match self.kind {
            Kind::Antigravity => super::agy_home::prepare().map(|h| super::agy_home::env(&h)).unwrap_or_default(),
            Kind::GeminiCli => agent_cli::env(self.kind, &files),
            _ => Vec::new(),
        };
        let mut stdin = agent_cli::stdin_text(self.kind, &req);
        let mut reply = if self.kind == Kind::Antigravity && !images.is_empty() {
            // Its print mode takes text only; ACP prompts can carry pictures.
            args.extend(super::agy_acp::ARGS.iter().map(|s| s.to_string()));
            let run = super::agy_acp::AcpRun {
                program,
                args,
                env,
                dir: dir.0.clone(),
                model: agent_cli::model_arg(&self.model),
                text: stdin,
                images: images.into_iter().cloned().collect(),
                quiet: self.quiet,
            };
            super::agy_acp::run(&run, on_chunk).await?
        } else {
            args.extend(agent_cli::args(self.kind, &self.model, &files));
            if !images.is_empty() {
                match self.kind {
                    Kind::ClaudeCli => {
                        super::cli_images::claude_args(&mut args);
                        stdin = super::cli_images::claude_stdin(&stdin, &images);
                    }
                    Kind::CodexCli => super::cli_images::codex_args(&mut args, &dir.0, &images)?,
                    Kind::Antigravity | Kind::GeminiCli => {}
                }
            }
            let run = Run { kind: self.kind, program, args, env, dir: dir.0.clone(), stdin, quiet: self.quiet };
            run_cli(&run, on_chunk).await?
        };
        if !has_tools {
            reply.calls.clear();
        }
        Ok(reply)
    }
}

/// One process run (separate from the provider so tests can use any program).
pub struct Run {
    pub kind: Kind,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
    pub stdin: String,
    pub quiet: Duration,
}

pub async fn run_cli(run: &Run, on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
    let cli = run.kind;
    let mut cmd = tokio::process::Command::new(&run.program);
    cmd.args(&run.args)
        .current_dir(&run.dir)
        .envs(run.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
    let started = std::time::Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BrainError::AgentCli(agent_cli::error_detail("missing", cli, "")).into())
        }
        Err(e) => return Err(e.into()),
    };

    let mut stdin = child.stdin.take().expect("piped stdin");
    let text = run.stdin.clone();
    tokio::spawn(async move {
        let _ = stdin.write_all(text.as_bytes()).await;
        let _ = stdin.shutdown().await; // EOF: the prompt is complete
    });
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_task = tokio::spawn(async move {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf).await;
        buf
    });

    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let mut reply = ChatReply::default();
    let mut final_text = None;
    let mut error = None;
    loop {
        let line = match tokio::time::timeout(run.quiet, lines.next_line()).await {
            Err(_) => {
                let _ = child.kill().await;
                return Err(BrainError::Timeout(run.quiet.as_secs()).into());
            }
            Ok(Ok(Some(l))) => {
                reply.startup_ms.get_or_insert(started.elapsed().as_millis() as u64);
                l
            }
            Ok(_) => break, // end of output
        };
        match agent_cli::parse_line(cli, &line) {
            Event::Text(t) if !t.is_empty() => {
                // Codex sends whole messages: keep them apart.
                if cli == Kind::CodexCli && !reply.text.is_empty() {
                    reply.text.push('\n');
                    on_chunk("\n".into());
                }
                reply.text.push_str(&t);
                on_chunk(t);
            }
            Event::Final(t) => final_text = Some(t),
            Event::Usage(u) => reply.usage.add(&u),
            Event::Tool(what) => {
                // Stop it before it can go on: tools must go through the approval card.
                let _ = child.kill().await;
                eprintln!("{} tried to use a tool ({what}); stopped", cli.name());
                return Err(BrainError::AgentCli(agent_cli::error_detail("tool", cli, &what)).into());
            }
            Event::Error(e) => error = Some(e),
            _ => {}
        }
    }
    let status = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    let had_final = final_text.is_some();
    if reply.text.is_empty() {
        if let Some(t) = final_text.filter(|t| !t.trim().is_empty()) {
            on_chunk(t.clone());
            reply.text = t;
        }
    }
    if let Some(e) = error {
        if reply.text.trim().is_empty() {
            return Err(BrainError::AgentCli(agent_cli::classify(cli, &format!("{e} {stderr}"))).into());
        }
        // Stream cut off after partial text: mark truncated so half-written tool calls never run.
        reply.truncated = true;
    } else if !status.success() && !reply.text.trim().is_empty() && !had_final {
        reply.truncated = true;
    }
    if reply.text.trim().is_empty() {
        let said = if stderr.trim().is_empty() { format!("exit {status}") } else { last_lines(&stderr) };
        eprintln!("{} gave no answer: {said}", cli.name());
        return Err(BrainError::AgentCli(agent_cli::classify(cli, &said)).into());
    }
    reply.calls = agent_cli::extract_tool_calls(&reply.text);
    Ok(reply)
}

/// The end of stderr (where the reason usually is).
fn last_lines(s: &str) -> String {
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("at ")).collect();
    lines[lines.len().saturating_sub(4)..].join(" ")
}

/// An empty folder for one run, removed afterwards.
struct RunDir(PathBuf);

impl RunDir {
    fn new() -> std::io::Result<Self> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("black-cat-agent-{}-{nanos}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::errors::classify;
    use std::sync::Mutex;

    fn go(run: &Run, on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
        tauri::async_runtime::block_on(run_cli(run, on_chunk))
    }

    /// A fake CLI: `cmd /c type <file>` prints prepared JSON lines.
    fn fake(kind: Kind, lines: &str) -> (Run, RunDir) {
        let d = RunDir::new().unwrap();
        let out = d.0.join("out.jsonl");
        std::fs::write(&out, lines).unwrap();
        let run = Run {
            kind,
            program: "cmd".into(),
            args: vec!["/c".into(), "type".into(), out.to_string_lossy().into_owned()],
            env: Vec::new(),
            dir: d.0.clone(),
            stdin: "hello".into(),
            quiet: Duration::from_secs(20),
        };
        (run, d)
    }

    #[cfg(windows)]
    #[test]
    fn streams_text_and_usage_from_a_fake_codex() {
        let (run, _d) = fake(
            Kind::CodexCli,
            "{\"type\":\"thread.started\"}\n\
             {\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"ສະບາຍດີ\"}}\n\
             {\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":100,\"cached_input_tokens\":40,\"output_tokens\":7}}\n",
        );
        let seen = Mutex::new(String::new());
        let reply = go(&run, &|c| seen.lock().unwrap().push_str(&c)).unwrap();
        assert_eq!(reply.text, "ສະບາຍດີ");
        assert_eq!(*seen.lock().unwrap(), "ສະບາຍດີ");
        assert_eq!((reply.usage.input, reply.usage.cache_read, reply.usage.output), (60, 40, 7));
    }

    #[cfg(windows)]
    #[test]
    fn a_tool_call_stops_the_run_and_later_text_is_never_shown() {
        let (run, _d) = fake(
            Kind::CodexCli,
            "{\"type\":\"item.started\",\"item\":{\"type\":\"command_execution\",\"command\":\"type secrets.txt\"}}\n\
             {\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"the secret is 42\"}}\n",
        );
        let seen = Mutex::new(String::new());
        let e = classify(&go(&run, &|c| seen.lock().unwrap().push_str(&c)).unwrap_err());
        assert!(matches!(&e, BrainError::AgentCli(d) if d.starts_with("tool|Codex|command_execution")), "{e:?}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn an_error_event_without_text_is_explained() {
        let (run, _d) = fake(
            Kind::CodexCli,
            "{\"type\":\"thread.started\"}
{\"type\":\"turn.failed\",\"error\":{\"message\":\"Not logged in. Run codex login.\"}}
",
        );
        let e = classify(&go(&run, &|_| {}).unwrap_err());
        assert!(matches!(&e, BrainError::AgentCli(d) if d.starts_with("login|Codex|")), "{e:?}");
    }

    #[cfg(windows)]
    #[test]
    fn claude_final_result_is_used_when_no_deltas_came() {
        let (run, _d) = fake(Kind::ClaudeCli, "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ໂອເຄ\"}\n");
        assert_eq!(go(&run, &|_| {}).unwrap().text, "ໂອເຄ");
    }

    #[test]
    fn a_missing_program_says_install_it() {
        let run = Run {
            kind: Kind::ClaudeCli,
            program: "definitely-not-a-real-program-xyz".into(),
            args: Vec::new(),
            env: Vec::new(),
            dir: std::env::temp_dir(),
            stdin: String::new(),
            quiet: Duration::from_secs(5),
        };
        let e = classify(&go(&run, &|_| {}).unwrap_err());
        assert!(matches!(&e, BrainError::AgentCli(d) if d.starts_with("missing|Claude Code|")), "{e:?}");
    }

    #[test]
    fn collects_images_from_both_user_messages_and_tool_results() {
        use crate::brain::{ImageData, Msg, Role, ToolResult};
        let mut user = Msg::new(Role::User, "hi");
        user.images.push(ImageData { media_type: "image/png".into(), base64: "u1".into() });
        let mut tool_msg = Msg::new(Role::User, "");
        tool_msg.results.push(ToolResult {
            call_id: "c1".into(),
            text: "Screenshot".into(),
            image: Some(ImageData { media_type: "image/jpeg".into(), base64: "s1".into() }),
            is_error: false,
        });
        let req = ChatRequest {
            system_stable: String::new(),
            system_memory: String::new(),
            messages: vec![user, tool_msg],
            max_tokens: 100,
            tools: Vec::new(),
        };
        let imgs = collect_images(&req);
        assert_eq!(imgs.len(), 2);
        assert_eq!(imgs[0].base64, "u1");
        assert_eq!(imgs[1].base64, "s1");
    }

    #[test]
    fn run_dir_is_removed_after_use() {
        let path = {
            let d = RunDir::new().unwrap();
            assert!(d.0.is_dir());
            d.0.clone()
        };
        assert!(!path.exists());
    }

    /// Real Codex (logged in with ChatGPT; uses the plan's quota):
    /// cargo test --lib real_codex_cli -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_codex_cli() {
        use crate::brain::{Msg, Provider, Role};
        let p = SubscriptionProvider::new(Kind::CodexCli, "default");
        let req = ChatRequest {
            system_stable: "Reply in Lao, one short sentence.".into(),
            system_memory: String::new(),
            messages: vec![Msg::new(Role::User, "ສະບາຍດີ")],
            max_tokens: 200,
            tools: Vec::new(),
        };
        let reply = tauri::async_runtime::block_on(p.chat(req, &|c| print!("{c}"))).unwrap();
        println!("\n{:?}", reply.usage);
        assert!(!reply.text.trim().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn extracts_tool_calls_from_cli_reply() {
        let (run, _d) = fake(
            Kind::CodexCli,
            "{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"ດຽວເບິ່ງໂມງໃຫ້ <tool_call>{\\\"name\\\":\\\"get_time\\\",\\\"arguments\\\":{}}</tool_call>\"}}\n",
        );
        let reply = go(&run, &|_| {}).unwrap();
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].name, "get_time");
    }
}
