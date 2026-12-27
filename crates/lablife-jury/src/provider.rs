//! Narrow async `JudgeProvider` seam supporting HTTP API providers (Anthropic, Gemini),
//! local CLI judges (`grok`, `codex`), and deterministic offline `MockJudgeProvider` doubles.

use crate::error::{JuryError, JuryResult};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::Once;
use std::time::Duration;
use tokio::process::Command;

static PQ_TLS_PROVIDER_INIT: Once = Once::new();

/// Installs the hybrid post-quantum `aws-lc-rs` `rustls` crypto provider (`X25519MLKEM768`)
/// once per process before constructing `reqwest` HTTP clients.
pub fn ensure_pq_tls_provider() {
    PQ_TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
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
pub struct AnthropicJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    endpoint: String,
}

impl AnthropicJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        ensure_pq_tls_provider();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.into(),
            endpoint: "https://api.anthropic.com/v1/messages".to_owned(),
        }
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
            let res = self
                .client
                .post(&self.endpoint)
                .timeout(Duration::from_secs(req.timeout_secs))
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await?;
            let status = res.status();
            let raw = res.text().await?;
            if !status.is_success() {
                return Err(JuryError::ProviderFailed {
                    provider: format!("anthropic:{}", req.model),
                    detail: format!("HTTP {status}: {}", &raw[..raw.len().min(300)]),
                });
            }
            let envelope: Value = serde_json::from_str(&raw)?;
            let text = envelope["content"]
                .as_array()
                .and_then(|arr| {
                    arr.iter()
                        .find(|b| b["type"].as_str() == Some("text"))
                        .and_then(|b| b["text"].as_str())
                })
                .ok_or_else(|| JuryError::ProviderFailed {
                    provider: format!("anthropic:{}", req.model),
                    detail: "response contained no text content block".to_owned(),
                })?;
            parse_json_object_from_text(text)
        })
    }
}

/// Google Gemini `generateContent` HTTP provider (`reqwest`).
pub struct GeminiJudgeProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl GeminiJudgeProvider {
    pub fn new(api_key: impl Into<String>) -> Self {
        ensure_pq_tls_provider();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.into(),
            base_url: "https://generativelanguage.googleapis.com/v1beta/models".to_owned(),
        }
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

impl JudgeProvider for GeminiJudgeProvider {
    fn provider_name(&self) -> &'static str {
        "gemini"
    }

    fn judge_json<'a>(&'a self, req: &'a JudgeRequest) -> BoxFuture<'a, JuryResult<Value>> {
        Box::pin(async move {
            let url = format!("{}/{}:generateContent", self.base_url, req.model);
            let mut gen_cfg = json!({
                "responseMimeType": "application/json",
                "maxOutputTokens": req.max_tokens,
            });
            if let Some(schema) = &req.json_schema {
                gen_cfg["responseSchema"] = schema.clone();
            }
            let body = json!({
                "systemInstruction": { "parts": [{ "text": req.system_prompt }] },
                "contents": [{ "role": "user", "parts": [{ "text": req.user_prompt }] }],
                "generationConfig": gen_cfg,
            });
            let res = self
                .client
                .post(&url)
                .timeout(Duration::from_secs(req.timeout_secs))
                .header("x-goog-api-key", &self.api_key)
                .json(&body)
                .send()
                .await?;
            let status = res.status();
            let raw = res.text().await?;
            if !status.is_success() {
                return Err(JuryError::ProviderFailed {
                    provider: format!("gemini:{}", req.model),
                    detail: format!("HTTP {status}: {}", &raw[..raw.len().min(300)]),
                });
            }
            let envelope: Value = serde_json::from_str(&raw)?;
            let text = envelope["candidates"]
                .as_array()
                .and_then(|c| c.first())
                .and_then(|c| c["content"]["parts"].as_array())
                .and_then(|p| p.first())
                .and_then(|p| p["text"].as_str())
                .ok_or_else(|| JuryError::ProviderFailed {
                    provider: format!("gemini:{}", req.model),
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
            let mut cmd = Command::new(&self.binary);
            cmd.current_dir(std::env::temp_dir())
                .args(&self.extra_args)
                .arg("-p")
                .arg(&req.user_prompt)
                .arg("-m")
                .arg(&req.model)
                .arg("--output-format")
                .arg("json");
            if let Some(schema) = &req.json_schema {
                cmd.arg("--json-schema").arg(schema.to_string());
            }
            let output = tokio::time::timeout(
                Duration::from_secs(req.timeout_secs),
                cmd.output(),
            )
            .await
            .map_err(|_| JuryError::ProviderFailed {
                provider: self.name.clone(),
                detail: format!("timed out after {}s", req.timeout_secs),
            })?
            .map_err(|e| JuryError::ProviderFailed {
                provider: self.name.clone(),
                detail: format!("failed to spawn {}: {e}", self.binary),
            })?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr);
                return Err(JuryError::ProviderFailed {
                    provider: self.name.clone(),
                    detail: format!("exit {:?}: {}", output.status.code(), &err[..err.len().min(300)]),
                });
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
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

/// Extracts a JSON object from raw model output (stripping markdown fences or CLI envelopes).
pub fn parse_json_object_from_text(raw: &str) -> JuryResult<Value> {
    let trimmed = raw.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        if let Some(inner) = val.get("result").and_then(Value::as_str)
            && let Ok(parsed) = serde_json::from_str::<Value>(inner.trim())
        {
            return Ok(parsed);
        }
        return Ok(val);
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && end > start
    {
        return Ok(serde_json::from_str(&trimmed[start..=end])?);
    }
    Err(JuryError::ProviderFailed {
        provider: "json-parser".to_owned(),
        detail: format!("could not locate JSON object in output: {}", &trimmed[..trimmed.len().min(180)]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
