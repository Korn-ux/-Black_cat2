//! Ollama-specific care. Its OpenAI-compatible endpoint can't set the context
//! size (docs.ollama.com/api/openai-compatibility), and when the prompt plus
//! the reply space don't fit, Ollama silently cuts the prompt: she loses her
//! personality and tools and answers nonsense. We can't fix that from here, so
//! we notice it (/api/ps reports the running context) and say how to fix it.

use serde_json::Value;

/// Reply space asked of Ollama. Ollama reserves it out of the context, so the
/// 4000 used for cloud models would leave a 4k context almost no prompt room.
pub const MAX_REPLY_TOKENS: u32 = 1024;

pub fn is_ollama(base_url: &str) -> bool {
    base_url.contains(":11434")
}

/// "http://localhost:11434/v1/" → "http://localhost:11434" (native API root).
pub fn native_base(base_url: &str) -> String {
    let b = base_url.trim_end_matches('/');
    b.strip_suffix("/v1").unwrap_or(b).to_string()
}

/// Context length of `model` from an /api/ps answer, if it's loaded.
pub fn context_from_ps(ps: &Value, model: &str) -> Option<u64> {
    let same = |m: &Value, key: &str| m.get(key).and_then(Value::as_str).is_some_and(|n| n == model || n == format!("{model}:latest"));
    ps.get("models")?
        .as_array()?
        .iter()
        .find(|m| same(m, "name") || same(m, "model"))?
        .get("context_length")?
        .as_u64()
}

pub async fn context_length(http: &reqwest::Client, base_url: &str, model: &str) -> Option<u64> {
    let url = format!("{}/api/ps", native_base(base_url));
    let resp = http.get(url).timeout(std::time::Duration::from_secs(3)).send().await.ok()?;
    context_from_ps(&resp.json::<Value>().await.ok()?, model)
}

/// The last request filled the whole context: the prompt was (most likely) cut.
pub fn prompt_was_cut(input: u64, output: u64, context: u64) -> bool {
    input > 0 && context > 0 && input + output + 32 >= context
}

pub fn cut_notice(context: u64) -> String {
    format!(
        "Ollama ໃຫ້ພື້ນທີ່ພຽງ {context} token, ຄຳສັ່ງຂອງ Black Cat ເລີຍຖືກຕັດ (ລາວອາດລືມບຸກຄະລິກ ແລະ ຕອບບໍ່ເປັນເລື່ອງ). \
         ແກ້: ເປີດແອັບ Ollama → Settings → Context length ຕັ້ງເປັນ 16k ຂຶ້ນໄປ ແລ້ວຖາມໃໝ່"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_base_strips_v1() {
        assert_eq!(native_base("http://localhost:11434/v1"), "http://localhost:11434");
        assert_eq!(native_base("http://localhost:11434/v1/"), "http://localhost:11434");
        assert_eq!(native_base("http://127.0.0.1:11434"), "http://127.0.0.1:11434");
        assert!(is_ollama("http://localhost:11434/v1"));
        assert!(!is_ollama("http://localhost:1234/v1"));
    }

    #[test]
    fn reads_context_of_the_loaded_model() {
        // Shape from Ollama 0.40 (seen 17/11 with qwen3.5:2b).
        let ps = json!({ "models": [
            { "name": "other:7b", "model": "other:7b", "context_length": 32768 },
            { "name": "qwen3.5:2b", "model": "qwen3.5:2b", "context_length": 4096 },
        ]});
        assert_eq!(context_from_ps(&ps, "qwen3.5:2b"), Some(4096));
        assert_eq!(context_from_ps(&json!({ "models": [{ "name": "llama3.2:latest", "context_length": 8192 }] }), "llama3.2"), Some(8192));
        assert_eq!(context_from_ps(&ps, "missing"), None);
        assert_eq!(context_from_ps(&json!({ "models": [] }), "qwen3.5:2b"), None);
    }

    #[test]
    fn spots_a_cut_prompt() {
        // Seen 17/11: 2050 in + 2046 out in a 4096 context, every turn.
        assert!(prompt_was_cut(2050, 2046, 4096));
        assert!(prompt_was_cut(4090, 2, 4096));
        assert!(!prompt_was_cut(3000, 200, 4096));
        assert!(!prompt_was_cut(0, 0, 4096)); // server didn't report usage
        assert!(!prompt_was_cut(2050, 2046, 0));
    }
}
