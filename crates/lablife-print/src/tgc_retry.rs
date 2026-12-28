//! Bounded exponential-backoff retry helpers for transient HTTP `429`/`5xx` TGC responses.

use crate::error::{PrintError, PrintResult};
use std::time::Duration;

pub(crate) const TGC_MAX_RETRY_ATTEMPTS: usize = 3;
pub(crate) const TGC_DEFAULT_RETRY_BASE_DELAY_MS: u64 = 250;
pub(crate) const TGC_MAX_RETRY_AFTER_SECS: u64 = 10;

/// HTTP retry policy distinguishing idempotent requests from non-idempotent `POST` mutations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetryPolicy {
    /// Idempotent methods (`GET`/`HEAD`/`PUT`/`DELETE`): retry `429` and transient `502`/`503`/`504`.
    Idempotent,
    /// Non-idempotent `POST` mutations: retry ONLY `429` (explicitly rate-limited before mutation);
    /// fail fast on `502`/`503`/`504` to never duplicate remote folders, files, or cards.
    RateLimitOnly,
}

pub(crate) fn is_retryable_status(status: u16, policy: RetryPolicy) -> bool {
    match policy {
        RetryPolicy::Idempotent => matches!(status, 429 | 502 | 503 | 504),
        RetryPolicy::RateLimitOnly => status == 429,
    }
}

pub(crate) fn retry_delay(
    headers: &reqwest::header::HeaderMap,
    attempt: usize,
    base_delay: Duration,
) -> Duration {
    if let Some(secs) = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return Duration::from_secs(secs.min(TGC_MAX_RETRY_AFTER_SECS));
    }
    let shift = u32::try_from(attempt).unwrap_or(u32::MAX).min(16);
    base_delay.saturating_mul(1u32 << shift)
}

pub(crate) async fn send_with_retry<F, M>(
    retry_base_delay: Duration,
    policy: RetryPolicy,
    mut build_request: F,
    map_http_err: M,
) -> PrintResult<reqwest::Response>
where
    F: FnMut() -> PrintResult<reqwest::RequestBuilder>,
    M: Fn(&reqwest::Error) -> PrintError,
{
    let mut attempt = 0usize;
    loop {
        let req = build_request()?;
        let res = req.send().await.map_err(|e| map_http_err(&e))?;
        let status = res.status().as_u16();
        if !is_retryable_status(status, policy) || attempt + 1 >= TGC_MAX_RETRY_ATTEMPTS {
            return Ok(res);
        }
        let delay = retry_delay(res.headers(), attempt, retry_base_delay);
        tracing::warn!(
            status,
            ?policy,
            attempt = attempt + 1,
            max_attempts = TGC_MAX_RETRY_ATTEMPTS,
            delay_ms = delay.as_millis() as u64,
            "TGC API returned transient HTTP status; retrying"
        );
        drop(res);
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};

    #[test]
    fn retryable_status_separates_idempotent_from_rate_limit_only_post_policy() {
        for s in [429, 502, 503, 504] {
            assert!(
                is_retryable_status(s, RetryPolicy::Idempotent),
                "idempotent status {s} should retry"
            );
        }
        for s in [200, 400, 401, 403, 404, 500] {
            assert!(
                !is_retryable_status(s, RetryPolicy::Idempotent),
                "idempotent status {s} must not retry"
            );
        }
        assert!(is_retryable_status(429, RetryPolicy::RateLimitOnly));
        for s in [200, 400, 401, 403, 404, 500, 502, 503, 504] {
            assert!(
                !is_retryable_status(s, RetryPolicy::RateLimitOnly),
                "non-idempotent POST status {s} must not retry"
            );
        }
    }

    #[test]
    fn retry_delay_honors_capped_retry_after_and_exponential_fallback() {
        let base = Duration::from_millis(100);
        let empty = HeaderMap::new();
        assert_eq!(retry_delay(&empty, 0, base), Duration::from_millis(100));
        assert_eq!(retry_delay(&empty, 1, base), Duration::from_millis(200));

        let mut h_zero = HeaderMap::new();
        h_zero.insert(RETRY_AFTER, HeaderValue::from_static("0"));
        assert_eq!(retry_delay(&h_zero, 0, base), Duration::ZERO);

        let mut h_cap = HeaderMap::new();
        h_cap.insert(RETRY_AFTER, HeaderValue::from_static("120"));
        assert_eq!(
            retry_delay(&h_cap, 0, base),
            Duration::from_secs(TGC_MAX_RETRY_AFTER_SECS)
        );
    }
}
