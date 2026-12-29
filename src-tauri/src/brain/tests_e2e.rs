//! End-to-end checks of both adapters against a fake local HTTP server
//! (no network, no API key needed).

use super::anthropic::Anthropic;
use super::errors::{classify, BrainError};
use super::openai::OpenAiCompat;
use super::{ChatRequest, Msg, Provider, Role};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Serve one HTTP response, returning the base URL and the captured request.
pub(crate) fn fake_server(status: &str, content_type: &str, body: &str) -> (String, Arc<Mutex<String>>) {
    fake_server_seq(&[(status, content_type, body)])
}

/// Serve these responses in order, one per connection. The captured request
/// is the last one received.
pub(crate) fn fake_server_seq(responses: &[(&str, &str, &str)]) -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let responses: Vec<String> = responses
        .iter()
        .map(|(status, content_type, body)| {
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        })
        .collect();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen2 = seen.clone();
    std::thread::spawn(move || {
        for response in responses {
            let (sock, _) = listener.accept().unwrap();
            answer(sock, &response, &seen2);
        }
    });
    (format!("http://{addr}/v1"), seen)
}

fn answer(mut sock: std::net::TcpStream, response: &str, seen: &Mutex<String>) {
    {
        let mut buf = vec![0u8; 65536];
        let mut req = Vec::new();
        // Read headers + body (Content-Length) of the request.
        loop {
            let n = sock.read(&mut buf).unwrap();
            req.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&req);
            if let Some(h) = text.find("\r\n\r\n") {
                let len = text[..h]
                    .lines()
                    .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                    .unwrap_or(0);
                if req.len() >= h + 4 + len {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        *seen.lock().unwrap() = String::from_utf8_lossy(&req).into_owned();
        sock.write_all(response.as_bytes()).unwrap();
    }
}

fn request() -> ChatRequest {
    ChatRequest {
        system_stable: "STABLE".into(),
        system_memory: "MEMORY".into(),
        messages: vec![Msg::new(Role::User, "ສະບາຍດີ")],
        max_tokens: 100,
        tools: Vec::new(),
    }
}

fn collect(p: &dyn Provider) -> (anyhow::Result<String>, Vec<String>) {
    let chunks = Arc::new(Mutex::new(Vec::new()));
    let c2 = chunks.clone();
    let on_chunk = move |s: String| c2.lock().unwrap().push(s);
    let result = tauri::async_runtime::block_on(p.chat(request(), &on_chunk)).map(|r| r.text);
    let chunks = chunks.lock().unwrap().clone();
    (result, chunks)
}

#[test]
fn openai_compatible_streams_text() {
    let sse = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"ສະບາຍ\"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"ດີ!\"}}]}\n\n\
               data: [DONE]\n\n";
    let (base, seen) = fake_server("200 OK", "text/event-stream", sse);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "llama3".into(), api_key: Some("k".into()) };
    let (result, chunks) = collect(&p);
    assert_eq!(result.unwrap(), "ສະບາຍດີ!");
    assert_eq!(chunks, vec!["ສະບາຍ", "ດີ!"]);
    let req = seen.lock().unwrap().clone();
    assert!(req.starts_with("POST /v1/chat/completions"));
    assert!(req.to_lowercase().contains("authorization: bearer k"));
    assert!(req.contains("\"stream\":true"));
    assert!(req.contains("STABLE\\n\\nMEMORY"), "system = stable then memory");
}

#[test]
fn anthropic_streams_text_with_cache_breakpoints() {
    let sse = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"\"}}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"there [pose:dance]\"}}\n\n\
               event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n\
               event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let (base, seen) = fake_server("200 OK", "text/event-stream", sse);
    let p = Anthropic { http: reqwest::Client::new(), base_url: base, model: "claude-opus-5-5".into(), api_key: "sk".into() };
    let (result, _) = collect(&p);
    assert_eq!(result.unwrap(), "Hi there [pose:dance]");
    let req = seen.lock().unwrap().clone();
    assert!(req.starts_with("POST /v1/messages"));
    assert!(req.contains("x-api-key: sk"));
    assert!(req.contains("anthropic-version: 2026-10-21"));
    assert!(req.contains("\"cache_control\":{\"type\":\"ephemeral\"}"));
}

#[test]
fn http_errors_become_plain_kinds() {
    let (base, _) = fake_server("401 Unauthorized", "application/json", r#"{"error":{"message":"bad key"}}"#);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: None };
    let err = collect(&p).0.unwrap_err();
    assert_eq!(classify(&err), BrainError::BadKey);

    let refusal = "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n\
                   data: {\"type\":\"message_stop\"}\n\n";
    let (base, _) = fake_server("200 OK", "text/event-stream", refusal);
    let p = Anthropic { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: "sk".into() };
    assert_eq!(classify(&collect(&p).0.unwrap_err()), BrainError::Refused);
}

#[test]
fn busy_server_is_tried_again() {
    let busy = r#"{"error":{"code":503,"message":"The model is overloaded. Please try again later.","status":"UNAVAILABLE"}}"#;
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ມາແລ້ວ\"}}]}\n\ndata: [DONE]\n\n";
    let (base, _) = fake_server_seq(&[
        ("503 Service Unavailable", "application/json", busy),
        ("200 OK", "text/event-stream", sse),
    ]);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: None };
    assert_eq!(collect(&p).0.unwrap(), "ມາແລ້ວ");

    let msg = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n\
               event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let (base, _) = fake_server_seq(&[
        ("529 Overloaded", "application/json", r#"{"type":"error","error":{"type":"overloaded_error"}}"#),
        ("200 OK", "text/event-stream", msg),
    ]);
    let p = Anthropic { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: "sk".into() };
    assert_eq!(collect(&p).0.unwrap(), "hi");
}

#[test]
fn still_busy_after_retries_says_so() {
    let busy = ("503 Service Unavailable", "application/json", r#"{"error":{"message":"overloaded"}}"#);
    let (base, _) = fake_server_seq(&[busy, busy, busy]);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: None };
    assert_eq!(classify(&collect(&p).0.unwrap_err()), BrainError::ServerBusy("503".into()));
}

#[test]
fn short_rate_limit_waits_and_tries_again() {
    let rate = r#"{"error":{"message":"Rate limit reached for gpt-5 on tokens per min (TPM): Limit 30000, Used 29000, Requested 2000. Please try again in 1s.","type":"tokens","code":"rate_limit_exceeded"}}"#;
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
    let (base, _) = fake_server_seq(&[("429 Too Many Requests", "application/json", rate), ("200 OK", "text/event-stream", sse)]);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "gpt-5".into(), api_key: None };
    assert_eq!(collect(&p).0.unwrap(), "ok");

    let msg = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n\
               event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let anthropic_rate = r#"{"type":"error","error":{"type":"rate_limit_error","message":"Please try again in 1s"}}"#;
    let (base, _) = fake_server_seq(&[("429 Too Many Requests", "application/json", anthropic_rate), ("200 OK", "text/event-stream", msg)]);
    let p = Anthropic { http: reqwest::Client::new(), base_url: base, model: "m".into(), api_key: "sk".into() };
    assert_eq!(collect(&p).0.unwrap(), "hi");
}

#[test]
fn out_of_credit_is_said_at_once_without_retrying() {
    // One response only: a retry would find no server and fail differently.
    let no_credit = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#;
    let (base, _) = fake_server("429 Too Many Requests", "application/json", no_credit);
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "gpt-5".into(), api_key: None };
    assert_eq!(
        classify(&collect(&p).0.unwrap_err()),
        BrainError::Quota("credit|gpt-5|You exceeded your current quota, please check your plan and billing details.".into())
    );
}

#[test]
fn local_server_not_running_is_explained() {
    // Port 9 (discard) on localhost: nothing listens there, so the connect is refused.
    let p = OpenAiCompat {
        http: reqwest::Client::new(),
        base_url: "http://127.0.0.1:9/v1".into(),
        model: "llama3".into(),
        api_key: None,
    };
    let err = collect(&p).0.unwrap_err();
    assert_eq!(classify(&err), BrainError::LocalServerDown("local server".into()));
}

/// Talks to a real Ollama if one is running: `cargo test real_ollama -- --ignored --nocapture`
#[test]
#[ignore]
fn real_ollama() {
    let http = reqwest::Client::new();
    let base = "http://localhost:11434/v1".to_string();
    let models = tauri::async_runtime::block_on(super::openai::list_models(&http, &base, None)).unwrap();
    println!("models: {models:?}");

    // A model that isn't installed gives a readable error.
    let p = OpenAiCompat { http: http.clone(), base_url: base.clone(), model: "no-such-model-xyz".into(), api_key: None };
    let err = collect(&p).0.unwrap_err();
    println!("missing model -> {:?}", classify(&err));
    assert_eq!(classify(&err), BrainError::ModelNotFound("no-such-model-xyz".into()));

    let Some(model) = std::env::var("OLLAMA_MODEL").ok().or_else(|| models.first().cloned()) else {
        println!("no models installed; skipping the chat part (ollama pull <model> to enable)");
        return;
    };
    let p = OpenAiCompat { http, base_url: base, model: model.clone(), api_key: None };
    let req = ChatRequest {
        system_stable: super::prompt::stable(super::personality::DEFAULT),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, super::prompt::user_turn("ສະບາຍດີ! ເຕັ້ນໃຫ້ເບິ່ງແດ່", "Sunday 16 November, 21:00", &[]),)],
        max_tokens: 400,
        tools: Vec::new(),
    };
    let chunks = Arc::new(Mutex::new(0usize));
    let c2 = chunks.clone();
    let on_chunk = move |_: String| *c2.lock().unwrap() += 1;
    let raw = tauri::async_runtime::block_on(p.chat(req, &on_chunk)).unwrap().text;
    let (clean, pose) = super::filter::ReplyFilter::clean(&raw);
    println!("model: {model}\nchunks: {}\nraw: {raw}\nclean: {clean}\npose: {pose:?}", chunks.lock().unwrap());
    assert!(!clean.is_empty());
}

/// Gemini with the key stored in the keychain (never printed): model list,
/// a plain chat, then a chat with every tool, like the app sends.
/// `GEMINI_MODEL=gemini-2.5-flash cargo test --lib real_gemini -- --ignored --nocapture`
#[test]
#[ignore]
fn real_gemini() {
    let key = super::secrets::get("gemini").expect("no Gemini key in the keychain");
    let http = reqwest::Client::new();
    let base = "https://generativelanguage.googleapis.com/v1beta/openai".to_string();
    let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".into());
    match tauri::async_runtime::block_on(super::gemini::list_models(&http, &key)) {
        Ok(list) => println!("models ({}): {:?}", list.len(), list.iter().take(12).collect::<Vec<_>>()),
        Err(e) => println!("model list error: {e:?}"),
    }
    // Raw reply, to see Google's own words.
    let raw = tauri::async_runtime::block_on(async {
        let r = http
            .post(format!("{base}/chat/completions"))
            .timeout(std::time::Duration::from_secs(70))
            .bearer_auth(&key)
            .json(&serde_json::json!({ "model": model, "messages": [{ "role": "user", "content": "hi" }] }))
            .send()
            .await;
        let Ok(r) = r else { return (0, "no answer within 70 s".to_string()) };
        (r.status().as_u16(), r.text().await.unwrap_or_default())
    });
    let flat = raw.1.split_whitespace().collect::<Vec<_>>().join(" ");
    println!("raw non-stream: {} {}", raw.0, flat.chars().take(500).collect::<String>());
    let p = OpenAiCompat { http, base_url: base, model: model.clone(), api_key: Some(key) };
    let ask = |tools: Vec<crate::brain::ToolSpec>| ChatRequest {
        system_stable: super::prompt::stable(super::personality::DEFAULT),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, super::prompt::user_turn(&std::env::var("BLACKCAT_PROMPT").unwrap_or_else(|_| "ສະບາຍດີ".into()), "Tuesday 17 November, 08:30", &[]))],
        max_tokens: 400,
        tools,
    };
    match tauri::async_runtime::block_on(p.chat(ask(Vec::new()), &|_| {})) {
        Ok(r) => println!("plain chat OK ({model}): {:?}", r.text),
        Err(e) => println!("plain chat ERROR: {:?} | {e}", classify(&e)),
    }
    let tools: Vec<_> = crate::tools::catalog::TOOLS.iter().map(crate::tools::catalog::Tool::spec).collect();
    match tauri::async_runtime::block_on(p.chat(ask(tools), &|_| {})) {
        Ok(r) => println!("chat with tools OK: {:?} calls={:?}", r.text, r.calls.iter().map(|c| (&c.name, &c.input)).collect::<Vec<_>>()),
        Err(e) => println!("chat with tools ERROR: {:?} | {e}", classify(&e)),
    }
}

/// Gemini, two rounds like the app: a tool call, then its result sent back.
/// `GEMINI_MODEL=gemini-3-flash-preview cargo test --lib real_gemini_tools -- --ignored --nocapture`
#[test]
#[ignore]
fn real_gemini_tools() {
    let key = super::secrets::get("gemini").expect("no Gemini key in the keychain");
    let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-3-flash-preview".into());
    let p = OpenAiCompat {
        http: reqwest::Client::new(),
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
        model,
        api_key: Some(key),
    };
    let tools: Vec<_> = crate::tools::catalog::TOOLS.iter().map(crate::tools::catalog::Tool::spec).collect();
    let mut req = ChatRequest {
        system_stable: super::prompt::stable(super::personality::DEFAULT),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, super::prompt::user_turn("ເປີດ YouTube ໃຫ້ແດ່", "Tuesday 17 November, 09:40", &[]))],
        max_tokens: 1500,
        tools,
    };
    if std::env::var("SHOW_RAW").is_ok() {
        // How Gemini lays out a streamed tool call (to see where the signature is).
        let body = serde_json::json!({
            "model": p.model, "stream": true,
            "messages": [{ "role": "user", "content": "open youtube.com" }],
            "tools": [{ "type": "function", "function": { "name": "open_website", "description": "Open a URL",
                "parameters": { "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] } } }]
        });
        let text = tauri::async_runtime::block_on(async {
            p.http.post(format!("{}/chat/completions", p.base_url)).bearer_auth(p.api_key.as_deref().unwrap()).json(&body).send().await.unwrap().text().await.unwrap()
        });
        for line in text.lines().filter(|l| l.contains("tool_calls")) {
            println!("RAW {}", line.chars().take(700).collect::<String>());
        }
    }
    let r1 = tauri::async_runtime::block_on(p.chat(req.clone(), &|_| {})).unwrap();
    println!("round 1: text={:?} calls={:?} raw={:?}", r1.text, r1.calls.iter().map(|c| &c.name).collect::<Vec<_>>(), r1.raw.as_ref().map(|v| v.to_string().chars().take(300).collect::<String>()));
    let mut asst = Msg::new(Role::Assistant, r1.text.clone());
    asst.calls = r1.calls.clone();
    asst.raw = r1.raw.clone();
    req.messages.push(asst);
    let mut res = Msg::new(Role::User, "");
    for c in &r1.calls {
        res.results.push(crate::brain::ToolResult { call_id: c.id.clone(), text: "opened https://www.youtube.com/".into(), image: None, is_error: false });
    }
    req.messages.push(res);
    match tauri::async_runtime::block_on(p.chat(req, &|_| {})) {
        Ok(r) => println!("round 2 OK: {:?}", r.text),
        Err(e) => println!("round 2 ERROR: {:?} | {e}", classify(&e)),
    }
}

/// Phase 6 check at the model level: a fresh conversation (as after a
/// restart) with the name only in memories.md must answer "what's my name".
/// `cargo test --lib real_memory_name -- --ignored --nocapture`
#[test]
#[ignore]
fn real_memory_name() {
    let model = std::env::var("OLLAMA_MODEL").unwrap_or_else(|_| "gemma3:4b".into());
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: "http://localhost:11434/v1".into(), model: model.clone(), api_key: None };
    let req = ChatRequest {
        system_stable: super::prompt::stable(super::personality::DEFAULT),
        system_memory: super::prompt::memory_block("# Memories\n- ຊື່ ສົມພອນ\n- Drives a 2012 Toyota Vios", ""),
        messages: vec![Msg::new(Role::User, super::prompt::user_turn("ຂ້ອຍຊື່ຫຍັງ? ແລ້ວຂ້ອຍຂັບລົດຫຍັງ?", "Monday 16 November, 21:30", &[]))],
        max_tokens: 300,
        tools: Vec::new(),
    };
    let raw = tauri::async_runtime::block_on(p.chat(req, &|_| {})).unwrap().text;
    let (clean, _) = super::filter::ReplyFilter::clean(&raw);
    println!("model: {model}\nreply: {clean}");
    assert!(clean.contains("ສົມພອນ"), "the name from memories.md");
}

/// "ເປີດ YouTube" against a real tool-capable Ollama model, two rounds:
/// the model calls open_website, gets the result, then answers in text.
/// `OLLAMA_TOOL_MODEL=qwen3:4b cargo test --lib real_ollama_tools -- --ignored --nocapture`
#[test]
#[ignore]
fn real_ollama_tools() {
    use super::{ToolResult, ToolSpec};
    let model = std::env::var("OLLAMA_TOOL_MODEL").unwrap_or_else(|_| "qwen3:4b".into());
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: "http://localhost:11434/v1".into(), model: model.clone(), api_key: None };
    let tools: Vec<ToolSpec> = crate::tools::catalog::TOOLS
        .iter()
        .filter(|t| t.level != crate::tools::catalog::Level::Danger)
        .map(|t| t.spec())
        .collect();
    let mut req = ChatRequest {
        system_stable: super::prompt::stable(super::personality::DEFAULT),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, super::prompt::user_turn("ເປີດ YouTube ໃຫ້ແດ່", "Sunday 16 November, 21:00", &[]))],
        max_tokens: 1500,
        tools,
    };
    let t = std::time::Instant::now();
    let r1 = tauri::async_runtime::block_on(p.chat(req.clone(), &|_| {})).unwrap();
    println!("round 1 ({:?}): text={:?} calls={:?}", t.elapsed(), r1.text, r1.calls);
    let call = r1.calls.iter().find(|c| c.name == "open_website").expect("expected an open_website call");
    let url = call.input.as_ref().unwrap()["url"].as_str().unwrap().to_string();
    assert!(url.contains("youtube"), "{url}");
    assert_eq!(crate::tools::catalog::validate(&(crate::tools::catalog::find("open_website").unwrap().schema)(), call.input.as_ref().unwrap()), Ok(()));

    let mut asst = Msg::new(Role::Assistant, r1.text.clone());
    asst.calls = r1.calls.clone();
    req.messages.push(asst);
    let mut res = Msg::new(Role::User, "");
    for c in &r1.calls {
        res.results.push(ToolResult { call_id: c.id.clone(), text: format!("opened {url}"), image: None, is_error: false });
    }
    req.messages.push(res);
    let t = std::time::Instant::now();
    let r2 = tauri::async_runtime::block_on(p.chat(req, &|_| {})).unwrap();
    let (clean, pose) = super::filter::ReplyFilter::clean(&r2.text);
    println!("round 2 ({:?}): {clean:?} pose={pose:?} calls={}", t.elapsed(), r2.calls.len());
    assert!(!clean.is_empty());
}

/// A picture to a vision model on Ollama: `cargo test --lib real_ollama_vision -- --ignored --nocapture`
#[test]
#[ignore]
fn real_ollama_vision() {
    use base64::Engine;
    // 64x64 solid red PNG, made on the fly.
    let img = image::RgbImage::from_pixel(64, 64, image::Rgb([220, 30, 30]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let model = std::env::var("OLLAMA_VISION_MODEL").unwrap_or_else(|_| "gemma3:4b".into());
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: "http://localhost:11434/v1".into(), model, api_key: None };
    let mut m = Msg::new(Role::User, "What single color fills this image? Answer with one English word.");
    m.images.push(super::ImageData { media_type: "image/png".into(), base64: base64::engine::general_purpose::STANDARD.encode(&png) });
    let req = ChatRequest { system_stable: "Be brief.".into(), system_memory: String::new(), messages: vec![m], max_tokens: 50, tools: Vec::new() };
    let t = std::time::Instant::now();
    let reply = tauri::async_runtime::block_on(p.chat(req, &|_| {})).unwrap();
    println!("({:?}) {:?}", t.elapsed(), reply.text);
    assert!(reply.text.to_lowercase().contains("red"), "{}", reply.text);
}
