//! OpenAI-compatible Chat Completions (`POST {base}/chat/completions`, streamed).
//! Works with OpenAI, Ollama, LM Studio, OpenRouter, NVIDIA and other compatible servers.

use super::errors::{from_status, from_stream_error, from_transport, BrainError};
use super::sse::SseParser;
use super::usage::{self, Usage};
use super::{ChatReply, ChatRequest, Msg, Provider, Role, ToolCall, ToolSpec};
use futures_util::StreamExt;
use serde_json::{json, Value};

pub struct OpenAiCompat {
    pub http: reqwest::Client,
    pub base_url: String,
    pub model: String,
    /// Local servers don't need one.
    pub api_key: Option<String>,
}

pub fn endpoint(base_url: &str, path: &str) -> String {
    format!("{}/{}", base_url.trim_end_matches('/'), path)
}

/// What one streamed chunk carries.
#[derive(Default, Debug, PartialEq)]
struct CallPiece {
    /// Missing from some servers (Gemini sends whole calls, with an id).
    index: Option<usize>,
    /// Position in this chunk, when there is neither index nor id.
    pos: usize,
    id: Option<String>,
    name: Option<String>,
    args: String,
    /// Provider data to send back with the call (Gemini: thought_signature).
    extra: Option<Value>,
}

#[derive(Default, Debug, PartialEq)]
struct Delta {
    text: Option<String>,
    /// One per tool-call piece.
    tools: Vec<CallPiece>,
    finish: Option<String>,
    usage: Option<Usage>,
}

fn parse_chunk(data: &str, model: &str) -> Result<Delta, BrainError> {
    let v: Value = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => return Ok(Delta::default()), // keep-alives and the like
    };
    if let Some(err) = v.get("error") {
        // OpenRouter and Gemini put an HTTP status in `code` mid-stream.
        if let Some(status) = err.get("code").and_then(Value::as_u64).filter(|s| (400..600).contains(s)) {
            return Err(from_status(status as u16, data, model));
        }
        let message = err.get("message").and_then(Value::as_str).unwrap_or_else(|| err.as_str().unwrap_or(""));
        let code = err
            .get("code")
            .and_then(Value::as_str)
            .or_else(|| err.get("type").and_then(Value::as_str))
            .unwrap_or("");
        return Err(from_stream_error(code, message, model));
    }
    let mut d = Delta {
        text: v
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        finish: v.pointer("/choices/0/finish_reason").and_then(Value::as_str).map(str::to_string),
        usage: v.get("usage").filter(|u| u.is_object()).map(|u| {
            let n = |p: &str| u.pointer(p).and_then(Value::as_u64).unwrap_or(0);
            let cached = n("/prompt_tokens_details/cached_tokens");
            Usage { input: n("/prompt_tokens").saturating_sub(cached), output: n("/completion_tokens"), cache_read: cached, cache_write: 0 }
        }),
        ..Default::default()
    };
    if let Some(calls) = v.pointer("/choices/0/delta/tool_calls").and_then(Value::as_array) {
        for (i, c) in calls.iter().enumerate() {
            let index = c.get("index").and_then(Value::as_u64).map(|n| n as usize);
            let id = c.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
            let name = c.pointer("/function/name").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
            // Some servers send the arguments as an object instead of a string.
            let args = match c.pointer("/function/arguments") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let extra = c.get("extra_content").filter(|e| !e.is_null()).cloned();
            d.tools.push(CallPiece { index, pos: i, id, name, args, extra });
        }
    }
    Ok(d)
}

fn tools_json(tools: &[ToolSpec]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema } }))
        .collect()
}

fn messages_json(req: &ChatRequest) -> Vec<Value> {
    // Stable text first, then the rarely-changing memory part: servers that
    // cache prompt prefixes (OpenAI does automatically) can reuse it.
    let mut system = req.system_stable.clone();
    if !req.system_memory.is_empty() {
        system.push_str("\n\n");
        system.push_str(&req.system_memory);
    }
    let mut out = vec![json!({ "role": "system", "content": system })];
    for m in &req.messages {
        match m.role {
            Role::User => push_user(&mut out, m),
            Role::Assistant if m.calls.is_empty() => out.push(json!({ "role": "assistant", "content": m.content })),
            Role::Assistant => {
                let calls: Vec<Value> = m
                    .calls
                    .iter()
                    .map(|c| {
                        let args = match &c.input {
                            Ok(v) => v.to_string(),
                            Err(raw) => raw.clone(),
                        };
                        let mut call = json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": args } });
                        // Send back what the provider attached (Gemini 3 rejects calls without their thought_signature).
                        if let Some(extra) = m.raw.as_ref().and_then(|r| r.pointer(&format!("/tool_extras/{}", c.id))) {
                            call["extra_content"] = extra.clone();
                        }
                        call
                    })
                    .collect();
                let content = if m.content.is_empty() { Value::Null } else { json!(m.content) };
                out.push(json!({ "role": "assistant", "content": content, "tool_calls": calls }));
            }
        }
    }
    out
}

/// Tool results go back as "tool" messages. Those can't hold images, so a
/// screenshot follows as a user message right after them.
fn push_user(out: &mut Vec<Value>, m: &Msg) {
    let mut images = Vec::new();
    for r in &m.results {
        let text = if r.is_error { format!("ERROR: {}", r.text) } else { r.text.clone() };
        out.push(json!({ "role": "tool", "tool_call_id": r.call_id, "content": text }));
        if let Some(img) = &r.image {
            images.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", img.media_type, img.base64) } }));
        }
    }
    if !images.is_empty() {
        let mut parts = vec![json!({ "type": "text", "text": "Screenshot from the tool call above:" })];
        parts.extend(images);
        out.push(json!({ "role": "user", "content": parts }));
    }
    if !m.images.is_empty() {
        // Attached pictures go with the text as content parts.
        let mut parts = vec![json!({ "type": "text", "text": m.content })];
        for img in &m.images {
            parts.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", img.media_type, img.base64) } }));
        }
        out.push(json!({ "role": "user", "content": parts }));
    } else if !m.content.is_empty() || m.results.is_empty() {
        out.push(json!({ "role": "user", "content": m.content }));
    }
}

/// Collects streamed tool-call pieces by index.
#[derive(Default)]
struct CallBuilder {
    calls: Vec<(String, String, String, Option<Value>)>, // id, name, arguments, extra
}

impl CallBuilder {
    fn push(&mut self, p: CallPiece) {
        // Which call this piece belongs to: its index; else its id (a new id = a
        // new call); else the call being built.
        let index = match (p.index, &p.id) {
            (Some(i), _) => i,
            (None, Some(id)) => self.calls.iter().position(|c| &c.0 == id).unwrap_or(self.calls.len()),
            (None, None) => self.calls.len().saturating_sub(1).max(p.pos.min(self.calls.len())),
        };
        while self.calls.len() <= index {
            self.calls.push(Default::default());
        }
        let (id, name, args, extra) = (p.id, p.name, p.args.as_str(), p.extra);
        let c = &mut self.calls[index];
        if extra.is_some() {
            c.3 = extra;
        }
        if let Some(id) = id {
            c.0 = id;
        }
        if let Some(name) = name {
            // OpenAI sends the name once; some servers repeat the whole name
            // (or the name so far) in later pieces: "remember" + "remember"
            // must stay "remember".
            if c.1.is_empty() || name.starts_with(c.1.as_str()) {
                c.1 = name;
            } else if !c.1.ends_with(name.as_str()) {
                c.1.push_str(&name);
            }
        }
        c.2.push_str(args);
    }

    /// The calls, plus what to replay with them ({"tool_extras": {id: extra}}).
    fn finish(self) -> (Vec<ToolCall>, Option<Value>) {
        let mut extras = serde_json::Map::new();
        let calls = self
            .calls
            .into_iter()
            .enumerate()
            .filter(|(_, c)| !c.1.is_empty())
            .map(|(i, (id, name, args, extra))| {
                let id = if id.is_empty() { format!("call_{i}") } else { id };
                if let Some(e) = extra {
                    extras.insert(id.clone(), e);
                }
                let raw = if args.trim().is_empty() { "{}".to_string() } else { args };
                ToolCall { id, name, input: serde_json::from_str::<Value>(&raw).map_err(|_| raw) }
            })
            .collect();
        let raw = (!extras.is_empty()).then(|| json!({ "tool_extras": extras }));
        (calls, raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BodyOpts {
    /// Send max_completion_tokens instead of max_tokens.
    completion_tokens: bool,
    stream_options: bool,
    /// Ollama: no thinking (reasoning_effort "none") and a smaller reply cap.
    /// Small thinking models spent the whole reply budget thinking and never
    /// answered (qwen3.5:2b, 17/11).
    ollama: bool,
}

fn is_openai(base_url: &str) -> bool {
    base_url.contains("api.openai.com")
}

fn request_body(model: &str, req: &ChatRequest, o: BodyOpts) -> Value {
    let mut body = json!({ "model": model, "messages": messages_json(req), "stream": true });
    let max = if o.ollama { req.max_tokens.min(super::ollama::MAX_REPLY_TOKENS) } else { req.max_tokens };
    body[if o.completion_tokens { "max_completion_tokens" } else { "max_tokens" }] = json!(max);
    if o.ollama {
        body["reasoning_effort"] = json!("none");
    }
    if o.stream_options {
        // Ask for token counts in the last chunk.
        body["stream_options"] = json!({ "include_usage": true });
    }
    if !req.tools.is_empty() {
        body["tools"] = json!(tools_json(&req.tools));
    }
    body
}

/// A 400 that names a field this server rejects: the options to retry with,
/// or None. Each switch happens at most once, so this always ends.
fn retry_without(status: u16, body: &str, o: BodyOpts) -> Option<BodyOpts> {
    if status != 400 {
        return None;
    }
    let lower = body.to_lowercase();
    let rejected = ["unsupported", "not supported", "unrecognized", "unknown", "invalid"].iter().any(|w| lower.contains(w));
    if !o.completion_tokens && lower.contains("max_tokens") && lower.contains("max_completion_tokens") {
        return Some(BodyOpts { completion_tokens: true, ..o });
    }
    if o.stream_options && lower.contains("stream_options") && rejected {
        return Some(BodyOpts { stream_options: false, ..o });
    }
    // e.g. an older Ollama or a model that can't take "none".
    if o.ollama && (lower.contains("reasoning") || lower.contains("think")) {
        return Some(BodyOpts { ollama: false, ..o });
    }
    None
}

#[async_trait::async_trait]
impl Provider for OpenAiCompat {
    async fn chat(
        &self,
        req: ChatRequest,
        on_chunk: &(dyn Fn(String) + Send + Sync),
    ) -> anyhow::Result<ChatReply> {
        // OpenAI itself wants max_completion_tokens (newer GPT models reject
        // max_tokens); other servers take max_tokens. If a server rejects either
        // that or stream_options, send once more the way it accepts.
        let mut body_opts = BodyOpts {
            completion_tokens: is_openai(&self.base_url),
            stream_options: true,
            ollama: super::ollama::is_ollama(&self.base_url),
        };
        let first_limit = super::wait::first_limit_for(&self.base_url);
        let chunk_limit = super::wait::chunk_limit_for(&self.base_url);
        let mut tries = 0;
        let resp = loop {
            let body = request_body(&self.model, &req, body_opts);
            let mut http = self.http.post(endpoint(&self.base_url, "chat/completions")).json(&body);
            if let Some(key) = self.api_key.as_deref().filter(|k| !k.is_empty()) {
                http = http.bearer_auth(key);
            }
            let sent = match super::wait::within(first_limit, http.send()).await {
                Ok(Ok(r)) => Ok(r),
                Ok(Err(e)) => Err(from_transport(&e, &self.base_url)),
                Err(e) => Err(e),
            };
            let resp = match sent {
                Ok(r) => r,
                Err(err) => {
                    if let Some(pause) = super::wait::retry_pause_transient(&err, tries) {
                        eprintln!("AI transport: {err}; sending again in {pause:?}");
                        tries += 1;
                        tokio::time::sleep(pause).await;
                        continue;
                    }
                    return Err(err.into());
                }
            };
            let status = resp.status();
            if status.is_success() {
                break resp;
            }
            let wait_header = super::wait::retry_after(resp.headers());
            let text = resp.text().await.unwrap_or_default();
            let err = from_status(status.as_u16(), &text, &self.model).with_retry_after(wait_header);
            if let Some(pause) = super::wait::retry_pause(status.as_u16(), &err, tries) {
                eprintln!("AI server: {err}; sending again in {pause:?}");
                tries += 1;
                tokio::time::sleep(pause).await;
                continue;
            }
            match retry_without(status.as_u16(), &text, body_opts) {
                Some(next) => body_opts = next,
                None => return Err(err.into()),
            }
        };

        let limits = usage::from_headers(resp.headers());
        let mut parser = SseParser::default();
        let mut stream = resp.bytes_stream();
        let mut full = String::new();
        let mut calls = CallBuilder::default();
        let mut truncated = false;
        let mut used = Usage::default();
        let mut handle = |d: Delta| {
            if let Some(u) = d.usage {
                used = u;
            }
            if let Some(text) = d.text {
                full.push_str(&text);
                on_chunk(text);
            }
            for p in d.tools {
                calls.push(p);
            }
            if d.finish.as_deref() == Some("length") {
                truncated = true;
            }
        };
        'outer: while let Some(bytes) = super::wait::within(chunk_limit, stream.next()).await? {
            let bytes = bytes.map_err(|e| from_transport(&e, &self.base_url))?;
            for ev in parser.push(&bytes) {
                if ev.data.trim() == "[DONE]" {
                    break 'outer;
                }
                handle(parse_chunk(&ev.data, &self.model)?);
            }
        }
        if let Some(ev) = parser.finish() {
            if ev.data.trim() != "[DONE]" {
                handle(parse_chunk(&ev.data, &self.model)?);
            }
        }
        let (calls, raw) = calls.finish();
        Ok(ChatReply { text: full, calls, raw, truncated, usage: used, limits, startup_ms: None })
    }
}

/// Model ids from `GET {base}/models` (used to fill the settings picker).
pub async fn list_models(
    http: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
) -> Result<Vec<String>, BrainError> {
    let mut req = http.get(endpoint(base_url, "models"));
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    let resp = req.send().await.map_err(|e| from_transport(&e, base_url))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(from_status(status.as_u16(), &text, ""));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| BrainError::Other(e.to_string()))?;
    Ok(model_ids(&v))
}

/// Ids from a models list, sorted. Gemini may name them "models/gemini-…",
/// but chat requests take the bare id.
pub fn model_ids(v: &Value) -> Vec<String> {
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str))
                .map(|id| id.strip_prefix("models/").unwrap_or(id).to_string())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{ImageData, ToolResult};

    #[test]
    fn model_ids_are_bare_sorted_and_unique() {
        let v = serde_json::json!({ "data": [
            { "id": "models/gemini-b" }, { "id": "gemini-a" }, { "id": "gemini-b" },
            { "id": "nousresearch/hermes-4-70b" }, { "object": "model" }
        ]});
        assert_eq!(model_ids(&v), ["gemini-a", "gemini-b", "nousresearch/hermes-4-70b"]);
        assert!(model_ids(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn reads_deltas_and_errors() {
        let d = r#"{"choices":[{"delta":{"content":"Hi"}}]}"#;
        assert_eq!(parse_chunk(d, "m").unwrap().text, Some("Hi".into()));
        let role_only = r#"{"choices":[{"delta":{"role":"assistant"}}]}"#;
        assert_eq!(parse_chunk(role_only, "m").unwrap(), Delta::default());
        let err = r#"{"error":{"message":"quota","code":"insufficient_quota"}}"#;
        assert_eq!(parse_chunk(err, "m"), Err(BrainError::Quota("credit|m|quota".into())));
        let rate = r#"{"error":{"message":"Rate limit reached. Please try again in 2s.","code":"rate_limit_exceeded"}}"#;
        assert_eq!(parse_chunk(rate, "m"), Err(BrainError::RateLimited(2)));
        let routed = r#"{"error":{"code":402,"message":"Insufficient credits"}}"#;
        assert_eq!(parse_chunk(routed, "m"), Err(BrainError::Quota("credit|m|Insufficient credits".into())));
    }

    #[test]
    fn assembles_streamed_tool_calls() {
        let mut b = CallBuilder::default();
        for data in [
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"open_website","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"url\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"https://youtube.com\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"c2","function":{"name":"get_time","arguments":{}}}]},"finish_reason":"tool_calls"}]}"#,
        ] {
            for p in parse_chunk(data, "m").unwrap().tools {
                b.push(p);
            }
        }
        let (calls, raw) = b.finish();
        assert!(raw.is_none(), "nothing to replay for plain OpenAI calls");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "open_website");
        assert_eq!(calls[0].input.as_ref().unwrap()["url"], "https://youtube.com");
        assert_eq!(calls[1].id, "c2");
        assert_eq!(calls[1].input.as_ref().unwrap(), &json!({}));
    }

    #[test]
    fn a_name_sent_again_is_not_doubled() {
        // Seen in the app log: "rememberremember → failed".
        let mut b = CallBuilder::default();
        for data in [
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"remember","arguments":"{\"fact\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"remember","arguments":"\"User's name is B\"}"}}]}}]}"#,
            // A server that streams the name in pieces still works.
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"c2","function":{"name":"save_","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"name":"note","arguments":"{}"}}]}}]}"#,
        ] {
            for p in parse_chunk(data, "m").unwrap().tools {
                b.push(p);
            }
        }
        let (calls, _) = b.finish();
        assert_eq!(calls[0].name, "remember");
        assert_eq!(calls[0].input.as_ref().unwrap()["fact"], "User's name is B");
        assert_eq!(calls[1].name, "save_note");
    }

    #[test]
    fn openai_gets_max_completion_tokens_others_max_tokens() {
        let req = ChatRequest { system_stable: "S".into(), system_memory: String::new(), messages: vec![Msg::new(Role::User, "hi")], max_tokens: 900, tools: Vec::new() };
        let openai = request_body("gpt-x", &req, BodyOpts { completion_tokens: is_openai("https://api.openai.com/v1"), stream_options: true, ollama: false });
        assert_eq!(openai["max_completion_tokens"], 900);
        assert!(openai.get("max_tokens").is_none() && openai.get("reasoning_effort").is_none());
        assert_eq!(openai["stream_options"]["include_usage"], true);
        let local = request_body("qwen3", &req, BodyOpts { completion_tokens: is_openai("http://localhost:11434/v1"), stream_options: false, ollama: false });
        assert_eq!(local["max_tokens"], 900);
        assert!(local.get("stream_options").is_none() && local.get("tools").is_none());
    }

    #[test]
    fn ollama_gets_no_thinking_and_a_smaller_reply_cap() {
        let mut req = ChatRequest { system_stable: "S".into(), system_memory: String::new(), messages: vec![Msg::new(Role::User, "hi")], max_tokens: 4000, tools: Vec::new() };
        let o = BodyOpts { completion_tokens: false, stream_options: true, ollama: true };
        let body = request_body("qwen3.5:2b", &req, o);
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["max_tokens"], crate::brain::ollama::MAX_REPLY_TOKENS);
        req.max_tokens = 200;
        assert_eq!(request_body("qwen3.5:2b", &req, o)["max_tokens"], 200);
        // A server that rejects it: retried once without, then no loop.
        let e = r#"{"error":{"message":"invalid reasoning_effort value"}}"#;
        let next = retry_without(400, e, o).unwrap();
        assert!(!next.ollama && next.stream_options);
        assert_eq!(retry_without(400, e, next), None);
    }

    #[test]
    fn rejected_fields_are_retried_once_each() {
        let start = BodyOpts { completion_tokens: false, stream_options: true, ollama: false };
        // OpenAI's wording for newer models.
        let e = r#"{"error":{"message":"Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead.","type":"invalid_request_error"}}"#;
        let next = retry_without(400, e, start).unwrap();
        assert!(next.completion_tokens && next.stream_options);
        assert_eq!(retry_without(400, e, next), None, "no loop");
        let e = r#"{"error":{"message":"Unrecognized request argument supplied: stream_options"}}"#;
        assert_eq!(retry_without(400, e, start).unwrap(), BodyOpts { completion_tokens: false, stream_options: false, ollama: false });
        assert_eq!(retry_without(401, e, start), None);
        assert_eq!(retry_without(400, r#"{"error":{"message":"bad model"}}"#, start), None);
    }

    /// Gemini 3: whole calls with an id but no index, each with a
    /// thought_signature that must come back on the next turn.
    #[test]
    fn gemini_calls_keep_their_signature_and_stay_apart() {
        let mut b = CallBuilder::default();
        for data in [
            r#"{"choices":[{"delta":{"role":"assistant","tool_calls":[{"extra_content":{"google":{"thought_signature":"SIG1"}},"function":{"arguments":"{\"url\":\"https://www.youtube.com\"}","name":"open_website"},"id":"call_a","type":"function"}]},"index":0}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"extra_content":{"google":{"thought_signature":"SIG2"}},"function":{"arguments":"{}","name":"get_time"},"id":"call_b","type":"function"}]},"index":0}]}"#,
        ] {
            for p in parse_chunk(data, "m").unwrap().tools {
                b.push(p);
            }
        }
        let (calls, raw) = b.finish();
        assert_eq!(calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["open_website", "get_time"], "two calls, not one merged");
        let raw = raw.expect("signatures kept");
        assert_eq!(raw["tool_extras"]["call_a"]["google"]["thought_signature"], "SIG1");

        // Replayed on the assistant turn of the next request.
        let mut asst = Msg::new(Role::Assistant, "");
        asst.calls = calls;
        asst.raw = Some(raw);
        let req = ChatRequest { system_stable: "S".into(), system_memory: String::new(), messages: vec![Msg::new(Role::User, "hi"), asst], max_tokens: 10, tools: Vec::new() };
        let m = messages_json(&req);
        assert_eq!(m[2]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "SIG1");
        assert_eq!(m[2]["tool_calls"][1]["extra_content"]["google"]["thought_signature"], "SIG2");
    }

    #[test]
    fn tool_turns_serialize_for_chat_completions() {
        let mut asst = Msg::new(Role::Assistant, "");
        asst.calls.push(ToolCall { id: "c1".into(), name: "screenshot".into(), input: Ok(json!({})) });
        let mut res = Msg::new(Role::User, "");
        res.results.push(ToolResult {
            call_id: "c1".into(),
            text: "1280x720".into(),
            image: Some(ImageData { media_type: "image/jpeg".into(), base64: "AAA".into() }),
            is_error: false,
        });
        let req = ChatRequest {
            system_stable: "S".into(),
            system_memory: String::new(),
            messages: vec![Msg::new(Role::User, "look"), asst, res],
            max_tokens: 10,
            tools: Vec::new(),
        };
        let m = messages_json(&req);
        assert_eq!(m[2]["tool_calls"][0]["function"]["arguments"], "{}");
        assert!(m[2]["content"].is_null());
        assert_eq!(m[3]["role"], "tool");
        assert_eq!(m[3]["tool_call_id"], "c1");
        assert_eq!(m[4]["content"][1]["image_url"]["url"], "data:image/jpeg;base64,AAA");
        assert_eq!(m.len(), 5, "no empty user message after results");
    }

    #[test]
    fn joins_endpoint_paths() {
        assert_eq!(endpoint("http://localhost:11434/v1/", "models"), "http://localhost:11434/v1/models");
    }
}
