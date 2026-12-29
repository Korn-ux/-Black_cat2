//! Turning HTTP/network failures into a few kinds the UI can explain in plain words.

use serde::Serialize;

#[derive(thiserror::Error, Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum BrainError {
    #[error("no provider configured")]
    NotConfigured,
    #[error("API key missing")]
    MissingKey,
    #[error("API key rejected")]
    BadKey,
    /// Out of money, or a daily cap used up. Detail: "kind|model|message",
    /// kind = credit (top up), daily (wait for tomorrow or switch model) or
    /// unknown; message = the provider's own words (see `quota.rs`).
    #[error("out of credits / quota ({0})")]
    Quota(String),
    /// Too many requests or tokens for now. Detail: seconds the provider says
    /// to wait (0 when it didn't say).
    #[error("rate limited (wait {0} s)")]
    RateLimited(u64),
    /// The provider doesn't serve this country (OpenAI's
    /// unsupported_country_region_territory).
    #[error("not available in this region")]
    RegionBlocked,
    #[error("no internet connection")]
    Offline,
    /// A local server (Ollama, LM Studio) isn't running. Detail: its name.
    #[error("{0} is not running")]
    LocalServerDown(String),
    #[error("model not found: {0}")]
    ModelNotFound(String),
    /// The model exists but can't do plain chat (e.g. Gemini Live models that
    /// only speak WebSocket, embedding or image models). Detail: its name.
    #[error("model {0} can't be used for chat")]
    ModelCantChat(String),
    /// The provider retired the model (for new users at least). Detail:
    /// "old|suggested" — the suggestion is empty when none was given.
    #[error("model retired: {0}")]
    ModelRetired(String),
    /// The provider answered 5xx (or an overloaded/server error mid-stream).
    /// Detail: the HTTP status ("503") or the stream error kind.
    #[error("provider is overloaded ({0})")]
    ServerBusy(String),
    /// No answer (or a silent stream) for this many seconds.
    #[error("no answer for {0} s")]
    Timeout(u64),
    #[error("the model declined to answer")]
    Refused,
    /// The model can't take tool definitions (many small local models).
    #[error("this model does not support tools")]
    ToolsUnsupported,
    /// The model can't look at pictures.
    #[error("this model cannot see images")]
    ImagesUnsupported,
    /// A monthly-plan CLI failed. Detail: "kind|cli|its words", kind =
    /// missing | login | limit | tool | failed (see agent_cli.rs).
    #[error("agent CLI: {0}")]
    AgentCli(String),
    #[error("{0}")]
    Other(String),
}

pub fn is_local(base_url: &str) -> bool {
    let host = base_url
        .split("://")
        .nth(1)
        .unwrap_or(base_url)
        .split(['/', ':'])
        .next()
        .unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]")
}

fn local_name(base_url: &str) -> String {
    if base_url.contains(":11434") {
        "Ollama".into()
    } else if base_url.contains(":1234") {
        "LM Studio".into()
    } else {
        "local server".into()
    }
}

/// A request that never got an HTTP response.
pub fn from_transport(err: &reqwest::Error, base_url: &str) -> BrainError {
    if err.is_connect() && is_local(base_url) {
        BrainError::LocalServerDown(local_name(base_url))
    } else if err.is_connect() || err.is_timeout() || err.is_request() {
        BrainError::Offline
    } else {
        BrainError::Other(err.to_string())
    }
}

/// An HTTP error response. `body` is the response text (JSON or not).
pub fn from_status(status: u16, body: &str, model: &str) -> BrainError {
    if let Some(e) = super::quota::classify(status, body, model) {
        eprintln!("AI server answered HTTP {status}: {}", short(body));
        return e;
    }
    let lower = body.to_lowercase();
    match status {
        400 | 404 | 422 if is_tools_unsupported(&lower) => BrainError::ToolsUnsupported,
        400 | 404 if is_not_for_chat(&lower) => BrainError::ModelCantChat(model.to_string()),
        400 | 404 | 410 if lower.contains("no longer available") || lower.contains("has been deprecated") || lower.contains("was retired") => {
            BrainError::ModelRetired(format!("{model}|{}", suggested_model(body).unwrap_or_default()))
        }
        400 | 422 if is_images_unsupported(&lower) => BrainError::ImagesUnsupported,
        401 | 403 => BrainError::BadKey,
        // Gemini answers a wrong or missing key with 400 ("Please pass a valid
        // API key" / "API key not valid").
        400 if lower.contains("valid api key") || lower.contains("api key not valid") || lower.contains("api_key_invalid") => BrainError::BadKey,
        404 => BrainError::ModelNotFound(model.to_string()),
        400 if lower.contains("model") && (lower.contains("not found") || lower.contains("does not exist")) => {
            BrainError::ModelNotFound(model.to_string())
        }
        500..=599 => {
            eprintln!("AI server answered HTTP {status}: {}", short(body));
            BrainError::ServerBusy(status.to_string())
        }
        _ => BrainError::Other(format!("HTTP {status}: {}", short(body))),
    }
}

fn is_images_unsupported(lower: &str) -> bool {
    (lower.contains("image") || lower.contains("vision") || lower.contains("multimodal"))
        && (lower.contains("not support") || lower.contains("unsupported") || lower.contains("does not accept"))
}

/// "…please … use models/gemini-3.8-flash …" → "gemini-3.8-flash".
fn suggested_model(body: &str) -> Option<String> {
    let i = body.find("use models/")? + "use models/".len();
    let name: String = body[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || "-._".contains(*c)).collect();
    let name = name.trim_end_matches('.').to_string();
    (!name.is_empty()).then_some(name)
}

fn is_not_for_chat(lower: &str) -> bool {
    lower.contains("bidigeneratecontent")
        || lower.contains("only supports real-time")
        || lower.contains("is not supported for generatecontent")
        || lower.contains("not supported for chat")
}

fn is_tools_unsupported(lower: &str) -> bool {
    lower.contains("does not support tools")
        || lower.contains("tools are not supported")
        || lower.contains("tool use is not supported")
        || lower.contains("does not support function")
}

/// An error event that arrived inside an otherwise successful stream.
pub fn from_stream_error(kind: &str, message: &str, model: &str) -> BrainError {
    match kind {
        "overloaded_error" | "api_error" | "server_error" => BrainError::ServerBusy(kind.to_string()),
        "rate_limit_error" | "rate_limit_exceeded" => {
            BrainError::RateLimited(super::quota::wait_in_message(message).unwrap_or(0))
        }
        "authentication_error" | "permission_error" | "invalid_api_key" => BrainError::BadKey,
        "not_found_error" | "model_not_found" => BrainError::ModelNotFound(model.to_string()),
        "insufficient_quota" | "billing_error" => BrainError::Quota(format!("credit|{model}|{}", short(message))),
        _ => BrainError::Other(short(message).to_string()),
    }
}

fn short(s: &str) -> &str {
    let end = s.char_indices().nth(300).map(|(i, _)| i).unwrap_or(s.len());
    &s[..end]
}

impl BrainError {
    /// Fill in the wait from a Retry-After header when the body didn't say.
    pub fn with_retry_after(self, secs: Option<u64>) -> Self {
        match (self, secs) {
            (BrainError::RateLimited(0), Some(s)) => BrainError::RateLimited(s),
            (e, _) => e,
        }
    }
}

/// Pull our error back out of an anyhow chain, or wrap whatever it is.
pub fn classify(err: &anyhow::Error) -> BrainError {
    err.downcast_ref::<BrainError>()
        .cloned()
        .unwrap_or_else(|| BrainError::Other(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map_to_plain_kinds() {
        assert_eq!(from_status(401, "", "m"), BrainError::BadKey);
        // Quota and rate-limit bodies in detail: quota.rs.
        assert_eq!(from_status(402, "", "m"), BrainError::Quota("credit|m|".into()));
        assert_eq!(
            from_status(429, r#"{"error":{"code":"insufficient_quota","message":"no money"}}"#, "m"),
            BrainError::Quota("credit|m|no money".into())
        );
        assert_eq!(from_status(429, "slow down", "m"), BrainError::RateLimited(0));
        assert_eq!(BrainError::RateLimited(0).with_retry_after(Some(5)), BrainError::RateLimited(5));
        assert_eq!(BrainError::RateLimited(9).with_retry_after(Some(5)), BrainError::RateLimited(9));
        assert_eq!(
            from_status(400, "Your credit balance is too low", "m"),
            BrainError::Quota("credit|m|Your credit balance is too low".into())
        );
        assert_eq!(
            from_status(404, r#"{"error":"model 'llama9' not found"}"#, "llama9"),
            BrainError::ModelNotFound("llama9".into())
        );
        assert_eq!(from_status(529, "overloaded", "m"), BrainError::ServerBusy("529".into()));
        assert_eq!(
            from_status(400, r#"[{"error":{"code":400,"message":"Please pass a valid API key","status":"INVALID_ARGUMENT"}}]"#, "m"),
            BrainError::BadKey
        );
        assert_eq!(from_status(400, r#"{"error":{"message":"API key not valid. Please pass a valid API key."}}"#, "m"), BrainError::BadKey);
        // The real reply for a retired Gemini model (seen with the user's key).
        assert_eq!(
            from_status(
                404,
                r#"[{"error":{"code":404,"message":"This model models/gemini-2.5-flash is no longer available to new users. Please update your code to use models/gemini-3.8-flash for the latest features and improvements.","status":"NOT_FOUND"}}]"#,
                "gemini-2.5-flash"
            ),
            BrainError::ModelRetired("gemini-2.5-flash|gemini-3.8-flash".into())
        );
        // The real reply for a Gemini Live model (reported by the user).
        assert_eq!(
            from_status(
                400,
                r#"[{"error":{"code":400,"message":"models/gemini-3.8-live-extended-thinking only supports real-time bidirectional streaming via WebSocket (bidiGenerateContent). Please use the Gemini Live API (bidiGenerateContent via WebSocket) instead of generateContent.","status":"INVALID_ARGUMENT"}}]"#,
                "gemini-3.8-live-extended-thinking"
            ),
            BrainError::ModelCantChat("gemini-3.8-live-extended-thinking".into())
        );
        assert_eq!(
            from_status(400, r#"{"error":{"message":"registry.ollama.ai/library/gemma3:4b does not support tools"}}"#, "m"),
            BrainError::ToolsUnsupported
        );
    }

    #[test]
    fn local_hosts_detected() {
        assert!(is_local("http://localhost:11434/v1"));
        assert!(is_local("http://127.0.0.1:1234/v1"));
        assert!(!is_local("https://api.openai.com/v1"));
        assert_eq!(local_name("http://localhost:11434/v1"), "Ollama");
    }
}
