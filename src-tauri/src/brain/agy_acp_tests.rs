use super::*;
use crate::brain::errors::classify;
use std::sync::Mutex;

fn img() -> ImageData {
    ImageData { media_type: "image/png".into(), base64: "AAA".into() }
}

#[test]
fn requests_carry_text_and_pictures() {
    let v: Value = serde_json::from_str(init_msg().trim()).unwrap();
    assert_eq!((v["id"].as_u64(), v["method"].as_str()), (Some(ID_INIT), Some("initialize")));
    assert_eq!(v["params"]["clientCapabilities"]["terminal"], false);
    let v: Value = serde_json::from_str(new_msg("C:\\run").trim()).unwrap();
    assert_eq!(v["params"]["mcpServers"], json!([]), "none of the user's MCP servers");
    let i = img();
    let line = prompt_msg("s1", "ເບິ່ງ", &[&i]);
    assert_eq!(line.matches('\n').count(), 1, "one line per message");
    let v: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(v["params"]["sessionId"], "s1");
    assert_eq!(v["params"]["prompt"][0], json!({ "type": "text", "text": "ເບິ່ງ" }));
    assert_eq!(v["params"]["prompt"][1], json!({ "type": "image", "mimeType": "image/png", "data": "AAA" }));
}

#[test]
fn every_way_of_acting_is_a_tool() {
    let upd = |u: &str| format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{u}}}}}"#);
    assert_eq!(parse(&upd(r#"{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read file","kind":"read"}"#)), Acp::Tool("Read file".into()));
    assert_eq!(parse(&upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"t1"}"#)), Acp::Tool("t1".into()));
    for m in ["session/request_permission", "fs/read_text_file", "fs/write_text_file", "terminal/create"] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":9,"method":"{m}","params":{{}}}}"#);
        assert_eq!(parse(&line), Acp::Tool(m.into()));
    }
    assert_eq!(parse(r#"{"jsonrpc":"2.0","id":"x","method":"something/else"}"#), Acp::Ask(json!("x")));
}

#[test]
fn text_replies_and_errors_are_read() {
    let chunk = r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ສະ"}}}}"#;
    assert_eq!(parse(chunk), Acp::Text("ສະ".into()));
    let thought = r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hmm"}}}}"#;
    assert_eq!(parse(thought), Acp::Ignore, "thinking is not shown");
    assert_eq!(parse(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#), Acp::Reply { id: 2, result: json!({ "sessionId": "s" }) });
    assert_eq!(
        parse(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}"#),
        Acp::Failed { id: 1, message: "Authentication required".into() }
    );
    assert_eq!(parse("not json"), Acp::Ignore);
    let u = usage(&json!({ "usage": { "inputTokens": 100, "outputTokens": 7, "cachedReadTokens": 40 } }));
    assert_eq!((u.input, u.output, u.cache_read), (60, 7, 40));
}

/// A fake server: `cmd /c type <file>` prints the replies (ids are fixed, so
/// the order works without reading our requests).
fn fake(lines: &str) -> (AcpRun, PathBuf) {
    let dir = std::env::temp_dir().join(format!("blackcat-acp-{}-{}", std::process::id(), lines.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.jsonl");
    std::fs::write(&out, lines).unwrap();
    let run = AcpRun {
        program: "cmd".into(),
        args: vec!["/c".into(), "type".into(), out.to_string_lossy().into_owned()],
        env: Vec::new(),
        dir: dir.clone(),
        model: None,
        text: "hi".into(),
        images: vec![img()],
        quiet: Duration::from_secs(20),
    };
    (run, dir)
}

fn go(run: &AcpRun, on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
    tauri::async_runtime::block_on(super::run(run, on_chunk))
}

#[cfg(windows)]
#[test]
fn a_fake_server_streams_the_answer_and_usage() {
    let (run, dir) = fake(concat!(
        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#, "\n",
        r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ຮູບ"}}}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ລົດ"}}}}"#, "\n",
        r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn","usage":{"inputTokens":50,"outputTokens":3}}}"#, "\n",
    ));
    let seen = Mutex::new(String::new());
    let reply = go(&run, &|c| seen.lock().unwrap().push_str(&c)).unwrap();
    assert_eq!(reply.text, "ຮູບລົດ");
    assert_eq!(*seen.lock().unwrap(), "ຮູບລົດ");
    assert_eq!((reply.usage.input, reply.usage.output), (50, 3));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(windows)]
#[test]
fn a_fake_server_that_reaches_for_a_tool_is_stopped() {
    let (run, dir) = fake(concat!(
        r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, "\n",
        r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"t","title":"run_command"}}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"done it"}}}}"#, "\n",
    ));
    let seen = Mutex::new(String::new());
    let e = classify(&go(&run, &|c| seen.lock().unwrap().push_str(&c)).unwrap_err());
    assert!(matches!(&e, BrainError::AgentCli(d) if d.starts_with("tool|Antigravity|run_command")), "{e:?}");
    assert!(seen.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(windows)]
#[test]
fn a_sign_in_failure_is_explained() {
    let (run, dir) = fake(concat!(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}"#, "\n"));
    let e = classify(&go(&run, &|_| {}).unwrap_err());
    assert!(matches!(&e, BrainError::AgentCli(d) if d.starts_with("login|Antigravity|")), "{e:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Real plan CLI looking at a picture (uses the plan's quota). CLI = antigravity | claude-cli | codex-cli:
/// $env:CLI="antigravity"; cargo test --lib real_cli_sees_a_picture -- --ignored --nocapture
#[test]
#[ignore]
fn real_cli_sees_a_picture() {
    use crate::brain::{ChatRequest, Msg, Provider, Role};
    use base64::Engine;
    let kind = Kind::from_id(&std::env::var("CLI").unwrap_or_else(|_| "antigravity".into())).expect("CLI id");
    let model = std::env::var("MODEL").unwrap_or_else(|_| "default".into());
    let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../public/sprites/idle.png")).unwrap();
    let mut turn = Msg::new(Role::User, "Describe the attached picture in one short English sentence. If you see no picture, say NO PICTURE.");
    turn.images = vec![ImageData { media_type: "image/png".into(), base64: base64::engine::general_purpose::STANDARD.encode(png) }];
    let req = ChatRequest { system_stable: "You are a helpful friend.".into(), system_memory: String::new(), messages: vec![turn], max_tokens: 300, tools: Vec::new() };
    let p = crate::brain::subscription::SubscriptionProvider::new(kind, model);
    let reply = tauri::async_runtime::block_on(p.chat(req, &|c| print!("{c}"))).unwrap();
    println!("\n{:?}", reply.usage);
    assert!(!reply.text.contains("NO PICTURE"), "{}", reply.text);
}
