//! Narrow async `JudgeProvider` seam supporting HTTP API providers (Anthropic, Gemini),
//! local CLI judges (`grok`, `codex`), and deterministic offline `MockJudgeProvider` doubles.

use crate::error::{JuryError, JuryResult};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;
#[cfg(feature = "http")]
use std::sync::Once;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const POST_EXIT_PIPE_DRAIN_BUDGET: Duration = Duration::from_millis(250);

async fn kill_process_group_and_child(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pgid) = pid {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pgid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(not(unix))]
    let _ = pid;
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(feature = "http")]
static PQ_TLS_PROVIDER_INIT: Once = Once::new();

/// Installs the hybrid post-quantum `aws-lc-rs` `rustls` crypto provider (`X25519MLKEM768`)
/// once per process before constructing `reqwest` HTTP clients.
#[cfg(feature = "http")]
pub fn ensure_pq_tls_provider() {
    PQ_TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

/// Truncates a string to at most `max_chars` Unicode scalar values without panicking on
/// multi-byte UTF-8 boundaries.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

#[cfg(feature = "http")]
const HTTP_MAX_ATTEMPTS: usize = 3;
#[cfg(feature = "http")]
const DEFAULT_HTTP_RETRY_BASE_DELAY_MS: u64 = 250;
#[cfg(feature = "http")]
const MAX_RETRY_AFTER_SECS: u64 = 10;

#[cfg(feature = "http")]
fn is_retryable_http_status(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

#[cfg(feature = "http")]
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

/// Sends a JSON POST request with provider headers, retrying transient HTTP `429`/`502`/`503`/`504`
/// responses with bounded exponential backoff (honoring capped numeric `Retry-After`) and
/// UTF-8-safe error truncation.
#[cfg(feature = "http")]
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
        let res = builder.json(body).send().await?;
        let status = res.status();
        let delay = retry_delay_for_response(res.headers(), attempt, retry_base_delay);
        let raw = res.text().await?;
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

/// Builds the Google Gemini `generateContent` JSON request body using `responseJsonSchema`
/// (which supports standard JSON Schema fields like `additionalProperties: false`).
#[must_use]
pub fn build_gemini_request_body(req: &JudgeRequest) -> Value {
    let mut gen_cfg = json!({
        "responseMimeType": "application/json",
        "maxOutputTokens": req.max_tokens,
    });
    if let Some(schema) = &req.json_schema {
        gen_cfg["responseJsonSchema"] = schema.clone();
    }
    json!({
        "systemInstruction": { "parts": [{ "text": req.system_prompt }] },
        "contents": [{ "role": "user", "parts": [{ "text": req.user_prompt }] }],
        "generationConfig": gen_cfg,
    })
}

/// Structured JSON evaluation request dispatched to any `JudgeProvider`.
#[derive(Debug, Clone)]
pub struct JudgeRequest {
    pub model: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub json_schema: Option<Value>,
    pub max_tokens: u32,
    pub timeout_secs: u64,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Narrow async seam abstracting over LLM HTTP APIs, CLI binaries, and test doubles.
pub trait JudgeProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>>;
}

/// Anthropic Messages API provider (`reqwest`, structured JSON output).
#[cfg(feature = "http")]
pub struct AnthropicJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    endpoint: String,
    retry_base_delay: Duration,
}

#[cfg(feature = "http")]
impl AnthropicJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        ensure_pq_tls_provider();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.into(),
            endpoint: "https://api.anthropic.com/v1/messages".to_owned(),
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        }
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
        let key = std::env::var("ANTHROPIC_API_KEY")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: "anthropic".to_owned(),
                detail: "ANTHROPIC_API_KEY environment variable is not set".to_owned(),
            })?;
        Ok(Self::new(key))
    }
}

#[cfg(feature = "http")]
impl JudgeProvider for AnthropicJudgeProvider {
    fn provider_name(&self) -> &'static str {
        "anthropic"
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move {
            let mut body = json!({
                "model": req.model,
                "max_tokens": req.max_tokens,
                "system": req.system_prompt,
                "messages": [{ "role": "user", "content": req.user_prompt }],
            });
            if let Some(schema) = &req.json_schema {
                body["output_config"] = json!({
                    "format": { "type": "json_schema", "schema": schema }
                });
            }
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
                        .find(|b| b["type"].as_str() == Some("text"))
                        .and_then(|b| b["text"].as_str())
                })
                .ok_or_else(|| JuryError::ProviderFailed {
                    provider: provider_label,
                    detail: "response contained no text content block".to_owned(),
                })?;
            parse_json_object_from_text(text)
        })
    }
}

/// Google Gemini `generateContent` HTTP provider (`reqwest`).
#[cfg(feature = "http")]
pub struct GeminiJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
    retry_base_delay: Duration,
}

#[cfg(feature = "http")]
impl GeminiJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        ensure_pq_tls_provider();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.into(),
            base_url: "https://generativelanguage.googleapis.com/v1beta/models".to_owned(),
            retry_base_delay: Duration::from_millis(DEFAULT_HTTP_RETRY_BASE_DELAY_MS),
        }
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
        let key = std::env::var("GEMINI_API_KEY")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| JuryError::ProviderFailed {
                provider: "gemini".to_owned(),
                detail: "GEMINI_API_KEY environment variable is not set".to_owned(),
            })?;
        Ok(Self::new(key))
    }
}

#[cfg(feature = "http")]
impl JudgeProvider for GeminiJudgeProvider {
    fn provider_name(&self) -> &'static str {
        "gemini"
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move {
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
                .and_then(|p| p.first())
                .and_then(|p| p["text"].as_str())
                .ok_or_else(|| JuryError::ProviderFailed {
                    provider: provider_label,
                    detail: "response contained no candidate text".to_owned(),
                })?;
            parse_json_object_from_text(text)
        })
    }
}

/// Local CLI provider (e.g. `grok`) invoking a non-interactive subprocess with JSON output.
pub struct CliJudgeProvider {
    name: String,
    binary: String,
    extra_args: Vec<String>,
}

impl CliJudgeProvider {
    pub fn new(
        name: impl Into<String>,
        binary: impl Into<String>,
        extra_args: Vec<String>,
    ) -> Self {
        Self {
            name: name.into(),
            binary: binary.into(),
            extra_args,
        }
    }
}

impl JudgeProvider for CliJudgeProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move {
            let prompt = if req.system_prompt.trim().is_empty() {
                req.user_prompt.clone()
            } else {
                format!("{}\n\n{}", req.system_prompt.trim(), req.user_prompt)
            };
            let mut cmd = Command::new(&self.binary);
            cmd.current_dir(std::env::temp_dir())
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .args(&self.extra_args)
                .arg("-p")
                .arg(&prompt)
                .arg("-m")
                .arg(&req.model)
                .arg("--output-format")
                .arg("json");
            if let Some(schema) = &req.json_schema {
                cmd.arg("--json-schema").arg(schema.to_string());
            }
            #[cfg(unix)]
            {
                cmd.process_group(0);
            }
            let mut child = cmd.spawn().map_err(|e| JuryError::ProviderFailed {
                provider: self.name.clone(),
                detail: format!("failed to spawn {}: {e}", self.binary),
            })?;
            let child_pid = child.id();
            let stdout_handle = child.stdout.take().map(|mut pipe| {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let _ = pipe.read_to_end(&mut buf).await;
                    buf
                })
            });
            let stderr_handle = child.stderr.take().map(|mut pipe| {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let _ = pipe.read_to_end(&mut buf).await;
                    buf
                })
            });

            let status =
                match tokio::time::timeout(Duration::from_secs(req.timeout_secs), child.wait())
                    .await
                {
                    Ok(Ok(status)) => status,
                    Ok(Err(e)) => {
                        kill_process_group_and_child(&mut child, child_pid).await;
                        if let Some(h) = stdout_handle {
                            h.abort();
                        }
                        if let Some(h) = stderr_handle {
                            h.abort();
                        }
                        return Err(JuryError::ProviderFailed {
                            provider: self.name.clone(),
                            detail: format!("failed waiting on {}: {e}", self.binary),
                        });
                    }
                    Err(_) => {
                        kill_process_group_and_child(&mut child, child_pid).await;
                        if let Some(h) = stdout_handle {
                            h.abort();
                        }
                        if let Some(h) = stderr_handle {
                            h.abort();
                        }
                        return Err(JuryError::ProviderFailed {
                            provider: self.name.clone(),
                            detail: format!("timed out after {}s", req.timeout_secs),
                        });
                    }
                };

            let drain = |handle: Option<tokio::task::JoinHandle<Vec<u8>>>| async move {
                let Some(mut h) = handle else {
                    return Vec::new();
                };
                if let Ok(Ok(buf)) = tokio::time::timeout(POST_EXIT_PIPE_DRAIN_BUDGET, &mut h).await
                {
                    buf
                } else {
                    h.abort();
                    Vec::new()
                }
            };
            let (stdout_bytes, stderr_bytes) =
                tokio::join!(drain(stdout_handle), drain(stderr_handle));

            if !status.success() {
                let err = String::from_utf8_lossy(&stderr_bytes);
                return Err(JuryError::ProviderFailed {
                    provider: self.name.clone(),
                    detail: format!("exit {:?}: {}", status.code(), truncate_chars(&err, 300)),
                });
            }
            let stdout = String::from_utf8_lossy(&stdout_bytes);
            parse_json_object_from_text(&stdout)
        })
    }
}

/// Deterministic offline `JudgeProvider` test double returning a canned JSON payload.
pub struct MockJudgeProvider {
    name: String,
    response: Value,
}

impl MockJudgeProvider {
    #[must_use]
    pub fn new(name: impl Into<String>, response: Value) -> Self {
        Self {
            name: name.into(),
            response,
        }
    }
}

impl JudgeProvider for MockJudgeProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn judge_json<'a>(&'a self, _req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move { Ok(self.response.clone()) })
    }
}

fn extract_first_json_object(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
        return Some(Value::Object(map));
    }

    // Check markdown fenced blocks (```json ... ```) before scanning free-form prose
    let mut rest = trimmed;
    while let Some(open) = rest.find("```") {
        let after_open = &rest[open + 3..];
        let Some(close) = after_open.find("```") else {
            break;
        };
        let block = &after_open[..close];
        let body = block
            .find('\n')
            .map_or(block, |nl| {
                let first = block[..nl].trim();
                if first
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    &block[nl + 1..]
                } else {
                    block
                }
            })
            .trim();
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(body) {
            return Some(Value::Object(map));
        }
        rest = &after_open[close + 3..];
    }

    // Stream-parse from each `{` so stray leading/trailing braces and braces inside strings work.
    // Abort immediately on EOF so truncated outer JSON never falls through to a nested `{...}`.
    for (idx, _) in trimmed.match_indices('{').take(128) {
        let mut stream = serde_json::Deserializer::from_str(&trimmed[idx..]).into_iter::<Value>();
        match stream.next() {
            Some(Ok(Value::Object(map))) => return Some(Value::Object(map)),
            Some(Err(e)) if e.is_eof() => return None,
            Some(
                Ok(
                    Value::Null
                    | Value::Bool(_)
                    | Value::Number(_)
                    | Value::String(_)
                    | Value::Array(_),
                )
                | Err(_),
            )
            | None => {}
        }
    }
    None
}

/// Extracts a JSON object from raw model output (stripping markdown fences, stray braces, or CLI envelopes).
pub fn parse_json_object_from_text(raw: &str) -> JuryResult<Value> {
    let trimmed = raw.trim();
    if let Some(val) = extract_first_json_object(trimmed) {
        if let Some(inner) = val.get("result").and_then(Value::as_str)
            && let Some(parsed) = extract_first_json_object(inner)
        {
            return Ok(parsed);
        }
        return Ok(val);
    }
    Err(JuryError::ProviderFailed {
        provider: "json-parser".to_owned(),
        detail: format!(
            "could not locate JSON object in output: {}",
            truncate_chars(trimmed, 180)
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role_prompts::single_critic_json_schema;

    #[cfg(feature = "http")]
    #[test]
    #[allow(clippy::unwrap_used)]
    fn pq_tls_provider_prefers_x25519_mlkem768() {
        ensure_pq_tls_provider();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        assert_eq!(
            provider.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768
        );
    }

    #[test]
    fn gemini_request_uses_response_json_schema_not_response_schema() {
        let schema = single_critic_json_schema();
        let req = JudgeRequest {
            model: "gemini-2.5-pro".to_owned(),
            system_prompt: "system prompt".to_owned(),
            user_prompt: "user prompt".to_owned(),
            json_schema: Some(schema.clone()),
            max_tokens: 768,
            timeout_secs: 90,
        };
        let body = build_gemini_request_body(&req);
        let gen_cfg = &body["generationConfig"];
        assert_eq!(gen_cfg["responseJsonSchema"], schema);
        assert!(gen_cfg.get("responseSchema").is_none());
        assert_eq!(
            gen_cfg["responseJsonSchema"]["additionalProperties"],
            json!(false)
        );
    }

    #[test]
    fn utf8_truncation_never_panics_on_multibyte_boundaries() {
        // Each '—' is 3 bytes and '🔥' is 4 bytes; byte offsets 180 and 300 land mid-codepoint.
        let multibyte = format!("{}{}", "a".repeat(179), "—🔥".repeat(100));
        let t180 = truncate_chars(&multibyte, 180);
        assert_eq!(t180.chars().count(), 180);
        let t300 = truncate_chars(&multibyte, 300);
        assert_eq!(t300.chars().count(), 300);
        let err = parse_json_object_from_text(&multibyte).expect_err("invalid multibyte json");
        assert!(err.to_string().contains("could not locate JSON object"));
    }
}
