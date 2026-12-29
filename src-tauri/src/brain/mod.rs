//! The companion's "brain": one interface over several LLM providers.
//! API calls happen here in Rust so API keys never reach the web UI.

pub mod accounts;
pub mod agent_cli;
pub mod agents;
pub mod agy_acp;
pub mod agy_home;
pub mod cli_accounts;
pub mod attach;
pub mod anthropic;
pub mod caps;
pub mod chats;
pub mod chat_edit;
pub mod checkpoint;
pub mod cli_models;
pub mod cli_images;
pub mod commands;
pub mod compact;
pub mod errors;
pub mod evolution;
pub mod gemini;
pub mod filter;
pub mod memory;
pub mod mode;
pub mod memory_commands;
pub mod ollama;
pub mod openai;
pub mod patterns;
pub mod personality;
pub mod prompt;
pub mod quota;
pub mod reply_to;
pub mod secrets;
pub mod sse;
pub mod subscription;
pub mod timing;
pub mod turn;
pub mod usage;
pub mod video_win;
pub mod wait;
#[cfg(test)]
pub(crate) mod tests_e2e;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// One message. History (SQLite) only ever holds plain text; the tool fields
/// are used inside a single turn's tool loop.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Msg {
    pub role: Role,
    pub content: String,
    /// Assistant turn: the tools it asked for.
    #[serde(skip)]
    pub calls: Vec<ToolCall>,
    /// User turn: results for the previous assistant turn's calls.
    #[serde(skip)]
    pub results: Vec<ToolResult>,
    /// Assistant turn exactly as the provider sent it, replayed unchanged
    /// (Anthropic: thinking blocks with signatures must come back as-is).
    #[serde(skip)]
    pub raw: Option<Value>,
    /// User turn: pictures the user attached.
    #[serde(skip)]
    pub images: Vec<ImageData>,
}

impl Msg {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self { role, content: content.into(), calls: Vec::new(), results: Vec::new(), raw: None, images: Vec::new() }
    }
}

/// A tool the model may call, as JSON Schema.
#[derive(Clone, Debug, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Parsed arguments, or the raw text if it wasn't valid JSON.
    pub input: Result<Value, String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ImageData {
    pub media_type: String,
    pub base64: String,
}

#[derive(Clone, Debug)]
pub struct ToolResult {
    pub call_id: String,
    pub text: String,
    pub image: Option<ImageData>,
    pub is_error: bool,
}

/// What every provider receives. The system prompt is split so adapters can
/// cache the stable part: `system_stable` never changes between requests,
/// `system_memory` changes rarely (memories.md, conversation summary).
/// Per-request context (time, open apps) goes in the last user message.
#[derive(Clone, Debug)]
pub struct ChatRequest {
    pub system_stable: String,
    pub system_memory: String,
    pub messages: Vec<Msg>,
    pub max_tokens: u32,
    /// Tools offered this turn (empty = none). Kept in a fixed order so the
    /// cached prompt prefix stays the same between requests.
    pub tools: Vec<ToolSpec>,
}

#[derive(Clone, Debug, Default)]
pub struct ChatReply {
    /// The full raw text, before tags are stripped for display.
    pub text: String,
    /// Tools the model wants run before it continues.
    pub calls: Vec<ToolCall>,
    /// The assistant turn as sent by the provider (see `Msg::raw`).
    pub raw: Option<Value>,
    /// Output hit max_tokens: tool inputs may be cut off, don't run them.
    pub truncated: bool,
    /// Tokens this request used (zero when the server didn't say).
    pub usage: usage::Usage,
    /// Rate limits from the response headers, if the provider sends them.
    pub limits: Option<usage::RateLimits>,
    /// Plan CLIs: milliseconds from starting the process to its first output.
    pub startup_ms: Option<u64>,
}

/// Streamed text goes to `on_chunk`; the complete reply is returned.
/// (`Send + Sync` so the future can run on Tauri's async runtime.)
#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn chat(
        &self,
        req: ChatRequest,
        on_chunk: &(dyn Fn(String) + Send + Sync),
    ) -> anyhow::Result<ChatReply>;
}

/// Which provider to use. The API key is not here: it lives in the OS keychain.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    /// "anthropic", or an OpenAI-compatible preset: "openai", "ollama",
    /// "lmstudio", "openrouter", "nvidia", "gemini", "nous", "custom";
    /// or a monthly-plan CLI: "claude-cli", "gemini-cli", "codex-cli".
    pub provider: String,
    pub base_url: String,
    pub model: String,
    /// Tell the model which apps are open (names only, never window titles).
    #[serde(default = "yes")]
    pub share_apps: bool,
}

fn yes() -> bool {
    true
}

impl Settings {
    pub fn is_anthropic(&self) -> bool {
        self.provider == "anthropic"
    }
}

/// The adapter for the team's background jobs: plan CLIs wait longer for
/// output (long reports after much reading); API brains are the same.
pub fn make_team_provider(http: reqwest::Client, settings: &Settings, api_key: Option<String>) -> Box<dyn Provider> {
    match agent_cli::Kind::from_id(&settings.provider) {
        Some(kind) => Box::new(subscription::SubscriptionProvider::new(kind, settings.model.clone()).patient()),
        None => make_provider(http, settings, api_key),
    }
}

/// Build the adapter for these settings.
pub fn make_provider(
    http: reqwest::Client,
    settings: &Settings,
    api_key: Option<String>,
) -> Box<dyn Provider> {
    if let Some(kind) = agent_cli::Kind::from_id(&settings.provider) {
        return Box::new(subscription::SubscriptionProvider::new(kind, settings.model.clone()));
    }
    if settings.is_anthropic() {
        Box::new(anthropic::Anthropic {
            http,
            base_url: settings.base_url.clone(),
            model: settings.model.clone(),
            api_key: api_key.unwrap_or_default(),
        })
    } else {
        Box::new(openai::OpenAiCompat {
            http,
            base_url: settings.base_url.clone(),
            model: settings.model.clone(),
            api_key,
        })
    }
}
