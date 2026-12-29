//! How much each model is used: tokens per reply (from the stream), the rate
//! limits the provider reports in response headers, and prices where known.

use serde::{Deserialize, Serialize};

/// Tokens one request used.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Usage {
    pub fn add(&mut self, o: &Usage) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
    }
    pub fn is_empty(&self) -> bool {
        self.input + self.output + self.cache_read + self.cache_write == 0
    }
}

/// One rate limit: how much is left in the current window and when it refills.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Limit {
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    /// Unix seconds when it resets.
    pub reset_at: Option<u64>,
}

impl Limit {
    fn is_empty(&self) -> bool {
        self.limit.is_none() && self.remaining.is_none() && self.reset_at.is_none()
    }
}

/// What the provider said about its limits on the latest reply.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RateLimits {
    pub requests: Limit,
    pub tokens: Limit,
    /// Unix seconds when this was read.
    pub seen_at: u64,
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Read rate-limit headers: Anthropic (`anthropic-ratelimit-*`, RFC 3339 reset)
/// and OpenAI-style (`x-ratelimit-*`, reset as a duration like "6m0s").
pub fn from_headers(h: &reqwest::header::HeaderMap) -> Option<RateLimits> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::trim).map(str::to_string);
    let num = |k: &str| get(k).and_then(|v| v.parse::<u64>().ok());
    let now = now_secs();
    let reset = |k: &str| {
        get(k).and_then(|v| {
            parse_rfc3339(&v).or_else(|| parse_duration(&v).map(|d| now + d)).or_else(|| v.parse::<u64>().ok().map(|s| {
                // Some servers send epoch seconds (or ms); others seconds from now.
                if s > 1_000_000_000_000 { s / 1000 } else if s > 1_000_000_000 { s } else { now + s }
            }))
        })
    };
    let pick = |pre: &[&str], what: &str| Limit {
        limit: pre.iter().find_map(|p| num(&format!("{p}{what}-limit")).or_else(|| num(&format!("{p}limit-{what}")))),
        remaining: pre.iter().find_map(|p| num(&format!("{p}{what}-remaining")).or_else(|| num(&format!("{p}remaining-{what}")))),
        reset_at: pre.iter().find_map(|p| reset(&format!("{p}{what}-reset")).or_else(|| reset(&format!("{p}reset-{what}")))),
    };
    let pre = ["anthropic-ratelimit-", "x-ratelimit-"];
    let r = RateLimits { requests: pick(&pre, "requests"), tokens: pick(&pre, "tokens"), seen_at: now };
    (!(r.requests.is_empty() && r.tokens.is_empty())).then_some(r)
}

/// "6m0s", "1s", "20ms", "1h2m3.5s" → whole seconds (rounded up).
pub fn parse_duration(s: &str) -> Option<u64> {
    let mut total = 0f64;
    let mut num = String::new();
    let mut chars = s.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let v: f64 = num.parse().ok()?;
        num.clear();
        let unit = match c {
            'h' => 3600.0,
            'm' if chars.peek() == Some(&'s') => {
                chars.next();
                0.001
            }
            'm' => 60.0,
            's' => 1.0,
            _ => return None,
        };
        total += v * unit;
        any = true;
    }
    if !num.is_empty() {
        return None;
    }
    any.then(|| total.ceil() as u64)
}

/// "2026-11-16T08:30:00Z" (or with an offset / fraction) → unix seconds.
pub fn parse_rfc3339(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let mut rest = &s[19..];
    if rest.starts_with('.') {
        rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    }
    let offset = match rest {
        "Z" | "z" => 0,
        o if o.len() == 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            sign * (o[1..3].parse::<i64>().ok()? * 3600 + o[4..6].parse::<i64>().ok()? * 60)
        }
        _ => return None,
    };
    // Days from civil (Howard Hinnant).
    let (y2, m2) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let t = days * 86_400 + h * 3600 + mi * 60 + se - offset;
    u64::try_from(t).ok()
}

/// USD per million tokens (input, output, cache read) for models whose price
/// is known; others show tokens only.
pub fn price(model: &str) -> Option<(f64, f64, f64)> {
    let m = model.to_lowercase();
    // Gemini and OpenAI: standard paid prices from their pricing pages
    // (checked 2026-11-18, valid to 2026-12-31). Longer names first.
    Some(match () {
        _ if m.starts_with("claude-opus-5-5") => (4.0, 20.0, 0.20),
        _ if m.starts_with("claude-sonnet-5-5") => (2.0, 10.0, 0.10),
        _ if m.starts_with("claude-haiku-5-5") => (0.10, 0.50, 0.01),
        _ if m.starts_with("gemini-3.8-flash") && !m.contains("tts") => (0.75, 3.75, 0.075),
        _ if m.starts_with("gemini-3.6-flash") => (0.75, 3.75, 0.075),
        _ if m.starts_with("gemini-3.5-flash-lite") => (0.30, 2.50, 0.03),
        _ if m.starts_with("gemini-3.1-pro") => (2.0, 12.0, 0.20),
        _ if m.starts_with("gemini-3.1-flash-lite") => (0.25, 1.50, 0.025),
        _ if m.starts_with("gemini-3-flash") => (0.50, 3.00, 0.05),
        _ if m.starts_with("gpt-6.2-astra") => (8.0, 40.0, 0.40),
        _ if m.starts_with("gpt-6-astra") => (10.0, 50.0, 1.0),
        _ if m.starts_with("gpt-6.2-sol") || m.starts_with("gpt-6.1-sol") => (2.0, 10.0, 0.10),
        _ if m.starts_with("gpt-6-sol") => (2.0, 10.0, 0.20),
        _ if m.starts_with("gpt-6.1-terra") => (1.0, 5.0, 0.05),
        _ if m.starts_with("gpt-6-luna") => (0.10, 0.50, 0.01),
        _ if m.starts_with("gpt-5.6-sol") => (4.0, 20.0, 0.40),
        _ if m.starts_with("gpt-5.6-terra") => (2.0, 12.0, 0.20),
        _ if m.starts_with("gpt-5.6-luna") => (0.20, 1.20, 0.02),
        _ if m.starts_with("gpt-5.5-pro") || m.starts_with("gpt-5.4-pro") => (30.0, 180.0, 30.0),
        _ if m.starts_with("gpt-5.5") => (5.0, 30.0, 0.50),
        _ if m.starts_with("gpt-5.4") => (2.5, 15.0, 0.25),
        _ => return None,
    })
}

/// Cost with the provider in mind: models on this computer, and monthly
/// plans used through their CLI, cost nothing per request.
pub fn cost_for(provider: &str, model: &str, u: &Usage) -> Option<f64> {
    if matches!(provider, "ollama" | "lmstudio") || super::agent_cli::is_subscription(provider) {
        return Some(0.0);
    }
    cost(model, u)
}

/// Estimated cost in USD, if the model's price is known.
pub fn cost(model: &str, u: &Usage) -> Option<f64> {
    let (i, o, c) = price(model)?;
    // Cache writes cost about 1.25× input.
    Some((u.input as f64 * i + u.output as f64 * o + u.cache_read as f64 * c + u.cache_write as f64 * i * 1.25) / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue};

    #[test]
    fn durations_and_timestamps_parse() {
        assert_eq!(parse_duration("6m0s"), Some(360));
        assert_eq!(parse_duration("1s"), Some(1));
        assert_eq!(parse_duration("20ms"), Some(1));
        assert_eq!(parse_duration("1h2m3.5s"), Some(3724));
        assert_eq!(parse_duration("soon"), None);
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("2026-11-16T08:30:00Z"), Some(1_794_817_800));
        assert_eq!(parse_rfc3339("2026-11-16T15:30:00+07:00"), Some(1_794_817_800));
        assert_eq!(parse_rfc3339("not a date at all!!"), None);
    }

    #[test]
    fn reads_anthropic_and_openai_headers() {
        let mut h = HeaderMap::new();
        h.insert("anthropic-ratelimit-requests-limit", HeaderValue::from_static("50"));
        h.insert("anthropic-ratelimit-requests-remaining", HeaderValue::from_static("49"));
        h.insert("anthropic-ratelimit-requests-reset", HeaderValue::from_static("2026-11-16T08:30:00Z"));
        let r = from_headers(&h).unwrap();
        assert_eq!(r.requests.limit, Some(50));
        assert_eq!(r.requests.remaining, Some(49));
        assert_eq!(r.requests.reset_at, Some(1_794_817_800));

        let mut h = HeaderMap::new();
        h.insert("x-ratelimit-limit-tokens", HeaderValue::from_static("30000"));
        h.insert("x-ratelimit-remaining-tokens", HeaderValue::from_static("29000"));
        h.insert("x-ratelimit-reset-tokens", HeaderValue::from_static("2s"));
        let r = from_headers(&h).unwrap();
        assert_eq!(r.tokens.remaining, Some(29000));
        assert!(r.tokens.reset_at.unwrap() >= now_secs());
        assert!(from_headers(&HeaderMap::new()).is_none());
    }

    #[test]
    fn costs_known_models_only() {
        let u = Usage { input: 1_000_000, output: 100_000, cache_read: 0, cache_write: 0 };
        assert!((cost("claude-opus-5-5", &u).unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(cost("qwen3:4b", &u), None);
    }

    #[test]
    fn prices_pick_the_longest_matching_name() {
        assert_eq!(price("gemini-3.5-flash-lite").unwrap().0, 0.30);
        assert_eq!(price("gemini-3.8-flash").unwrap().0, 0.75);
        assert_eq!(price("gemini-3.8-flash-lite-tts"), None);
        assert_eq!(price("gpt-5.5-pro").unwrap().0, 30.0);
        assert_eq!(price("gpt-5.5").unwrap().0, 5.0);
        assert_eq!(price("gpt-6.2-astra").unwrap().1, 40.0);
        let u = Usage { input: 1_000_000, ..Default::default() };
        assert_eq!(cost_for("lmstudio", "google/gemma-4-e4b", &u), Some(0.0));
        assert_eq!(cost_for("claude-cli", "opus", &u), Some(0.0));
        assert_eq!(cost_for("openrouter", "some/unknown", &u), None);
    }
}
