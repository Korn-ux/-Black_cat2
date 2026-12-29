//! How long to wait for an AI server, and when to retry transient failures.
//! Cloud models get a longer window for the first response (reasoning models
//! and large multi-round prompts can pause before streaming) and a tighter
//! window between stream chunks so a silent/stalled server is still caught.

use super::errors::{is_local, BrainError};
use std::future::Future;
use std::time::Duration;

/// Cloud: time allowed until the response starts (headers / first byte).
pub const CLOUD_FIRST: Duration = Duration::from_secs(120);
/// Cloud: time allowed between streamed chunks once text starts flowing.
pub const CLOUD_CHUNK: Duration = Duration::from_secs(60);
/// Backwards-compatible alias for the cloud inter-chunk limit.
pub const CLOUD: Duration = CLOUD_CHUNK;
/// Local models (Ollama / LM Studio): prompt eval on CPU can take minutes.
pub const LOCAL: Duration = Duration::from_secs(300);

pub fn first_limit_for(base_url: &str) -> Duration {
    if is_local(base_url) { LOCAL } else { CLOUD_FIRST }
}

pub fn chunk_limit_for(base_url: &str) -> Duration {
    if is_local(base_url) { LOCAL } else { CLOUD_CHUNK }
}

pub fn limit_for(base_url: &str) -> Duration {
    chunk_limit_for(base_url)
}

/// Pauses before sending again after a "busy" answer (5xx).
pub const BUSY_RETRIES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(5)];
/// Pauses after a rate limit that didn't say how long to wait.
pub const RATE_RETRIES: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(8)];
/// Pauses for transient transport, timeout or CLI glitches (2 retries = 3 tries).
pub const TRANSIENT_RETRIES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(5)];
/// Longest wait a rate limit may ask for before we stop and tell the user.
pub const MAX_RATE_WAIT: u64 = 30;

/// True when the failure is likely temporary and safe to retry automatically
/// (never retries bad keys, out-of-quota, model errors, or CLI tool violations).
pub fn is_transient(err: &BrainError) -> bool {
    match err {
        BrainError::Timeout(_) | BrainError::ServerBusy(_) | BrainError::Offline => true,
        BrainError::RateLimited(s) => *s <= MAX_RATE_WAIT,
        BrainError::AgentCli(d) => {
            d.starts_with("timeout|") || d.starts_with("offline|") || d.starts_with("busy|")
        }
        _ => false,
    }
}

/// Pause before retrying any transient `BrainError` (HTTP, stream, or CLI).
pub fn retry_pause_transient(err: &BrainError, tries: usize) -> Option<Duration> {
    match err {
        BrainError::RateLimited(0) => RATE_RETRIES.get(tries).copied(),
        BrainError::RateLimited(s) if *s <= MAX_RATE_WAIT && tries < RATE_RETRIES.len() => {
            Some(Duration::from_secs(*s))
        }
        e if is_transient(e) => TRANSIENT_RETRIES.get(tries).copied(),
        _ => None,
    }
}

/// After the `tries`-th failed HTTP status: how long to wait before sending the
/// same request again, or None to give up and show the error.
pub fn retry_pause(status: u16, err: &BrainError, tries: usize) -> Option<Duration> {
    if matches!(status, 500 | 502 | 503 | 504 | 529) {
        return BUSY_RETRIES.get(tries).copied();
    }
    match err {
        BrainError::RateLimited(0) => RATE_RETRIES.get(tries).copied(),
        BrainError::RateLimited(s) if *s <= MAX_RATE_WAIT && tries < RATE_RETRIES.len() => {
            Some(Duration::from_secs(*s))
        }
        _ => None,
    }
}

/// Seconds from a `retry-after` (or `retry-after-ms`) header.
pub fn retry_after(h: &reqwest::header::HeaderMap) -> Option<u64> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<f64>().ok());
    get("retry-after-ms").map(|ms| (ms / 1000.0).ceil() as u64).or_else(|| get("retry-after").map(|s| s.ceil() as u64))
}

/// `fut`, or BrainError::Timeout once `limit` passes.
pub async fn within<T>(limit: Duration, fut: impl Future<Output = T>) -> Result<T, BrainError> {
    tokio::time::timeout(limit, fut).await.map_err(|_| BrainError::Timeout(limit.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_splits_first_and_chunk_limits_local_five_min() {
        let g = "https://generativelanguage.googleapis.com/v1beta/openai";
        assert_eq!(first_limit_for(g), CLOUD_FIRST);
        assert_eq!(chunk_limit_for(g), CLOUD_CHUNK);
        assert_eq!(limit_for(g), CLOUD);
        assert_eq!(first_limit_for("http://localhost:11434/v1"), LOCAL);
        assert_eq!(chunk_limit_for("http://127.0.0.1:1234/v1"), LOCAL);
    }

    #[test]
    fn busy_answers_are_retried_twice() {
        let busy = BrainError::ServerBusy("503".into());
        assert_eq!(retry_pause(503, &busy, 0), Some(Duration::from_secs(2)));
        assert_eq!(retry_pause(500, &busy, 1), Some(Duration::from_secs(5)));
        assert_eq!(retry_pause(529, &busy, 1), Some(Duration::from_secs(5)));
        assert_eq!(retry_pause(503, &busy, 2), None, "gives up after two retries");
        assert_eq!(retry_pause(501, &busy, 0), None, "not implemented won't get better");
        assert_eq!(retry_pause(400, &BrainError::Other("x".into()), 0), None);
    }

    #[test]
    fn short_rate_limits_wait_then_retry() {
        assert_eq!(retry_pause(429, &BrainError::RateLimited(0), 0), Some(Duration::from_secs(3)));
        assert_eq!(retry_pause(429, &BrainError::RateLimited(0), 1), Some(Duration::from_secs(8)));
        assert_eq!(retry_pause(429, &BrainError::RateLimited(0), 2), None);
        assert_eq!(retry_pause(429, &BrainError::RateLimited(9), 0), Some(Duration::from_secs(9)));
        assert_eq!(retry_pause(429, &BrainError::RateLimited(37), 0), None, "too long: tell the user");
        assert_eq!(retry_pause(429, &BrainError::Quota("credit|m|".into()), 0), None, "money won't come back");
        assert_eq!(retry_pause(429, &BrainError::Quota("daily|m|".into()), 0), None);
    }

    #[test]
    fn transient_classifier_skips_permanent_errors() {
        assert!(is_transient(&BrainError::Timeout(60)));
        assert!(is_transient(&BrainError::Offline));
        assert!(is_transient(&BrainError::ServerBusy("503".into())));
        assert!(is_transient(&BrainError::AgentCli("timeout|Antigravity|".into())));
        assert!(!is_transient(&BrainError::BadKey));
        assert!(!is_transient(&BrainError::Quota("daily|m|".into())));
        assert!(!is_transient(&BrainError::AgentCli("tool|Codex|shell".into())));
        assert_eq!(retry_pause_transient(&BrainError::Timeout(60), 0), Some(Duration::from_secs(2)));
        assert_eq!(retry_pause_transient(&BrainError::Timeout(60), 1), Some(Duration::from_secs(5)));
        assert_eq!(retry_pause_transient(&BrainError::Timeout(60), 2), None);
    }

    #[test]
    fn reads_retry_after_headers() {
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(retry_after(&h), None);
        h.insert("retry-after", "12".parse().unwrap());
        assert_eq!(retry_after(&h), Some(12));
        h.insert("retry-after-ms", "1500".parse().unwrap());
        assert_eq!(retry_after(&h), Some(2));
    }

    #[test]
    fn times_out_or_passes_through() {
        tauri::async_runtime::block_on(async {
            let slow = within(Duration::from_millis(20), tokio::time::sleep(Duration::from_secs(5))).await;
            assert_eq!(slow.unwrap_err(), BrainError::Timeout(0));
            assert_eq!(within(Duration::from_secs(1), async { 7 }).await.unwrap(), 7);
        });
    }
}
