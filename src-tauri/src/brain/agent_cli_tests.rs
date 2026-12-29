use super::*;
use crate::brain::{ChatRequest, Msg, Role, ToolResult, ToolSpec};
use serde_json::json;

fn req() -> ChatRequest {
    ChatRequest {
        system_stable: "You are Black Cat.".into(),
        system_memory: "User's name: Kham.".into(),
        messages: vec![Msg::new(Role::User, "hi"), Msg::new(Role::Assistant, "hello"), Msg::new(Role::User, "ສະບາຍດີ")],
        max_tokens: 100,
        tools: Vec::new(),
    }
}

#[test]
fn ids_round_trip_and_api_providers_are_not_subscriptions() {
    for id in IDS {
        assert!(is_subscription(id));
    }
    for id in ["anthropic", "gemini", "ollama", "openai", ""] {
        assert!(!is_subscription(id), "{id}");
    }
}

#[test]
fn model_names_are_checked_before_they_reach_the_command_line() {
    assert_eq!(model_arg("default"), None);
    assert_eq!(model_arg("auto"), None);
    assert_eq!(model_arg("  "), None);
    assert_eq!(model_arg("opus"), Some("opus".into()));
    assert_eq!(model_arg("gpt-6-luna"), Some("gpt-6-luna".into()));
    assert_eq!(model_arg("a b"), None);
    assert_eq!(model_arg("x\" --dangerously-skip-permissions"), None);
    assert_eq!(model_arg("x&calc"), None);
}

#[test]
fn prompt_carries_persona_memory_and_the_chat_only_note() {
    let r = req();
    let sys = system_text(&r);
    assert!(sys.starts_with("You are Black Cat."));
    assert!(sys.contains("Kham") && sys.contains(CHAT_ONLY_NOTE));
    let t = transcript(&r);
    assert!(t.contains("### User\nhi") && t.contains("### You\nhello") && t.contains("### User (now)\nສະບາຍດີ"));
    // Codex has no system-prompt flag: the system text leads stdin.
    assert!(stdin_text(Kind::CodexCli, &r).starts_with("<instructions>\nYou are Black Cat."));
    assert!(!stdin_text(Kind::ClaudeCli, &r).contains("You are Black Cat."));
}

#[test]
fn flags_switch_every_cli_tool_off_and_carry_no_user_text() {
    let f = RunFiles::in_dir(Path::new(r"C:\t\run"));
    let claude = args(Kind::ClaudeCli, "opus", &f);
    let pair = |a: &[String], k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    assert_eq!(pair(&claude, "--tools").as_deref(), Some(""));
    assert_eq!(pair(&claude, "--disallowedTools").as_deref(), Some("mcp__*"));
    assert_eq!(pair(&claude, "--max-turns").as_deref(), Some("1"));
    assert_eq!(pair(&claude, "--model").as_deref(), Some("opus"));
    assert!(claude.contains(&"--strict-mcp-config".to_string()) && claude.contains(&"--safe-mode".to_string()));

    let agy = args(Kind::Antigravity, "gemini-4-argon-high", &f);
    assert!(agy.contains(&"--sandbox".to_string()) && agy.contains(&"--disable-slash-commands".to_string()));
    assert_eq!(pair(&agy, "--output-format").as_deref(), Some("stream-json"));
    assert_eq!(pair(&agy, "--model").as_deref(), Some("gemini-4-argon-high"));

    let codex = args(Kind::CodexCli, "default", &f);
    assert_eq!(pair(&codex, "--sandbox").as_deref(), Some("read-only"));
    for feat in ["shell_tool", "unified_exec", "code_mode_host", "multi_agent", "computer_use", "apps", "plugins"] {
        assert!(codex.windows(2).any(|w| w[0] == "--disable" && w[1] == feat), "{feat}");
    }
    assert_eq!(codex.last().map(String::as_str), Some("-"), "prompt from stdin");
    assert!(!codex.iter().any(|a| a.contains("dangerously")));
    for a in claude.iter().chain(&agy).chain(&codex) {
        assert!(!a.contains("Black Cat") && !a.contains("ສະບາຍດີ"));
    }
}

#[test]
fn agy_events() {
    let p = |l| parse_line(Kind::Antigravity, l);
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":0,"state":"DONE","step_type":"user_input"}}"#),
        Event::Ignore
    );
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"ສະບາຍດີ"}}"#),
        Event::Text("ສະບາຍດີ".into())
    );
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":1,"step_type":"planner_response","tool_calls":[{"name":"run_command"}]}}"#),
        Event::Tool("tool_calls".into())
    );
    // An error step is a failure to report, not a tool to stop.
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":9,"step_type":"error_message","error_message":"context too long"}}"#),
        Event::Error("context too long".into())
    );
    assert!(matches!(
        p(r#"{"event":"step_update","step_update":{"step_index":9,"step_type":"error_message"}}"#),
        Event::Error(e) if e.contains("error_message")
    ));
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":3,"step_type":"run_command"}}"#),
        Event::Tool("run_command".into())
    );
    assert_eq!(
        p(r#"{"event":"step_update","step_update":{"step_index":1,"step_type":"tool_execution"}}"#),
        Event::Tool("tool_execution".into())
    );
    assert!(matches!(
        p(r#"{"event":"result","result":{"status":"SUCCESS","response":"ສະບາຍດີ","usage":{"input_tokens":100,"output_tokens":4,"cache_read_tokens":20}}}"#),
        Event::Usage(Usage { input: 100, output: 4, cache_read: 20, .. })
    ));
}

// Lines below are real output (shortened) from codex-cli 0.159
// and the Claude Code stream-json format.

#[test]
fn codex_events() {
    let p = |l| parse_line(Kind::CodexCli, l);
    assert_eq!(p(r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"ສະບາຍດີ!"}}"#), Event::Text("ສະບາຍດີ!".into()));
    assert_eq!(p(r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Exceeded skills context budget."}}"#), Event::Ignore);
    assert_eq!(
        p(r#"{"type":"item.started","item":{"id":"item_2","type":"collab_tool_call","tool":"wait","status":"in_progress"}}"#),
        Event::Tool("collab_tool_call".into())
    );
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"command_execution","command":"type x"}}"#), Event::Tool("command_execution".into()));
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"mcp_tool_call"}}"#), Event::Tool("mcp_tool_call".into()));
    assert_eq!(p(r#"{"type":"item.started","item":{"type":"something_new"}}"#), Event::Tool("something_new".into()));
    assert!(matches!(
        p(r#"{"type":"turn.completed","usage":{"input_tokens":20207,"cached_input_tokens":7,"output_tokens":18}}"#),
        Event::Usage(Usage { input: 20200, cache_read: 7, output: 18, .. })
    ));
    assert_eq!(p(r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit."}}"#), Event::Error("You've hit your usage limit.".into()));
    assert_eq!(p("not json"), Event::Ignore);
}

#[test]
fn claude_events() {
    let p = |l| parse_line(Kind::ClaudeCli, l);
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ໂອ"}}}"#),
        Event::Text("ໂອ".into())
    );
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"Bash"}}}"#),
        Event::Tool("Bash".into())
    );
    assert_eq!(
        p(r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"server_tool_use","name":"web_search"}}}"#),
        Event::Tool("web_search".into())
    );
    assert_eq!(p(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}"#), Event::Tool("Read".into()));
    assert_eq!(p(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#), Event::Ignore);
    assert_eq!(p(r#"{"type":"result","subtype":"success","is_error":false,"result":"hi"}"#), Event::Final("hi".into()));
    assert_eq!(p(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#), Event::Error("Not logged in".into()));
}

#[test]
fn failures_are_sorted_into_plain_kinds() {
    assert!(classify(Kind::CodexCli, "Not logged in").starts_with("login|Codex|"));
    assert!(classify(Kind::ClaudeCli, "Not logged in · Please run /login").starts_with("login|"));
    assert!(classify(Kind::CodexCli, "You've hit your usage limit. Try again at 4:12 PM.").starts_with("limit|Codex|"));
    assert!(classify(Kind::Antigravity, "request timed out (DEADLINE_EXCEEDED)").starts_with("timeout|"));
    assert!(classify(Kind::Antigravity, "fetch failed: ECONNRESET socket hang up").starts_with("offline|"));
    assert!(classify(Kind::Antigravity, "HTTP 503 Service Unavailable - overloaded").starts_with("busy|"));
    assert!(classify(Kind::CodexCli, "exit code: 2").starts_with("failed|"));
    assert_eq!(error_detail("tool", Kind::CodexCli, "a\nb"), "tool|Codex|a b");
}

#[test]
fn prompt_includes_tools_and_tool_results_when_tools_are_offered() {
    let mut r = req();
    r.tools.push(ToolSpec {
        name: "get_time".into(),
        description: "Get the current time.".into(),
        schema: json!({"type":"object","properties":{}}),
    });
    let sys = system_text(&r);
    assert!(sys.contains(TOOL_NOTE));
    assert!(sys.contains("<tools>") && sys.contains("get_time: Get the current time."));
    assert!(!sys.contains(CHAT_ONLY_NOTE));

    let mut asst = Msg::new(Role::Assistant, "");
    asst.calls.push(ToolCall {
        id: "plan_call_1".into(),
        name: "get_time".into(),
        input: Ok(json!({})),
    });
    let mut res = Msg::new(Role::User, "");
    res.results.push(ToolResult {
        call_id: "plan_call_1".into(),
        text: "20:30".into(),
        image: None,
        is_error: false,
    });
    r.messages.push(asst);
    r.messages.push(res);

    let t = transcript(&r);
    assert!(t.contains("<tool_call>{\"arguments\":{},\"name\":\"get_time\"}</tool_call>") || t.contains("<tool_call>{\"name\":\"get_time\",\"arguments\":{}}</tool_call>"));
    assert!(t.contains("### Tool results (now)\n<tool_result id=\"plan_call_1\" status=\"ok\">\n20:30\n</tool_result>"));
    assert!(t.contains("Continue from the tool results above"));
}

#[test]
fn extracts_valid_and_fenced_tool_calls() {
    let text = "ດຽວຊອກໃຫ້ <tool_call>{\"name\":\"open_website\",\"arguments\":{\"url\":\"https://example.com\"}}</tool_call>\n\
                <tool_call>```json\n{\"name\":\"get_time\",\"arguments\":{}}\n```</tool_call>";
    let calls = extract_tool_calls(text);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].id, "plan_call_1");
    assert_eq!(calls[0].name, "open_website");
    assert_eq!(calls[0].input, Ok(json!({"url": "https://example.com"})));
    assert_eq!(calls[1].id, "plan_call_2");
    assert_eq!(calls[1].name, "get_time");
    assert_eq!(calls[1].input, Ok(json!({})));
}
