//! The team's pipeline with a scripted brain and app (no network, no UI).

use super::*;
use crate::brain::agents::Agent;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Answers requests in order and remembers what it was asked.
struct Scripted {
    replies: Mutex<Vec<anyhow::Result<ChatReply>>>,
    asked: Mutex<Vec<ChatRequest>>,
}

impl Scripted {
    fn new(replies: Vec<anyhow::Result<ChatReply>>) -> Self {
        Self { replies: Mutex::new(replies.into_iter().rev().collect()), asked: Mutex::new(Vec::new()) }
    }
    fn asked(&self) -> Vec<ChatRequest> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for Scripted {
    async fn chat(&self, req: ChatRequest, _on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
        self.asked.lock().unwrap().push(req);
        self.replies.lock().unwrap().pop().unwrap_or_else(|| Ok(text("(no more script)")))
    }
}

fn text(t: &str) -> ChatReply {
    ChatReply { text: t.into(), usage: Usage { input: 10, output: 5, ..Default::default() }, ..Default::default() }
}

fn tool(name: &str, input: serde_json::Value) -> ChatReply {
    ChatReply { calls: vec![ToolCall { id: "c1".into(), name: name.into(), input: Ok(input) }], ..Default::default() }
}

const DRAFT1: &str = "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ຊ່າງລົດໜຸ່ມຕ້ອງສ້ອມ Vios ຄັນເກົ່າຂອງພໍ່ກ່ອນງານແຕ່ງ.";
const DRAFT2: &str = "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ຊ່າງລົດໜຸ່ມຕ້ອງສ້ອມ Vios ຄັນເກົ່າຂອງພໍ່ກ່ອນງານແຕ່ງ. ຈຸດຈົບ: ລາວຂັບພາແມ່ໄປງານເອງ.";
const FAIL: &str = r#"{"pass": false, "problems": ["ຈຸດຈົບອ່ອນ"]}"#;
const PASS: &str = r#"{"pass": true, "problems": []}"#;

#[derive(Default)]
struct FakeIo {
    stages: Mutex<Vec<Stage>>,
    calls: Mutex<Vec<String>>,
    tokens: Mutex<u64>,
    cancel: AtomicBool,
    /// Cancel when this stage is reached.
    cancel_at: Option<Stage>,
}

#[async_trait::async_trait]
impl JobIo for FakeIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        self.calls.lock().unwrap().push(call.name.clone());
        ToolResult { call_id: call.id.clone(), text: "<web_page>Vios 2012: oil 0W-20</web_page>".into(), image: None, is_error: false }
    }
    fn stage(&self, stage: Stage) {
        if self.cancel_at.as_ref() == Some(&stage) {
            self.cancel.store(true, Ordering::SeqCst);
        }
        self.stages.lock().unwrap().push(stage);
    }
    fn usage(&self, u: &Usage) {
        *self.tokens.lock().unwrap() += u.input + u.output;
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

fn specs() -> Vec<ToolSpec> {
    vec![crate::tools::catalog::find("fetch_url").unwrap().spec()]
}

#[test]
fn a_draft_sent_back_once_is_fixed_and_passes() {
    tauri::async_runtime::block_on(a_draft_sent_back_once_is_fixed_and_passes_body());
}

async fn a_draft_sent_back_once_is_fixed_and_passes_body() {
    let brain = Scripted::new(vec![
        Ok(tool("fetch_url", json!({ "url": "https://example.com/vios" }))),
        Ok(text(DRAFT1)),
        Ok(text(FAIL)),
        Ok(text(DRAFT2)),
        Ok(text(PASS)),
    ]);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Creative, "ພล็อតໜັງສັ້ນເລື່ອງລົດ", &specs(), &io).await.unwrap();
    assert_eq!(out.draft, DRAFT2);
    assert!(out.problems_left.is_empty());
    assert_eq!(out.fixes, 1);
    assert!(!out.problems_found.is_empty(), "caught problems are recorded for Reflexion");
    assert_eq!(
        *io.stages.lock().unwrap(),
        [Stage::Working { round: 0 }, Stage::Reviewing { round: 0 }, Stage::Working { round: 1 }, Stage::Reviewing { round: 1 }]
    );
    assert_eq!(*io.calls.lock().unwrap(), ["fetch_url"]);
    assert_eq!(*io.tokens.lock().unwrap(), 4 * 15, "every answered request counts");

    let asked = brain.asked();
    assert_eq!(asked.len(), 5);
    // The specialist: its own prompt, the brief, the tools, never memories.
    assert!(asked[0].system_stable.contains("agent-creative") && asked[0].system_memory.is_empty());
    assert!(asked[0].messages[0].content.contains("ພล็อតໜັງສັ້ນ") && asked[0].tools.len() == 1);
    // The tool result went back before the draft.
    assert!(asked[1].messages.last().unwrap().results[0].text.contains("0W-20"));
    // The critic: no tools, sees brief and draft.
    assert!(asked[2].system_stable.contains("agent-devil") && asked[2].tools.is_empty());
    assert!(asked[2].messages[0].content.contains(DRAFT1));
    // The fix round: what to change and the last draft.
    let fix = &asked[3].messages[0].content;
    assert!(fix.contains("- ຈຸດຈົບອ່ອນ") && fix.contains("<last_draft>") && fix.contains("Vios ຄັນເກົ່າ"), "{fix}");
}

#[test]
fn it_stops_after_the_last_fix_with_the_open_problems() {
    tauri::async_runtime::block_on(it_stops_after_the_last_fix_with_the_open_problems_body());
}

async fn it_stops_after_the_last_fix_with_the_open_problems_body() {
    let mut script = Vec::new();
    for _ in 0..=MAX_FIXES {
        script.push(Ok(text(DRAFT1)));
        script.push(Ok(text(FAIL)));
    }
    let brain = Scripted::new(script);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Creative, "ພล็อតໜັງສັ້ນ", &[], &io).await.unwrap();
    assert_eq!(out.fixes, MAX_FIXES);
    assert_eq!(out.problems_left, ["ຈຸດຈົບອ່ອນ"]);
    assert_eq!(brain.asked().len(), 2 * (MAX_FIXES + 1));
}

#[test]
fn the_verifier_sends_back_what_the_critic_let_through() {
    tauri::async_runtime::block_on(the_verifier_sends_back_what_the_critic_let_through_body());
}

async fn the_verifier_sends_back_what_the_critic_let_through_body() {
    let broken = "# ໄອຄອນ\n\nໄອຄອນໃໝ່ສຳລັບໜ້າຕັ້ງຄ່າ:\n\n```svg\n<svg viewBox=\"0 0 4 4\"><g></svg>\n```";
    let fixed = "# ໄອຄອນ\n\nໄອຄອນໃໝ່ສຳລັບໜ້າຕັ້ງຄ່າ:\n\n```svg\n<svg viewBox=\"0 0 4 4\"><g/></svg>\n```";
    let brain = Scripted::new(vec![Ok(text(broken)), Ok(text(PASS)), Ok(text(fixed)), Ok(text(PASS))]);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Design, "ໄອຄອນ", &[], &io).await.unwrap();
    assert_eq!((out.draft.as_str(), out.fixes), (fixed, 1));
    assert!(brain.asked()[2].messages[0].content.contains("SVG drawing 1 is not valid"));
}

#[test]
fn tools_stop_after_the_round_limit() {
    tauri::async_runtime::block_on(tools_stop_after_the_round_limit_body());
}

async fn tools_stop_after_the_round_limit_body() {
    let mut script: Vec<_> = (0..TOOL_ROUNDS).map(|_| Ok(tool("fetch_url", json!({ "url": "https://example.com" })))).collect();
    script.push(Ok(text(DRAFT1)));
    script.push(Ok(text(PASS)));
    let brain = Scripted::new(script);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Research, "ຂ່າວລົດ", &specs(), &io).await.unwrap();
    assert_eq!(out.draft, DRAFT1);
    assert_eq!(io.calls.lock().unwrap().len(), TOOL_ROUNDS);
    let last_draft_req = &brain.asked()[TOOL_ROUNDS];
    assert!(last_draft_req.tools.is_empty(), "the last round has no tools");
}

#[test]
fn cancel_and_brain_errors_end_the_job() {
    tauri::async_runtime::block_on(cancel_and_brain_errors_end_the_job_body());
}

async fn cancel_and_brain_errors_end_the_job_body() {
    let brain = Scripted::new(vec![Ok(text(DRAFT1)), Ok(text(FAIL))]);
    let io = FakeIo { cancel_at: Some(Stage::Reviewing { round: 0 }), ..Default::default() };
    assert_eq!(produce(&brain, Agent::Dev, "ເວັບ", &[], &io).await, Err(JobError::Cancelled));
    assert_eq!(brain.asked().len(), 1, "nothing asked after the cancel");

    let brain = Scripted::new(vec![Err(anyhow::anyhow!("HTTP 401: invalid x-api-key"))]);
    let io = FakeIo::default();
    assert!(matches!(produce(&brain, Agent::Dev, "ເວັບ", &[], &io).await, Err(JobError::Brain(_))));
}

/// Tools for a real run: fetch_url reads the web for real, notes are empty.
struct RealIo {
    log: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl JobIo for RealIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        let input = call.input.clone().unwrap_or_default();
        self.log.lock().unwrap().push(format!("tool {} {}", call.name, input));
        let r = match call.name.as_str() {
            "fetch_url" => {
                let url = input.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string();
                tauri::async_runtime::spawn_blocking(move || crate::tools::web::fetch(&url)).await.unwrap()
            }
            _ => Ok("No notes found.".to_string()),
        };
        let (text, is_error) = match r {
            Ok(t) => (t, false),
            Err(e) => (e, true),
        };
        ToolResult { call_id: call.id.clone(), text, image: None, is_error }
    }
    fn stage(&self, stage: Stage) {
        println!("[stage] {stage:?}");
        self.log.lock().unwrap().push(format!("{stage:?}"));
    }
    fn usage(&self, _u: &Usage) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// A real research job through the whole pipeline on a plan CLI (uses its quota, reads the web):
/// $env:CLI="antigravity"; $env:MODEL="default"; cargo test --lib real_team_job -- --ignored --nocapture
#[test]
#[ignore]
fn real_team_job() {
    use crate::brain::agent_cli::Kind;
    let kind = Kind::from_id(&std::env::var("CLI").unwrap_or_else(|_| "antigravity".into())).expect("CLI id");
    let model = std::env::var("MODEL").unwrap_or_else(|_| "default".into());
    let brain = crate::brain::subscription::SubscriptionProvider::new(kind, model).patient();
    let tools: Vec<ToolSpec> = ["fetch_url", "search_notes"].iter().map(|n| crate::tools::catalog::find(n).unwrap().spec()).collect();
    let io = RealIo { log: Mutex::new(Vec::new()) };
    let brief = "Read https://www.rust-lang.org/ and write a short Lao note (5 bullet points) on what Rust is and why people use it, \
                 with the link as the source.";
    let started = std::time::Instant::now();
    let out = tauri::async_runtime::block_on(produce(&brain, Agent::Research, brief, &tools, &io));
    println!("\n=== {:?} s ===\n{:#?}", started.elapsed().as_secs(), out);
    println!("{:#?}", io.log.lock().unwrap());
    let out = out.expect("the job should finish");
    assert!(io.log.lock().unwrap().iter().any(|l| l.starts_with("tool fetch_url")), "research should read the page");
    assert!(out.draft.contains("rust-lang.org"), "the source link should be in the note");
    assert!(verify::check(&out.draft).is_empty(), "the final draft passes the verifier");
}

#[test]
fn the_tester_gets_more_tool_rounds() {
    tauri::async_runtime::block_on(async {
        let rounds = TOOL_ROUNDS + 4;
        let mut script: Vec<_> = (0..rounds).map(|_| Ok(tool("project_read", json!({ "path": "src/main.ts" })))).collect();
        script.push(Ok(text("# ລາຍງານ test\n\n| check | result |\n|---|---|\n| npm test | ✅ |\n\nບໍ່ພົບບັນຫາ.")));
        script.push(Ok(text(PASS)));
        let brain = Scripted::new(script);
        let io = FakeIo::default();
        let specs: Vec<ToolSpec> = Agent::Test.tools().iter().map(|n| crate::tools::catalog::find(n).unwrap().spec()).collect();
        let out = produce(&brain, Agent::Test, "ທົດສອບໂປຣເຈັກ", &specs, &io).await.unwrap();
        assert_eq!(io.calls.lock().unwrap().len(), rounds, "not cut at the research limit");
        assert!(out.draft.contains("ລາຍງານ test"));
        assert!(brain.asked()[0].system_stable.contains("evidence") && brain.asked()[0].tools.iter().any(|t| t.name == "run_check"));
    });
}

/// The tester's tools for a real run on this repository (no cards: the test runs them directly).
struct RealTesterIo {
    root: std::path::PathBuf,
    log: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl JobIo for RealTesterIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        let input = call.input.clone().unwrap_or_default();
        let s = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        println!("[tool] {} {}", call.name, input);
        self.log.lock().unwrap().push(format!("{} {}", call.name, input));
        let root = self.root.clone();
        let r = match call.name.as_str() {
            "project_files" => crate::tools::project::list(&root, &s("path")),
            "project_read" => crate::tools::project::read(&root, &s("path"), input.get("start_line").and_then(|v| v.as_u64()).unwrap_or(1) as usize),
            // Frontend only in this run: cargo would take minutes.
            "run_check" if s("command").starts_with("cargo") => Err("not allowed in this run (frontend only)".into()),
            "run_check" => crate::tools::run_check::run(&root, &s("command"), &AtomicBool::new(false)).await,
            "probe_url" => Err("could not connect: is the app running on that address and port?".into()),
            _ => Ok("Nothing found.".into()),
        };
        let (text, is_error) = match r {
            Ok(t) => (t, false),
            Err(e) => (e, true),
        };
        ToolResult { call_id: call.id.clone(), text, image: None, is_error }
    }
    fn stage(&self, stage: Stage) {
        println!("[stage] {stage:?}");
    }
    fn usage(&self, _u: &Usage) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// agent-test on this repository's frontend with a plan CLI (uses its quota, runs tsc and vitest):
/// $env:CLI="antigravity"; cargo test --lib real_tester_job -- --ignored --nocapture
#[test]
#[ignore]
fn real_tester_job() {
    use crate::brain::agent_cli::Kind;
    let kind = Kind::from_id(&std::env::var("CLI").unwrap_or_else(|_| "antigravity".into())).expect("CLI id");
    let model = std::env::var("MODEL").unwrap_or_else(|_| "default".into());
    let brain = crate::brain::subscription::SubscriptionProvider::new(kind, model).patient();
    let home = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_string_lossy().into_owned();
    let root = crate::tools::project::check_root(&repo, &home).unwrap();
    let tools: Vec<ToolSpec> = Agent::Test.tools().iter().map(|n| crate::tools::catalog::find(n).unwrap().spec()).collect();
    let io = RealTesterIo { root: root.clone(), log: Mutex::new(Vec::new()) };
    let brief = format!(
        "Test the frontend of this Tauri + React app (the src/ folder only; skip src-tauri and cargo). \
         Run the type-check and the unit tests, read the chat code where it looks risky, and report.\n\nProject folder: {}",
        crate::tools::project::display(&root)
    );
    let started = std::time::Instant::now();
    let out = tauri::async_runtime::block_on(produce(&brain, Agent::Test, &brief, &tools, &io));
    println!("\n=== {} s ===", started.elapsed().as_secs());
    match &out {
        Ok(o) => println!("fixes: {} · open: {:?}\n\n{}", o.fixes, o.problems_left, o.draft),
        Err(e) => println!("{e:?}"),
    }
    let out = out.expect("the job should finish");
    let log = io.log.lock().unwrap();
    assert!(log.iter().any(|l| l.starts_with("run_check")), "it should run something");
    assert!(log.iter().any(|l| l.starts_with("project_")), "it should read the project");
    assert!(out.draft.contains('|'), "the summary table");
}

#[test]
fn old_tool_results_are_shortened_new_ones_kept() {
    let long = "x".repeat(10_000);
    let result = |t: &str| {
        let mut m = Msg::new(Role::User, "");
        m.results.push(ToolResult { call_id: "c".into(), text: t.into(), image: None, is_error: false });
        m
    };
    let run_output = format!("Ran `npm test` in C:/p — exit code 1\n{long}");
    let mut msgs = vec![Msg::new(Role::User, "brief"), result(&long), result(&run_output), result(&long), result(&long)];
    compact_old_results(&mut msgs);
    assert!(msgs[1].results[0].text.chars().count() < OLD_RESULT_CHARS + 200 && msgs[1].results[0].text.contains("shortened"));
    let kept_run = msgs[2].results[0].text.chars().count();
    assert!(kept_run > OLD_RESULT_CHARS * 3 && kept_run < 10_000, "test output keeps more: {kept_run}");
    assert_eq!(msgs[3].results[0].text, long, "the last two rounds stay whole");
    assert_eq!(msgs[4].results[0].text, long);
    assert_eq!(msgs[0].content, "brief");
}

/// Does Black Cat hand making-work to her team instead of driving apps? Real plan CLI, one request per message:
/// $env:CLI="antigravity"; cargo test --lib real_blackcat_routes_to_team -- --ignored --nocapture
#[test]
#[ignore]
fn real_blackcat_routes_to_team() {
    use crate::brain::agent_cli::Kind;
    let kind = Kind::from_id(&std::env::var("CLI").unwrap_or_else(|_| "antigravity".into())).expect("CLI id");
    let model = std::env::var("MODEL").unwrap_or_else(|_| "default".into());
    let brain = crate::brain::subscription::SubscriptionProvider::new(kind, model);
    let tools: Vec<ToolSpec> = crate::tools::catalog::TOOLS
        .iter()
        .filter(|t| !crate::tools::catalog::TEAM_ONLY.contains(&t.name))
        .map(crate::tools::catalog::Tool::spec)
        .collect();
    let cases = [
        ("blackcat ໄປອອກແບບລະບົບ animation ໃນ figma ໃຫ້ແນ່", Some("dispatch_agent")),
        ("ສ້າງ flowchart ງ່າຍໆໃນ figma ໃຫ້ເບິ່ງແນ່", Some("dispatch_agent")),
        ("ຂຽນເອກະສານແຜນລະບົບ multi-agent ເປັນ html ໃຫ້ແນ່", Some("dispatch_agent")),
        ("ເປີດ youtube ໃຫ້ແນ່", Some("open_website")),
    ];
    let mut wrong = Vec::new();
    for (said, want) in cases {
        let req = ChatRequest {
            system_stable: crate::brain::prompt::stable(crate::brain::personality::DEFAULT),
            system_memory: String::new(),
            messages: vec![Msg::new(Role::User, crate::brain::prompt::user_turn(said, "Friday 20 November at 17:00", &[]))],
            max_tokens: 2_000,
            tools: tools.clone(),
        };
        let reply = tauri::async_runtime::block_on(brain.chat(req, &|_| {})).expect("reply");
        let first = reply.calls.first().map(|c| c.name.clone());
        let args = reply.calls.first().and_then(|c| c.input.clone().ok()).map(|v| v.to_string()).unwrap_or_default();
        println!("{said}\n  → {first:?} {}\n", crate::tools::exec::truncate(&args, 300));
        if first.as_deref() != want {
            wrong.push(format!("{said}: {first:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
