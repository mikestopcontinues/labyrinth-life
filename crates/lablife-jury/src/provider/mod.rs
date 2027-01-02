//! Narrow async `JudgeProvider` and `DecisionJudgeProvider` seams supporting HTTP API providers
//! (Anthropic, Gemini, `OpenRouter`, Gemini Decisions), local CLI judges (`grok`), and deterministic
//! offline mocks.

mod cli;
mod decision;
mod decision_expanded;
#[cfg(feature = "http")]
mod http;

pub use cli::CliJudgeProvider;
pub use decision::{
    AGENCY_RUBRIC, DECISION2_AGENCY_INSTRUCTIONS, DECISION2_INPUT_PREAMBLE,
    DECISION2_VOICE_INSTRUCTIONS, DecisionJudgeProvider, DecisionRequest, MockDecisionProvider,
    VOICE_RUBRIC, build_decision2_request_body, extract_decision2_expected_score_1_to_5,
    parse_decision2_response,
};
pub use decision_expanded::{
    AUTHENTIC_WIT_INSTRUCTIONS, AUTHENTIC_WIT_RUBRIC, DECISION2_EXP_INPUT_PREAMBLE,
    Decision2ChoiceAnswer, Decision2ExpandedEvaluation, Decision2ScoreAnswer,
    EMBODIMENT_JOY_INSTRUCTIONS, EMBODIMENT_JOY_RUBRIC, EXPANDED_AGENCY_KEY, EXPANDED_CHOICE_KEYS,
    EXPANDED_SCORE_KEYS, ExpandedDecisionJudgeProvider, PLAYFUL_DELIGHT_INSTRUCTIONS,
    PLAYFUL_DELIGHT_RUBRIC, TABLE_READ_LAUGH_INSTRUCTIONS, TABLE_READ_LAUGH_RUBRIC,
    THEMATIC_FIT_INSTRUCTIONS, THEMATIC_FIT_RUBRIC, build_decision2_expanded_request_body,
    parse_decision2_expanded_response,
};
#[cfg(feature = "http")]
pub use http::{
    AnthropicJudgeProvider, GeminiDecisionProvider, GeminiJudgeProvider, OpenRouterJudgeProvider,
    build_anthropic_request_body, build_openrouter_request_body, ensure_pq_tls_provider,
};

use crate::error::{JuryError, JuryResult};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub const DEFAULT_GROK_MODEL: &str = "grok-4.7";
pub const DEFAULT_GROK5_MODEL: &str = "grok-5-beta";
pub const DEFAULT_XAI_ENDPOINT: &str = "https://api.grok.com/v1/chat/completions";
pub const DEFAULT_FABLE_MODEL: &str = "claude-fable-5-2";
pub const DEFAULT_ASTRA_MODEL: &str = "openai/gpt-6.3-astra";
pub const DEFAULT_CARBON_MODEL: &str = "gemini-4-helium";
pub const DEFAULT_NEON_MODEL: &str = "gemini-4-neon";
pub const DEFAULT_DECISION2_MODEL: &str = "gemini-decision-2";

/// Floor for `max_tokens` / `maxOutputTokens` on frontier reasoning/thinking models
/// (`claude-fable-5-2`, `gemini-4-helium`, `openai/gpt-6.3-astra`) so internal reasoning
/// tokens never starve the JSON response body.
pub const MIN_FRONTIER_MAX_TOKENS: u32 = 4096;

/// Truncates a string to at most `max_chars` Unicode scalar values without panicking on
/// multi-byte UTF-8 boundaries.
pub(crate) fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Builds the Google Gemini `generateContent` JSON request body using `responseJsonSchema`
/// (which supports standard JSON Schema fields like `additionalProperties: false`) and a
/// generous `maxOutputTokens` floor so thinking models (`gemini-4-helium`) emit JSON cleanly.
#[must_use]
pub fn build_gemini_request_body(req: &JudgeRequest) -> Value {
    let mut gen_cfg = json!({
        "responseMimeType": "application/json",
        "maxOutputTokens": req.max_tokens.max(MIN_FRONTIER_MAX_TOKENS),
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
    fn gemini_request_uses_response_json_schema_and_thinking_token_floor() {
        let schema = single_critic_json_schema();
        let req = JudgeRequest {
            model: DEFAULT_CARBON_MODEL.to_owned(),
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
        assert_eq!(gen_cfg["maxOutputTokens"], json!(MIN_FRONTIER_MAX_TOKENS));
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
