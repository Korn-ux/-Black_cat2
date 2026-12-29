//! Gemini model list. Its OpenAI-compatible `/models` lists every model,
//! including ones that can't chat (Live models that only speak WebSocket,
//! embeddings, image/video/speech generators). The native list says what
//! each model supports, so only `generateContent` models are offered.

use super::errors::{from_status, from_transport, BrainError};
use serde_json::Value;

const NATIVE_MODELS: &str = "https://generativelanguage.googleapis.com/v1beta/models";

pub fn is_gemini(base_url: &str) -> bool {
    base_url.contains("generativelanguage.googleapis.com")
}

/// Chat models from one page of the native list, without "models/".
pub fn chat_models(page: &Value) -> Vec<String> {
    page.get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| {
            m.get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|ms| ms.iter().any(|x| x.as_str() == Some("generateContent")))
        })
        .filter_map(|m| m.get("name").and_then(Value::as_str))
        .map(|n| n.strip_prefix("models/").unwrap_or(n).to_string())
        .filter(|n| looks_like_chat(n))
        .collect()
}

/// Name check, also used when the native list can't be read.
pub fn looks_like_chat(id: &str) -> bool {
    let id = id.to_lowercase();
    !["live", "embedding", "imagen", "veo", "-tts", "aqa", "image-generation", "native-audio"].iter().any(|w| id.contains(w))
}

pub async fn list_models(http: &reqwest::Client, key: &str) -> Result<Vec<String>, BrainError> {
    let mut out = Vec::new();
    let mut token = String::new();
    for _ in 0..5 {
        let mut params = vec![("pageSize", "1000")];
        if !token.is_empty() {
            params.push(("pageToken", token.as_str()));
        }
        let url = reqwest::Url::parse_with_params(NATIVE_MODELS, &params).map_err(|e| BrainError::Other(e.to_string()))?;
        let resp = http.get(url).header("x-goog-api-key", key).send().await.map_err(|e| from_transport(&e, NATIVE_MODELS))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(from_status(status.as_u16(), &text, ""));
        }
        let page: Value = serde_json::from_str(&text).map_err(|e| BrainError::Other(e.to_string()))?;
        out.extend(chat_models(&page));
        match page.get("nextPageToken").and_then(Value::as_str) {
            Some(t) if !t.is_empty() => token = t.to_string(),
            _ => break,
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_chat_models_are_offered() {
        let page = json!({ "models": [
            { "name": "models/gemini-4-hydrogen", "supportedGenerationMethods": ["generateContent", "countTokens"] },
            { "name": "models/gemini-3.8-live-extended-thinking", "supportedGenerationMethods": ["bidiGenerateContent"] },
            { "name": "models/gemini-3.8-live-preview", "supportedGenerationMethods": ["generateContent", "bidiGenerateContent"] },
            { "name": "models/gemini-embedding-2", "supportedGenerationMethods": ["embedContent"] },
            { "name": "models/imagen-5", "supportedGenerationMethods": ["predict"] },
            { "name": "models/gemini-3.8-flash", "supportedGenerationMethods": ["generateContent"] }
        ]});
        assert_eq!(chat_models(&page), ["gemini-4-hydrogen", "gemini-3.8-flash"]);
        assert!(chat_models(&json!({})).is_empty());
    }

    #[test]
    fn names_that_cannot_chat() {
        for bad in ["gemini-3.8-live-extended-thinking", "gemini-embedding-001", "gemini-2.5-flash-preview-tts", "veo-3", "imagen-4"] {
            assert!(!looks_like_chat(bad), "{bad}");
        }
        assert!(looks_like_chat("gemini-3.8-flash"));
        assert!(looks_like_chat("gemini-4-hydrogen"));
    }
}
