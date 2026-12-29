//! Telling "the account is out of money" from "today's free quota is used up"
//! from "too many requests this minute". Providers word all three alike
//! (OpenAI and Gemini both say "You exceeded your current quota … billing"),
//! so this reads the structured fields first and the wording last.
//!
//! - OpenAI: `error.code` = `insufficient_quota` (no credit) or
//!   `rate_limit_exceeded` ("… on tokens per min (TPM) … Please try again in 1.2s").
//! - Anthropic: `error.type` = `rate_limit_error` (429), `billing_error` (402),
//!   or a 400 "Your credit balance is too low".
//! - Gemini: `status` = `RESOURCE_EXHAUSTED`, a QuotaFailure whose `quotaId`
//!   says PerMinute or PerDay, and a RetryInfo `retryDelay` ("37s").
//! - OpenRouter: 402 "Insufficient credits", 429 "free-models-per-day".

use super::errors::BrainError;
use super::usage::parse_duration;
use serde_json::Value;

/// The useful parts of an error body, whatever its shape.
#[derive(Default, Debug, PartialEq)]
pub struct Info {
    /// `error.code`, `error.type` and `error.status`, lowercased.
    pub codes: Vec<String>,
    pub message: String,
    /// Gemini's QuotaFailure ids, lowercased.
    pub quota_ids: Vec<String>,
    /// How long the provider says to wait, in whole seconds.
    pub retry_secs: Option<u64>,
}

pub fn parse(body: &str) -> Info {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    // Gemini's OpenAI-compatible endpoint wraps the error in an array.
    let v = v.as_array().and_then(|a| a.first()).cloned().unwrap_or(v);
    let err = v.get("error").cloned().unwrap_or(v);
    let text = |k: &str| match err.get(k) {
        Some(Value::String(s)) => Some(s.to_lowercase()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let codes = ["code", "type", "status"].iter().filter_map(|k| text(k)).filter(|s| !s.is_empty()).collect();
    let message = err
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| err.as_str())
        .unwrap_or(if err.is_null() { body } else { "" })
        .to_string();
    let details = err.get("details").and_then(Value::as_array).cloned().unwrap_or_default();
    let quota_ids = details
        .iter()
        .filter_map(|d| d.get("violations").and_then(Value::as_array))
        .flatten()
        .filter_map(|x| x.get("quotaId").and_then(Value::as_str))
        .map(str::to_lowercase)
        .collect();
    let retry_secs = details
        .iter()
        .find_map(|d| d.get("retryDelay").and_then(Value::as_str).and_then(parse_duration))
        .or_else(|| wait_in_message(&message));
    Info { codes, message, quota_ids, retry_secs }
}

/// "… Please try again in 1.234s." / "Please retry in 37.5s" → seconds.
pub fn wait_in_message(message: &str) -> Option<u64> {
    let lower = message.to_lowercase();
    let at = ["try again in ", "retry in ", "retry after "].iter().find_map(|k| lower.find(k).map(|i| i + k.len()))?;
    let token: String = lower[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    let token = token.trim_end_matches('.');
    parse_duration(token).or_else(|| {
        // "in 20 seconds"
        let n: u64 = token.parse().ok()?;
        lower[at + token.len()..].trim_start().starts_with("sec").then_some(n)
    })
}

const CREDIT_CODES: [&str; 6] =
    ["insufficient_quota", "billing_hard_limit_reached", "billing_not_active", "billing_error", "insufficient_credits", "payment_required"];
const CREDIT_WORDS: [&str; 7] = [
    "credit balance is too low",
    "insufficient credits",
    "insufficient balance",
    "insufficient_balance",
    "not enough credits",
    "add more credits",
    "payment required",
];
const DAILY_WORDS: [&str; 5] = ["perday", "per day", "(rpd)", "(tpd)", "free-models-per-day"];

/// Quota and rate-limit answers (402, 429, and the 400/403 ones that mean the
/// same). None: not one of those, let the caller decide.
pub fn classify(status: u16, body: &str, model: &str) -> Option<BrainError> {
    let i = parse(body);
    let lower = body.to_lowercase();
    let has_code = |list: &[&str]| i.codes.iter().any(|c| list.contains(&c.as_str()));
    let quota = |kind: &str| BrainError::Quota(detail(kind, model, &i.message));

    if has_code(&["unsupported_country_region_territory"]) || lower.contains("not supported in your region") {
        return Some(BrainError::RegionBlocked);
    }
    if has_code(&CREDIT_CODES) || CREDIT_WORDS.iter().any(|w| lower.contains(w)) {
        return matches!(status, 400 | 402 | 403 | 429).then(|| quota("credit"));
    }
    match status {
        402 => Some(quota("credit")),
        429 => {
            let ids = i.quota_ids.join(" ");
            let daily = DAILY_WORDS.iter().any(|w| ids.contains(w) || lower.contains(w));
            let per_minute = ids.contains("perminute") || lower.contains("per minute") || lower.contains("per min ");
            let rate_code = has_code(&["rate_limit_exceeded", "rate_limit_error", "tokens", "requests"]);
            if daily && !per_minute {
                Some(quota("daily"))
            } else if per_minute || rate_code || !(lower.contains("quota") || lower.contains("billing")) {
                Some(BrainError::RateLimited(i.retry_secs.unwrap_or(0)))
            } else {
                // Says "quota" but not which one: show the provider's own words.
                Some(quota("unknown"))
            }
        }
        _ => None,
    }
}

/// "kind|model|provider message" (the message last: it may hold '|').
fn detail(kind: &str, model: &str, message: &str) -> String {
    let one_line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = one_line.char_indices().nth(220).map_or(one_line.len(), |(i, _)| i);
    format!("{kind}|{model}|{}", &one_line[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(e: Option<BrainError>) -> String {
        match e {
            Some(BrainError::Quota(d)) => d.split('|').next().unwrap().to_string(),
            Some(BrainError::RateLimited(s)) => format!("rate {s}"),
            Some(BrainError::RegionBlocked) => "region".into(),
            other => format!("{other:?}"),
        }
    }

    fn gemini(quota_id: &str) -> String {
        format!(
            r#"[{{"error":{{"code":429,"message":"You exceeded your current quota, please check your plan and billing details.","status":"RESOURCE_EXHAUSTED","details":[{{"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[{{"quotaId":"{quota_id}"}}]}},{{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"37s"}}]}}}}]"#
        )
    }

    #[test]
    fn openai_no_credit_vs_rate_limit() {
        let no_credit = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details. For more information on this error, read the docs: https://platform.openai.com/docs/guides/error-codes/api-errors.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#;
        assert_eq!(kind(classify(429, no_credit, "gpt-5")), "credit");
        let tpm = r#"{"error":{"message":"Rate limit reached for gpt-5 in organization org-x on tokens per min (TPM): Limit 30000, Used 28000, Requested 6000. Please try again in 8.4s. Visit https://platform.openai.com/account/rate-limits to learn more.","type":"tokens","param":null,"code":"rate_limit_exceeded"}}"#;
        assert_eq!(kind(classify(429, tpm, "gpt-5")), "rate 9");
        let rpd = r#"{"error":{"message":"Rate limit reached for gpt-5 in organization org-x on requests per day (RPD): Limit 200, Used 200, Requested 1. Please try again in 7m12s.","type":"requests","code":"rate_limit_exceeded"}}"#;
        assert_eq!(kind(classify(429, rpd, "gpt-5")), "daily");
        let region = r#"{"error":{"code":"unsupported_country_region_territory","message":"Country, region, or territory not supported","type":"request_forbidden"}}"#;
        assert_eq!(kind(classify(403, region, "gpt-5")), "region");
    }

    #[test]
    fn anthropic_kinds() {
        let low = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits."}}"#;
        assert_eq!(kind(classify(400, low, "claude-opus-5-5")), "credit");
        let billing = r#"{"type":"error","error":{"type":"billing_error","message":"billing problem"}}"#;
        assert_eq!(kind(classify(402, billing, "m")), "credit");
        let rate = r#"{"type":"error","error":{"type":"rate_limit_error","message":"Number of request tokens has exceeded your per-minute rate limit"}}"#;
        assert_eq!(kind(classify(429, rate, "m")), "rate 0");
        assert_eq!(classify(400, r#"{"error":{"type":"invalid_request_error","message":"max_tokens too big"}}"#, "m"), None);
    }

    #[test]
    fn gemini_minute_vs_day() {
        assert_eq!(kind(classify(429, &gemini("GenerateRequestsPerMinutePerProjectPerModel-FreeTier"), "m")), "rate 37");
        assert_eq!(kind(classify(429, &gemini("GenerateContentInputTokensPerModelPerMinute-FreeTier"), "m")), "rate 37");
        assert_eq!(kind(classify(429, &gemini("GenerateRequestsPerDayPerProjectPerModel-FreeTier"), "m")), "daily");
        // No quota id at all: say what Google said instead of guessing.
        let bare = r#"{"error":{"code":429,"message":"You exceeded your current quota, please check your plan and billing details.","status":"RESOURCE_EXHAUSTED"}}"#;
        assert_eq!(kind(classify(429, bare, "m")), "unknown");
    }

    #[test]
    fn openrouter_and_plain() {
        assert_eq!(kind(classify(402, r#"{"error":{"code":402,"message":"Insufficient credits. Add more using https://openrouter.ai/settings/credits"}}"#, "m")), "credit");
        assert_eq!(kind(classify(429, r#"{"error":{"code":429,"message":"Rate limit exceeded: free-models-per-day."}}"#, "m")), "daily");
        assert_eq!(kind(classify(429, "slow down", "m")), "rate 0");
        assert_eq!(classify(404, "nope", "m"), None);
    }

    #[test]
    fn detail_keeps_model_and_message() {
        let e = classify(429, &gemini("GenerateRequestsPerDayPerProjectPerModel-FreeTier"), "gemini-3-flash-preview");
        assert_eq!(
            e,
            Some(BrainError::Quota(
                "daily|gemini-3-flash-preview|You exceeded your current quota, please check your plan and billing details.".into()
            ))
        );
    }

    #[test]
    fn waits_read_from_messages() {
        assert_eq!(wait_in_message("Please try again in 1.234s."), Some(2));
        assert_eq!(wait_in_message("Please try again in 20ms."), Some(1));
        assert_eq!(wait_in_message("Please retry in 1m2s"), Some(62));
        assert_eq!(wait_in_message("try again in 20 seconds"), Some(20));
        assert_eq!(wait_in_message("try again later"), None);
    }
}
