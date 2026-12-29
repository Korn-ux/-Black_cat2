//! Anthropic Messages API (`POST /v1/messages`, streamed), with prompt caching
//! and tool use. Raw HTTP because there is no official Anthropic SDK for Rust.

use super::errors::{from_status, from_stream_error, from_transport, BrainError};
use super::openai::endpoint;
use super::sse::SseParser;
use super::usage::{self, Usage};
use super::{ChatReply, ChatRequest, Msg, Provider, Role, ToolCall};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;

const API_VERSION: &str = "2026-10-21";
/// On a policy decline, the API retries on its default fallback model.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub struct Anthropic {
    pub http: reqwest::Client,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

fn message_json(m: &Msg) -> Value {
    match m.role {
        Role::Assistant => {
            // The turn exactly as received (thinking blocks + signatures included).
            if let Some(raw) = &m.raw {
                return json!({ "role": "assistant", "content": raw });
            }
            if m.calls.is_empty() {
                return json!({ "role": "assistant", "content": m.content });
            }
            let mut blocks = Vec::new();
            if !m.content.is_empty() {
                blocks.push(json!({ "type": "text", "text": m.content }));
            }
            for c in &m.calls {
                let input = c.input.clone().unwrap_or_else(|_| json!({}));
                blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input }));
            }
            json!({ "role": "assistant", "content": blocks })
        }
        Role::User if m.results.is_empty() && m.images.is_empty() => json!({ "role": "user", "content": m.content }),
        Role::User if m.results.is_empty() => {
            // Pictures first, then the text that asks about them.
            let mut blocks: Vec<Value> = m
                .images
                .iter()
                .map(|img| json!({ "type": "image", "source": { "type": "base64", "media_type": img.media_type, "data": img.base64 } }))
                .collect();
            blocks.push(json!({ "type": "text", "text": m.content }));
            json!({ "role": "user", "content": blocks })
        }
        Role::User => {
            // All results for one assistant turn go in a single user message.
            let mut blocks: Vec<Value> = m
                .results
                .iter()
                .map(|r| {
                    let mut content = vec![json!({ "type": "text", "text": r.text })];
                    if let Some(img) = &r.image {
                        content.push(json!({
                            "type": "image",
                            "source": { "type": "base64", "media_type": img.media_type, "data": img.base64 },
                        }));
                    }
                    json!({ "type": "tool_result", "tool_use_id": r.call_id, "content": content, "is_error": r.is_error })
                })
                .collect();
            if !m.content.is_empty() {
                blocks.push(json!({ "type": "text", "text": m.content }));
            }
            json!({ "role": "user", "content": blocks })
        }
    }
}

/// `output_config.effort` errors on Haiku 4.5, Sonnet 4.5 and older models.
fn takes_effort(model: &str) -> bool {
    !["claude-3", "haiku-4", "sonnet-4-5", "sonnet-4-0", "opus-4-0", "opus-4-1"].iter().any(|old| model.contains(old))
}

/// Server-side refusal fallbacks exist on the Fable / Mythos 5 family,
/// Claude Opus 5 / 5.5 and Claude Sonnet 5.5 (not Haiku, not older models).
fn takes_fallbacks(model: &str) -> bool {
    ["claude-fable-5", "claude-mythos-5", "claude-opus-5", "claude-sonnet-5-5"].iter().any(|m| model.starts_with(m))
}

fn request_body(model: &str, req: &ChatRequest) -> Value {
    // Cache breakpoints after the stable block and after the memory block, so
    // the unchanging prefix is reused even when memories/summary change.
    // Tools render before the system prompt, so they're inside the cached prefix.
    let mut system = vec![json!({
        "type": "text",
        "text": req.system_stable,
        "cache_control": { "type": "ephemeral" },
    })];
    if !req.system_memory.is_empty() {
        system.push(json!({
            "type": "text",
            "text": req.system_memory,
            "cache_control": { "type": "ephemeral" },
        }));
    }
    let messages: Vec<Value> = req.messages.iter().map(message_json).collect();
    let mut body = json!({
        "model": model,
        "max_tokens": req.max_tokens,
        "stream": true,
        "system": system,
        "messages": messages,
    });
    if takes_effort(model) {
        // Chat replies are short: low effort keeps them quick and cheap. Work
        // with tools (several steps on the computer) gets medium.
        body["output_config"] = json!({ "effort": if req.tools.is_empty() { "low" } else { "medium" } });
    }
    if takes_fallbacks(model) {
        // On a policy decline, the API re-runs the request on a fallback model.
        body["fallbacks"] = json!("default");
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.schema,
                    // Inputs stream as generated; we parse strictly and
                    // validate before running anything.
                    "eager_input_streaming": true,
                })
            })
            .collect();
    }
    body
}

/// Rebuilds the assistant turn's content blocks from stream events.
#[derive(Default)]
struct Turn {
    blocks: Vec<Value>,
    partial_json: HashMap<usize, String>,
    bad_input: HashMap<usize, String>,
    refused: bool,
    truncated: bool,
    done: bool,
    usage: Usage,
}

impl Turn {
    /// Handle one event; returns visible text to stream to the UI.
    fn apply(&mut self, data: &str, model: &str) -> Result<Option<String>, BrainError> {
        let v: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        let index = v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match v.get("type").and_then(Value::as_str) {
            Some("content_block_start") => {
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                }
                let block = v.get("content_block").cloned().unwrap_or(Value::Null);
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    self.partial_json.insert(index, String::new());
                }
                self.blocks[index] = block;
            }
            Some("content_block_delta") => {
                let delta = v.get("delta").cloned().unwrap_or(Value::Null);
                // Tolerate a delta whose block start we never saw.
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                }
                if self.blocks[index].is_null() {
                    self.blocks[index] = match delta.get("type").and_then(Value::as_str) {
                        Some("text_delta") => json!({ "type": "text", "text": "" }),
                        Some("thinking_delta") | Some("signature_delta") => json!({ "type": "thinking", "thinking": "", "signature": "" }),
                        _ => return Ok(None),
                    };
                }
                let block = &mut self.blocks[index];
                let s = |k: &str| delta.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        let t = s("text");
                        append(block, "text", &t);
                        return Ok(Some(t).filter(|t| !t.is_empty()));
                    }
                    Some("thinking_delta") => append(block, "thinking", &s("thinking")),
                    Some("signature_delta") => append(block, "signature", &s("signature")),
                    Some("input_json_delta") => {
                        self.partial_json.entry(index).or_default().push_str(&s("partial_json"));
                    }
                    _ => {}
                }
            }
            Some("content_block_stop") => {
                if let Some(raw) = self.partial_json.remove(&index) {
                    let raw = if raw.trim().is_empty() { "{}".to_string() } else { raw };
                    let input = match serde_json::from_str::<Value>(&raw) {
                        Ok(v) if v.is_object() => v,
                        _ => {
                            self.bad_input.insert(index, raw);
                            json!({})
                        }
                    };
                    if let Some(b) = self.blocks.get_mut(index) {
                        b["input"] = input;
                    }
                }
            }
            Some("message_start") => {
                let n = |p: &str| v.pointer(p).and_then(Value::as_u64).unwrap_or(0);
                self.usage = Usage {
                    input: n("/message/usage/input_tokens"),
                    output: n("/message/usage/output_tokens"),
                    cache_read: n("/message/usage/cache_read_input_tokens"),
                    cache_write: n("/message/usage/cache_creation_input_tokens"),
                };
            }
            Some("message_delta") => {
                // Output tokens so far (cumulative).
                if let Some(out) = v.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    self.usage.output = out;
                }
                match v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    Some("refusal") => self.refused = true,
                    Some("max_tokens") => self.truncated = true,
                    _ => {}
                }
            }
            Some("message_stop") => self.done = true,
            Some("error") => {
                let kind = v.pointer("/error/type").and_then(Value::as_str).unwrap_or("");
                let msg = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
                return Err(from_stream_error(kind, msg, model));
            }
            _ => {}
        }
        Ok(None)
    }

    fn finish(mut self, text: String) -> ChatReply {
        let mut calls = Vec::new();
        for (index, b) in self.blocks.iter().enumerate() {
            if b.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let field = |k: &str| b.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            let input = match self.bad_input.remove(&index) {
                Some(raw) => Err(raw),
                None => Ok(b.get("input").cloned().unwrap_or(json!({}))),
            };
            calls.push(ToolCall { id: field("id"), name: field("name"), input });
        }
        let blocks: Vec<Value> = self.blocks.into_iter().filter(|b| !b.is_null()).collect();
        ChatReply { text, calls, raw: Some(Value::Array(blocks)), truncated: self.truncated, usage: self.usage, limits: None, startup_ms: None }
    }
}

fn append(block: &mut Value, key: &str, more: &str) {
    if more.is_empty() {
        return;
    }
    let cur = block.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    block[key] = json!(cur + more);
}

#[async_trait::async_trait]
impl Provider for Anthropic {
    async fn chat(
        &self,
        req: ChatRequest,
        on_chunk: &(dyn Fn(String) + Send + Sync),
    ) -> anyhow::Result<ChatReply> {
        if self.api_key.is_empty() {
            return Err(BrainError::MissingKey.into());
        }
        let first_limit = super::wait::first_limit_for(&self.base_url);
        let chunk_limit = super::wait::chunk_limit_for(&self.base_url);
        let body = request_body(&self.model, &req);
        let mut tries = 0;
        let resp = loop {
            let send = self
                .http
                .post(endpoint(&self.base_url, "messages"))
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", API_VERSION)
                .header("anthropic-beta", FALLBACK_BETA)
                .json(&body)
                .send();
            let sent = match super::wait::within(first_limit, send).await {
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
            match super::wait::retry_pause(status.as_u16(), &err, tries) {
                Some(pause) => {
                    eprintln!("AI server: {err}; sending again in {pause:?}");
                    tries += 1;
                    tokio::time::sleep(pause).await;
                }
                None => return Err(err.into()),
            }
        };

        let limits = usage::from_headers(resp.headers());
        let mut parser = SseParser::default();
        let mut stream = resp.bytes_stream();
        let mut full = String::new();
        let mut turn = Turn::default();
        'outer: while let Some(bytes) = super::wait::within(chunk_limit, stream.next()).await? {
            let bytes = bytes.map_err(|e| from_transport(&e, &self.base_url))?;
            for ev in parser.push(&bytes) {
                if let Some(t) = turn.apply(&ev.data, &self.model)? {
                    full.push_str(&t);
                    on_chunk(t);
                }
                if turn.done {
                    break 'outer;
                }
            }
        }
        // The whole fallback chain declined: discard any partial text and
        // never run tools from a refused turn.
        if turn.refused {
            return Err(BrainError::Refused.into());
        }
        let mut reply = turn.finish(full);
        reply.limits = limits;
        Ok(reply)
    }
}

/// Model ids from `GET /v1/models`.
pub async fn list_models(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<String>, BrainError> {
    let resp = http
        .get(endpoint(base_url, "models?limit=100"))
        .header("x-api-key", api_key)
        .header("anthropic-version", API_VERSION)
        .send()
        .await
        .map_err(|e| from_transport(&e, base_url))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(from_status(status.as_u16(), &text, ""));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| BrainError::Other(e.to_string()))?;
    Ok(v.get("data")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{ImageData, ToolResult, ToolSpec};

    fn req(messages: Vec<Msg>) -> ChatRequest {
        ChatRequest {
            system_stable: "persona".into(),
            system_memory: "memories".into(),
            messages,
            max_tokens: 100,
            tools: vec![ToolSpec { name: "get_time".into(), description: "time".into(), schema: json!({"type":"object"}) }],
        }
    }

    #[test]
    fn body_caches_stable_prefix_and_sends_no_sampling_params() {
        let b = request_body("claude-opus-5-5", &req(vec![Msg::new(Role::User, "hi")]));
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(b["system"][1]["text"], "memories");
        assert_eq!(b["messages"][0]["role"], "user");
        assert_eq!(b["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(b["tools"][0]["eager_input_streaming"], true);
        assert!(b.get("temperature").is_none());
        assert!(b.get("tool_choice").is_none());
        // Current models reject an explicit thinking config other than adaptive: send none.
        assert!(b.get("thinking").is_none());
    }

    #[test]
    fn effort_and_fallbacks_only_where_the_model_takes_them() {
        let with_tools = req(vec![Msg::new(Role::User, "open youtube")]);
        let mut chat_only = req(vec![Msg::new(Role::User, "hi")]);
        chat_only.tools.clear();

        let b = request_body("claude-opus-5-5", &with_tools);
        assert_eq!(b["output_config"]["effort"], "medium", "tool work gets medium");
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(request_body("claude-opus-5-5", &chat_only)["output_config"]["effort"], "low");

        for m in ["claude-sonnet-5-5", "claude-fable-5-2", "claude-opus-5"] {
            assert_eq!(request_body(m, &with_tools)["fallbacks"], "default", "{m}");
        }
        for m in ["claude-haiku-5-5", "claude-sonnet-5", "claude-opus-4-8", "claude-haiku-4-5"] {
            assert!(request_body(m, &with_tools).get("fallbacks").is_none(), "{m}: no server-side fallback");
        }
        for m in ["claude-haiku-4-5", "claude-sonnet-4-5"] {
            assert!(request_body(m, &with_tools).get("output_config").is_none(), "{m}: effort errors");
        }
        assert!(request_body("claude-haiku-5-5", &with_tools).get("output_config").is_some());
    }

    fn run(events: &[&str]) -> (Turn, String) {
        let mut t = Turn::default();
        let mut text = String::new();
        for e in events {
            if let Some(s) = t.apply(e, "m").unwrap() {
                text.push_str(&s);
            }
        }
        (t, text)
    }

    #[test]
    fn rebuilds_thinking_text_and_tool_use_for_replay() {
        let (t, text) = run(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"SIG"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Opening "}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"open_website","input":{}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"url\": \"https://you"}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"tube.com\"}"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
            r#"{"type":"message_stop"}"#,
        ]);
        assert!(t.done);
        let reply = t.finish(text);
        assert_eq!(reply.text, "Opening ");
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].input.as_ref().unwrap()["url"], "https://youtube.com");
        let raw = reply.raw.unwrap();
        assert_eq!(raw[0]["signature"], "SIG");
        assert_eq!(raw[2]["input"]["url"], "https://youtube.com");
    }

    #[test]
    fn invalid_tool_json_is_reported_not_run() {
        let (t, text) = run(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"type_text","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"text\": \"hi"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
        ]);
        let reply = t.finish(text);
        assert!(reply.truncated);
        assert_eq!(reply.calls[0].input, Err("{\"text\": \"hi".to_string()));
    }

    #[test]
    fn tool_results_go_back_in_one_user_message() {
        let mut asst = Msg::new(Role::Assistant, "");
        asst.raw = Some(json!([{"type":"thinking","thinking":"","signature":"S"},{"type":"tool_use","id":"t1","name":"screenshot","input":{}}]));
        let mut res = Msg::new(Role::User, "");
        res.results.push(ToolResult {
            call_id: "t1".into(),
            text: "ok".into(),
            image: Some(ImageData { media_type: "image/jpeg".into(), base64: "AAA".into() }),
            is_error: false,
        });
        let b = request_body("m", &req(vec![Msg::new(Role::User, "look"), asst, res]));
        assert_eq!(b["messages"][1]["content"][0]["signature"], "S");
        let tr = &b["messages"][2]["content"][0];
        assert_eq!(tr["type"], "tool_result");
        assert_eq!(tr["tool_use_id"], "t1");
        assert_eq!(tr["content"][1]["source"]["data"], "AAA");
    }

    #[test]
    fn stream_errors_and_refusals() {
        let mut t = Turn::default();
        let err = r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(t.apply(err, "m"), Err(BrainError::ServerBusy("overloaded_error".into())));
        t.apply(r#"{"type":"message_delta","delta":{"stop_reason":"refusal"}}"#, "m").unwrap();
        assert!(t.refused);
        let think = r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"x"}}"#;
        assert_eq!(Turn::default().apply(think, "m"), Ok(None));
    }
}
