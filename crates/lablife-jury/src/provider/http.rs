//! HTTP API judge providers (`reqwest` + hybrid PQ `rustls` `X25519MLKEM768`) for Anthropic
//! Messages (`claude-fable-5-2`), Google Gemini `generateContent` (`gemini-4-helium`),
//! `OpenRouter` chat completions (`openai/gpt-6.3-astra`), and Google Gemini Decisions
//! (`gemini-decision-2`).

use super::decision::{
    DecisionJudgeProvider, DecisionRequest, build_decision2_request_body, parse_decision2_response,
};
use super::decision_expanded::{
    Decision2ExpandedEvaluation, ExpandedDecisionJudgeProvider,
    build_decision2_expanded_request_body, parse_decision2_expanded_response,
};
use super::{
    BoxFuture, JudgeProvider, JudgeRequest, MIN_FRONTIER_MAX_TOKENS, build_gemini_request_body,
    parse_json_object_from_text, truncate_chars,
};
use crate::error::{JuryError, JuryResult};
use crate::role_eval::Decision2SingleEvaluation;
use serde_json::{Value, json};
use std::sync::Once;
use std::time::Duration;

static PQ_TLS_PROVIDER_INIT: Once = Once::new();

/// Installs the hybrid post-quantum `aws-lc-rs` `rustls` crypto provider (`X25519MLKEM768`)
/// once per process before constructing `reqwest` HTTP clients.
pub fn ensure_pq_tls_provider() {
    PQ_TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

const HTTP_MAX_ATTEMPTS: usize = 3;
const HTTP_CONNECT_TIMEOUT_SECS: u64 = 15;
const DEFAULT_HTTP_RETRY_BASE_DELAY_MS: u64 = 250;
const MAX_RETRY_AFTER_SECS: u64 = 10;

fn build_http_client(provider: &str) -> JuryResult<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(HTTP_CONNECT_TIMEOUT_SECS))
        .build()
        .map_err(|err| JuryError::ProviderFailed {
            provider: provider.to_owned(),
            detail: format!("failed to build HTTP client: {err}"),
        })
}

fn is_retryable_http_status(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

fn is_retryable_transport_error(err: &reqwest::Error) -> bool {
    // `reqwest::Response::text()` wraps mid-stream body/connection-reset failures as `Decode`
    // in addition to `Body`/`Timeout`/`Connect`/`Request`.
    err.is_timeout() || err.is_connect() || err.is_request() || err.is_body() || err.is_decode()
}

fn backoff_delay(attempt: usize, base_delay: Duration) -> Duration {
    let shift = u32::try_from(attempt).unwrap_or(0).min(4);
    base_delay.saturating_mul(1u32 << shift)
}

fn retry_delay_for_response(
    headers: &reqwest::header::HeaderMap,
    attempt: usize,
    base_delay: Duration,
) -> Duration {
    if let Some(secs) = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS));
    }
    let shift = u32::try_from(attempt).unwrap_or(u32::MAX).min(16);
    base_delay.saturating_mul(1u32 << shift)
}

fn require_env_key(env_var: &str, provider: &str) -> JuryResult<String> {
    std::env::var(env_var)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| JuryError::ProviderFailed {
            provider: provider.to_owned(),
            detail: format!("{env_var} environment variable is not set"),
        })
}

/// Sends a JSON POST request with provider headers, retrying transient HTTP `429`/`502`/`503`/`504`
/// responses with bounded exponential backoff (honoring capped numeric `Retry-After`) and
/// UTF-8-safe error truncation.
async fn post_json_envelope(
    client: &reqwest::Client,
    url: &str,
    timeout_secs: u64,
    headers: &[(&str, &str)],
    body: &Value,
    provider_label: &str,
    retry_base_delay: Duration,
) -> JuryResult<Value> {
    let mut attempt = 0usize;
    loop {
        let mut builder = client.post(url).timeout(Duration::from_secs(timeout_secs));
        for &(name, value) in headers {
            builder = builder.header(name, value);
        }
        let res = match builder.json(body).send().await {
            Ok(r) => r,
            Err(err) if is_retryable_transport_error(&err) && attempt + 1 < HTTP_MAX_ATTEMPTS => {
                let delay = backoff_delay(attempt, retry_base_delay);
                tracing::warn!(
                    provider = provider_label,
                    attempt = attempt + 1,
                    max_attempts = HTTP_MAX_ATTEMPTS,
                    delay_ms = delay.as_millis() as u64,
                    error = %err,
                    "LLM provider request transport error; retrying"
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                attempt += 1;
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        let status = res.status();
        let delay = retry_delay_for_response(res.headers(), attempt, retry_base_delay);
        let raw = match res.text().await {
            Ok(t) => t,
            Err(err) if is_retryable_transport_error(&err) && attempt + 1 < HTTP_MAX_ATTEMPTS => {
                let body_delay = backoff_delay(attempt, retry_base_delay);
                tracing::warn!(
                    provider = provider_label,
                    attempt = attempt + 1,
                    max_attempts = HTTP_MAX_ATTEMPTS,
                    delay_ms = body_delay.as_millis() as u64,
                    error = %err,
                    "LLM provider response body read error; retrying"
                );
                if !body_delay.is_zero() {
                    tokio::time::sleep(body_delay).await;
                }
                attempt += 1;
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        if status.is_success() {
            return Ok(serde_json::from_str(&raw)?);
        }
        if is_retryable_http_status(status.as_u16()) && attempt + 1 < HTTP_MAX_ATTEMPTS {
            tracing::warn!(
                provider = provider_label,
                status = status.as_u16(),
                attempt = attempt + 1,
                max_attempts = HTTP_MAX_ATTEMPTS,
                delay_ms = delay.as_millis() as u64,
                "LLM provider returned transient HTTP status; retrying"
            );
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            attempt += 1;
            continue;
        }
        return Err(JuryError::ProviderFailed {
            provider: provider_label.to_owned(),
            detail: format!("HTTP {status}: {}", truncate_chars(&raw, 300)),
        });
    }
}

/// Builds the Anthropic Messages JSON request body with a generous `max_tokens` floor so
/// `claude-fable-5-2` thinking blocks never starve the JSON `text` block.
#[must_use]
pub fn build_anthropic_request_body(req: &JudgeRequest) -> Value {
    let mut body = json!({
        "model": req.model,
        "max_tokens": req.max_tokens.max(MIN_FRONTIER_MAX_TOKENS),
        "system": req.system_prompt,
        "messages": [{ "role": "user", "content": req.user_prompt }],
    });
    if let Some(schema) = &req.json_schema {
        body["output_config"] = json!({
            "format": { "type": "json_schema", "schema": schema }
        });
    }
    body
}

/// Builds the `OpenRouter` Chat Completions JSON request body with strict `json_schema` output
/// formatting and a generous `max_tokens` floor.
#[must_use]
pub fn build_openrouter_request_body(req: &JudgeRequest) -> Value {
    let mut body = json!({
        "model": req.model,
        "max_tokens": req.max_tokens.max(MIN_FRONTIER_MAX_TOKENS),
        "messages": [
            { "role": "system", "content": req.system_prompt },
            { "role": "user", "content": req.user_prompt },
        ],
    });
    if let Some(schema) = &req.json_schema {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": {
                "name": "single_critic_eval",
                "strict": true,
                "schema": schema,
            }
        });
    }
    body
}

/// Anthropic Messages API provider (`reqwest`, structured JSON output).
pub struct AnthropicJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    endpoint: String,
    retry_base_delay: Duration,
}

impl AnthropicJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> JuryResult<Self> {
        ensure_pq_tls_provider();
        Ok(Self {
            client: build_http_client("anthropic")?,
            api_key: api_key.into(),
            endpoint: "https://api.anthropic.com/v1/messages".to_owned(),
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        })
    }

    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[must_use]
    pub fn with_retry_base_delay_ms(mut self, delay_ms: u64) -> Self {
        self.retry_base_delay = Duration::from_millis(delay_ms);
        self
    }

    pub fn from_env() -> JuryResult<Self> {
        Self::new(require_env_key("ANTHROPIC_API_KEY", "anthropic")?)
    }

    /// Calls Anthropic Messages API and returns both parsed JSON and optional `usage` metadata.
    pub async fn judge_json_with_usage(
        &self,
        req: &JudgeRequest,
    ) -> JuryResult<(Value, Option<Value>)> {
        let body = build_anthropic_request_body(req);
        let provider_label = format!("anthropic:{}", req.model);
        let envelope = post_json_envelope(
            &self.client,
            &self.endpoint,
            req.timeout_secs,
            &[
                ("x-api-key", self.api_key.as_str()),
                ("anthropic-version", "2023-06-01"),
            ],
            &body,
            &provider_label,
            self.retry_base_delay,
        )
        .await?;
        let text = envelope["content"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .filter(|b| b["type"].as_str() == Some("text"))
                    .filter_map(|b| b["text"].as_str())
                    .rfind(|s| !s.trim().is_empty())
            })
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: provider_label,
                detail: "response contained no non-empty text content block".to_owned(),
            })?;
        let parsed = parse_json_object_from_text(text)?;
        let usage = envelope.get("usage").cloned();
        Ok((parsed, usage))
    }
}

impl JudgeProvider for AnthropicJudgeProvider {
    fn provider_name(&self) -> &'static str {
        "anthropic"
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move { Ok(self.judge_json_with_usage(req).await?.0) })
    }
}

/// Google Gemini `generateContent` HTTP provider (`reqwest`).
pub struct GeminiJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
    retry_base_delay: Duration,
}

impl GeminiJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> JuryResult<Self> {
        ensure_pq_tls_provider();
        Ok(Self {
            client: build_http_client("gemini")?,
            api_key: api_key.into(),
            base_url: "https://generativelanguage.googleapis.com/v1beta/models".to_owned(),
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        })
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        base_url
            .into()
            .trim_end_matches('/')
            .clone_into(&mut self.base_url);
        self
    }

    #[must_use]
    pub fn with_retry_base_delay_ms(mut self, delay_ms: u64) -> Self {
        self.retry_base_delay = Duration::from_millis(delay_ms);
        self
    }

    pub fn from_env() -> JuryResult<Self> {
        Self::new(require_env_key("GEMINI_API_KEY", "gemini")?)
    }

    /// Calls `generateContent` and returns both the parsed JSON object and optional `usageMetadata`.
    pub async fn judge_json_with_usage(
        &self,
        req: &JudgeRequest,
    ) -> JuryResult<(Value, Option<Value>)> {
        let url = format!("{}/{}:generateContent", self.base_url, req.model);
        let body = build_gemini_request_body(req);
        let provider_label = format!("gemini:{}", req.model);
        let envelope = post_json_envelope(
            &self.client,
            &url,
            req.timeout_secs,
            &[("x-goog-api-key", self.api_key.as_str())],
            &body,
            &provider_label,
            self.retry_base_delay,
        )
        .await?;
        let text = envelope["candidates"]
            .as_array()
            .and_then(|c| c.first())
            .and_then(|c| c["content"]["parts"].as_array())
            .and_then(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
                    .filter_map(|p| p["text"].as_str())
                    .rfind(|s| !s.trim().is_empty())
            })
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: provider_label,
                detail: "response contained no non-thought candidate text".to_owned(),
            })?;
        let parsed = parse_json_object_from_text(text)?;
        let usage = envelope.get("usageMetadata").cloned();
        Ok((parsed, usage))
    }
}

impl JudgeProvider for GeminiJudgeProvider {
    fn provider_name(&self) -> &'static str {
        "gemini"
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move { Ok(self.judge_json_with_usage(req).await?.0) })
    }
}

/// `OpenRouter` / OpenAI-compatible Chat Completions HTTP provider (`reqwest`, strict
/// `json_schema` output). Also serves direct xAI Grok 5 beta (`https://api.x.ai/v1/chat/completions`)
/// via [`OpenRouterJudgeProvider::from_xai_env`].
pub struct OpenRouterJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    endpoint: String,
    label: &'static str,
    retry_base_delay: Duration,
}

impl OpenRouterJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> JuryResult<Self> {
        ensure_pq_tls_provider();
        Ok(Self {
            client: build_http_client("openrouter")?,
            api_key: api_key.into(),
            endpoint: "https://openrouter.ai/api/v1/chat/completions".to_owned(),
            label: "openrouter",
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        })
    }

    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[must_use]
    pub fn with_label(mut self, label: &'static str) -> Self {
        self.label = label;
        self
    }

    #[must_use]
    pub fn with_retry_base_delay_ms(mut self, delay_ms: u64) -> Self {
        self.retry_base_delay = Duration::from_millis(delay_ms);
        self
    }

    pub fn from_env() -> JuryResult<Self> {
        Self::new(require_env_key("OPENROUTER_API_KEY", "openrouter")?)
    }

    /// Constructs a direct xAI OpenAI-compatible provider from an explicit API key
    /// (`https://api.x.ai/v1/chat/completions`).
    pub fn from_xai_key(api_key: impl Into<String>) -> JuryResult<Self> {
        Ok(Self::new(api_key)?
            .with_endpoint(super::DEFAULT_XAI_ENDPOINT)
            .with_label("xai"))
    }

    /// Constructs a direct xAI OpenAI-compatible provider (`XAI_API_KEY`, `api.x.ai/v1`).
    pub fn from_xai_env() -> JuryResult<Self> {
        Self::from_xai_key(require_env_key("XAI_API_KEY", "xai")?)
    }

    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Calls Chat Completions and returns both parsed JSON and optional token `usage` metadata.
    pub async fn judge_json_with_usage(
        &self,
        req: &JudgeRequest,
    ) -> JuryResult<(Value, Option<Value>)> {
        let body = build_openrouter_request_body(req);
        let auth = format!("Bearer {}", self.api_key);
        let provider_label = format!("{}:{}", self.label, req.model);
        let envelope = post_json_envelope(
            &self.client,
            &self.endpoint,
            req.timeout_secs,
            &[("Authorization", auth.as_str())],
            &body,
            &provider_label,
            self.retry_base_delay,
        )
        .await?;
        let text = envelope["choices"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|c| c["message"]["content"].as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: provider_label,
                detail: "response contained no choices[0].message.content text".to_owned(),
            })?;
        let parsed = parse_json_object_from_text(text)?;
        let usage = envelope.get("usage").cloned();
        Ok((parsed, usage))
    }
}

impl JudgeProvider for OpenRouterJudgeProvider {
    fn provider_name(&self) -> &'static str {
        self.label
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move { Ok(self.judge_json_with_usage(req).await?.0) })
    }
}

/// Google Gemini `v1beta/decisions` ordinal PMF judge provider (`gemini-decision-2`).
pub struct GeminiDecisionProvider {
    client: reqwest::Client,
    api_key: String,
    endpoint: String,
    retry_base_delay: Duration,
}

impl GeminiDecisionProvider {
    pub fn new(api_key: impl Into<String>) -> JuryResult<Self> {
        ensure_pq_tls_provider();
        Ok(Self {
            client: build_http_client("gemini-decision-2")?,
            api_key: api_key.into(),
            endpoint: "https://generativelanguage.googleapis.com/v1beta/decisions".to_owned(),
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        })
    }

    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[must_use]
    pub fn with_retry_base_delay_ms(mut self, delay_ms: u64) -> Self {
        self.retry_base_delay = Duration::from_millis(delay_ms);
        self
    }

    pub fn from_env() -> JuryResult<Self> {
        Self::new(require_env_key("GEMINI_API_KEY", "gemini-decision-2")?)
    }
}

impl DecisionJudgeProvider for GeminiDecisionProvider {
    fn provider_name(&self) -> &'static str {
        "gemini-decision-2"
    }

    fn evaluate_decision<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, JuryResult<Decision2SingleEvaluation>> {
        Box::pin(async move {
            let body = build_decision2_request_body(req)?;
            let provider_label = format!("gemini-decisions:{}", req.model);
            let envelope = post_json_envelope(
                &self.client,
                &self.endpoint,
                req.timeout_secs,
                &[("x-goog-api-key", self.api_key.as_str())],
                &body,
                &provider_label,
                self.retry_base_delay,
            )
            .await?;
            parse_decision2_response(&envelope)
        })
    }
}

impl ExpandedDecisionJudgeProvider for GeminiDecisionProvider {
    fn provider_name(&self) -> &'static str {
        "gemini-decision-2-expanded"
    }

    fn evaluate_decision_expanded<'a>(
        &'a self,
        req: &'a DecisionRequest,
        include_choices: bool,
    ) -> BoxFuture<'a, JuryResult<Decision2ExpandedEvaluation>> {
        Box::pin(async move {
            let body = build_decision2_expanded_request_body(req, include_choices)?;
            let provider_label = format!("gemini-decisions-expanded:{}", req.model);
            let envelope = post_json_envelope(
                &self.client,
                &self.endpoint,
                req.timeout_secs,
                &[("x-goog-api-key", self.api_key.as_str())],
                &body,
                &provider_label,
                self.retry_base_delay,
            )
            .await?;
            parse_decision2_expanded_response(&envelope, include_choices)
        })
    }
}
