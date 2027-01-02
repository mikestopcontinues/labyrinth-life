#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::Power;
use lablife_jury::provider::BoxFuture;
use lablife_jury::{
    CriticPanelConfig, DEFAULT_ASTRA_MODEL, DEFAULT_CARBON_MODEL, DEFAULT_DECISION2_MODEL,
    DEFAULT_FABLE_MODEL, DEFAULT_GROK_MODEL, Decision2SingleEvaluation, DecisionJudgeProvider,
    DecisionRequest, JudgeProvider, JuryError, JuryResult, MockDecisionProvider, MockJudgeProvider,
    PanelModelIds, Rescore120Checkpoint, Rescore120Input, build_decision2_request_body,
    evaluate_single_role_with_providers, parse_decision2_response, run_rescore_120_with_panel,
    write_json_atomically,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::TempDir;

fn test_temp_dir(prefix: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir()
        .expect("create temp dir")
}

#[cfg(feature = "http")]
struct CaptureHttpServer {
    base_url: String,
    captured_requests: Arc<std::sync::Mutex<Vec<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "http")]
impl CaptureHttpServer {
    fn spawn(responses: Vec<(&'static str, &'static str, String)>) -> Self {
        use std::collections::VecDeque;
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let queue = Arc::new(std::sync::Mutex::new(VecDeque::from(responses)));
        let expected = queue.lock().unwrap().len();
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_srv = Arc::clone(&captured);

        let handle = std::thread::spawn(move || {
            for _ in 0..expected {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut raw = Vec::with_capacity(4096);
                let mut buf = [0u8; 4096];
                let mut expected_total: Option<usize> = None;
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if expected_total.is_none()
                        && let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        let hdr = String::from_utf8_lossy(&raw[..end]);
                        let content_len = hdr
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        expected_total = Some(end + 4 + content_len);
                    }
                    if let Some(total) = expected_total
                        && raw.len() >= total
                    {
                        break;
                    }
                }
                captured_srv
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&raw).into_owned());
                let (status, extra_hdr, body) = queue.lock().unwrap().pop_front().unwrap();
                let resp = format!(
                    "HTTP/1.1 {status}\r\n{extra_hdr}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            captured_requests: captured,
            handle: Some(handle),
        }
    }

    fn join(mut self) -> Vec<String> {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.captured_requests.lock().unwrap().clone()
    }
}

#[cfg(feature = "http")]
fn request_json_body(raw_http: &str) -> serde_json::Value {
    let (_, body) = raw_http.split_once("\r\n\r\n").unwrap();
    serde_json::from_str(body).unwrap()
}

#[test]
fn decision2_request_and_pmf_parser_match_wire_contract_and_fail_loud() {
    let req = DecisionRequest {
        model: DEFAULT_DECISION2_MODEL.to_owned(),
        powers: [Power::Brawn, Power::Gusto],
        flat_name: "minotaur jackson".to_owned(),
        timeout_secs: 60,
    };
    let body = build_decision2_request_body(&req).unwrap();
    assert_eq!(body["model"], json!("gemini-decision-2"));
    assert!(
        body["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("minotaur jackson")
    );
    assert_eq!(
        body["questions"]["labyrinth_highbrow_wit"]["criteria"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!(
        body["questions"]["inhabitable_human_agency"]["criteria"]
            .as_array()
            .unwrap()
            .len(),
        5
    );

    // PMF envelope preserves raw probabilities and matches expected 1..=5 score:
    // voice: 0.2*3 + 0.3*4 + 0.5*5 = 4.30 -> score10_equiv = 1 + 2.25*3.3 = 8.425 -> 8.43
    let pmf_env = json!({
        "answers": {
            "labyrinth_highbrow_wit": {
                "score": 1.0,
                "probabilities": { "0": 0.0, "1": 0.0, "2": 0.2, "3": 0.3, "4": 0.5 }
            },
            "inhabitable_human_agency": {
                "probabilities": { "0": 0.0, "1": 0.0, "2": 0.0, "3": 0.25, "4": 0.75 }
            }
        }
    });
    let parsed = parse_decision2_response(&pmf_env).unwrap();
    assert!((parsed.voice1_to5 - 4.3).abs() < 1e-6);
    assert!((parsed.agency1_to5 - 4.75).abs() < 1e-6);
    assert!((parsed.score10_equiv - 8.43).abs() < 1e-6);
    assert_eq!(
        parsed
            .voice_probabilities
            .as_ref()
            .and_then(|m| m.get("4"))
            .copied(),
        Some(0.5)
    );
    assert_eq!(
        parsed
            .agency_probabilities
            .as_ref()
            .and_then(|m| m.get("3"))
            .copied(),
        Some(0.25)
    );

    // Fallback to numeric `score` (0..4 scale) when probability mass is below 0.98
    let score_only_env = json!({
        "answers": {
            "labyrinth_highbrow_wit": { "score": 3.0 },
            "inhabitable_human_agency": { "score": 2.0, "probabilities": { "0": 0.1 } }
        }
    });
    let fallback = parse_decision2_response(&score_only_env).unwrap();
    assert!((fallback.voice1_to5 - 4.0).abs() < 1e-6);
    assert!((fallback.agency1_to5 - 3.0).abs() < 1e-6);
    assert!((fallback.score10_equiv - 7.75).abs() < 1e-6);

    // Missing answers, missing score+PMF, out-of-range scores, or negative PMF weights must fail loudly
    assert!(parse_decision2_response(&json!({})).is_err());
    assert!(
        parse_decision2_response(&json!({
            "answers": { "labyrinth_highbrow_wit": {}, "inhabitable_human_agency": { "score": 2.0 } }
        }))
        .is_err()
    );
    assert!(
        parse_decision2_response(&json!({
            "answers": { "labyrinth_highbrow_wit": { "score": 100.0 }, "inhabitable_human_agency": { "score": 2.0 } }
        }))
        .is_err()
    );
    assert!(
        parse_decision2_response(&json!({
            "answers": {
                "labyrinth_highbrow_wit": { "probabilities": { "0": -0.5, "4": 1.5 } },
                "inhabitable_human_agency": { "score": 2.0 }
            }
        }))
        .is_err()
    );

    // Rule blurb leak check guards Decision2 input
    let leak_req = DecisionRequest {
        model: DEFAULT_DECISION2_MODEL.to_owned(),
        powers: [Power::Logic, Power::Wit],
        flat_name: "guy who loves to swap cards".to_owned(),
        timeout_secs: 60,
    };
    assert!(matches!(
        build_decision2_request_body(&leak_req),
        Err(JuryError::RuleBlurbLeak { .. })
    ));
}

#[cfg(feature = "http")]
#[tokio::test]
async fn frontier_http_providers_handle_thinking_blocks_openrouter_schema_and_decisions() {
    use lablife_jury::{
        AnthropicJudgeProvider, GeminiDecisionProvider, GeminiJudgeProvider, JudgeRequest,
        MIN_FRONTIER_MAX_TOKENS, OpenRouterJudgeProvider,
    };

    let low_max_req = JudgeRequest {
        model: DEFAULT_FABLE_MODEL.to_owned(),
        system_prompt: "sys".to_owned(),
        user_prompt: "usr".to_owned(),
        json_schema: Some(
            json!({ "type": "object", "properties": { "ok": { "type": "boolean" } }, "required": ["ok"], "additionalProperties": false }),
        ),
        max_tokens: 768,
        timeout_secs: 10,
    };

    // 1. Anthropic `claude-fable-5-2`: skips leading `thinking` block, raises max_tokens >= 4096.
    assert_eq!(MIN_FRONTIER_MAX_TOKENS, 4096);
    let anth_srv = CaptureHttpServer::spawn(vec![(
        "200 OK",
        "",
        json!({
            "content": [
                { "type": "thinking", "thinking": "considering humor..." },
                { "type": "text", "text": "{\"ok\":true,\"slot\":\"fable\"}" }
            ]
        })
        .to_string(),
    )]);
    let anth = AnthropicJudgeProvider::new("sk-ant-test")
        .unwrap()
        .with_endpoint(format!("{}/v1/messages", anth_srv.base_url));
    let anth_val = anth.judge_json(&low_max_req).await.unwrap();
    assert_eq!(anth_val["slot"], "fable");
    let anth_reqs = anth_srv.join();
    assert_eq!(
        request_json_body(&anth_reqs[0])["max_tokens"],
        json!(MIN_FRONTIER_MAX_TOKENS)
    );

    // 2. Gemini `gemini-4-helium`: skips `thought: true` part, raises maxOutputTokens >= 4096.
    let gem_req = JudgeRequest {
        model: DEFAULT_CARBON_MODEL.to_owned(),
        ..low_max_req.clone()
    };
    let gem_srv = CaptureHttpServer::spawn(vec![(
        "200 OK",
        "",
        json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "text": "internal scratchpad {\"bad\":true}", "thought": true },
                        { "text": "{\"ok\":true,\"slot\":\"helium\"}" }
                    ]
                }
            }]
        })
        .to_string(),
    )]);
    let gem = GeminiJudgeProvider::new("gm-test")
        .unwrap()
        .with_base_url(format!("{}/v1beta/models", gem_srv.base_url));
    let gem_val = gem.judge_json(&gem_req).await.unwrap();
    assert_eq!(gem_val["slot"], "helium");
    let gem_reqs = gem_srv.join();
    assert_eq!(
        request_json_body(&gem_reqs[0])["generationConfig"]["maxOutputTokens"],
        json!(MIN_FRONTIER_MAX_TOKENS)
    );

    // 3. OpenRouter `openai/gpt-6.3-astra`: Bearer auth, strict json_schema, retries 429, never retries 400.
    let or_req = JudgeRequest {
        model: DEFAULT_ASTRA_MODEL.to_owned(),
        ..low_max_req
    };
    let or_srv = CaptureHttpServer::spawn(vec![
        (
            "429 Too Many Requests",
            "Retry-After: 0\r\n",
            r#"{"error":"rate_limit"}"#.to_owned(),
        ),
        (
            "200 OK",
            "",
            json!({
                "choices": [{ "message": { "content": "{\"ok\":true,\"slot\":\"astra\"}" } }]
            })
            .to_string(),
        ),
    ]);
    let or_provider = OpenRouterJudgeProvider::new("or-secret-test")
        .unwrap()
        .with_endpoint(format!("{}/api/v1/chat/completions", or_srv.base_url))
        .with_retry_base_delay_ms(5);
    let or_val = or_provider.judge_json(&or_req).await.unwrap();
    assert_eq!(or_val["slot"], "astra");
    let or_reqs = or_srv.join();
    assert_eq!(or_reqs.len(), 2);
    assert!(
        or_reqs[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer or-secret-test")
    );
    let or_body = request_json_body(&or_reqs[0]);
    assert_eq!(or_body["model"], json!(DEFAULT_ASTRA_MODEL));
    assert_eq!(or_body["max_tokens"], json!(MIN_FRONTIER_MAX_TOKENS));
    assert_eq!(or_body["response_format"]["type"], json!("json_schema"));
    assert_eq!(
        or_body["response_format"]["json_schema"]["strict"],
        json!(true)
    );

    // 4. Gemini Decisions `gemini-decision-2`: x-goog-api-key header + PMF output.
    let d2_srv = CaptureHttpServer::spawn(vec![(
        "200 OK",
        "",
        json!({
            "answers": {
                "labyrinth_highbrow_wit": {
                    "probabilities": { "0": 0.0, "1": 0.1, "2": 0.2, "3": 0.4, "4": 0.3 }
                },
                "inhabitable_human_agency": {
                    "probabilities": { "0": 0.0, "1": 0.0, "2": 0.0, "3": 0.2, "4": 0.8 }
                }
            }
        })
        .to_string(),
    )]);
    let d2_provider = GeminiDecisionProvider::new("gm-dec-key")
        .unwrap()
        .with_endpoint(format!("{}/v1beta/decisions", d2_srv.base_url));
    let d2_res = d2_provider
        .evaluate_decision(&DecisionRequest {
            model: DEFAULT_DECISION2_MODEL.to_owned(),
            powers: [Power::Brawn, Power::Gusto],
            flat_name: "minotaur jackson".to_owned(),
            timeout_secs: 10,
        })
        .await
        .unwrap();
    assert!((d2_res.voice1_to5 - 3.9).abs() < 1e-6);
    assert!((d2_res.agency1_to5 - 4.8).abs() < 1e-6);
    let d2_reqs = d2_srv.join();
    assert!(
        d2_reqs[0]
            .to_ascii_lowercase()
            .contains("x-goog-api-key: gm-dec-key")
    );
}

#[tokio::test]
async fn evaluate_single_role_uses_real_decision2_provider_not_synthetic_proxy() {
    let critic_json = json!({
        "note": "high scores from text critics",
        "labyrinthWit10": 9.8,
        "deckFitAndAppeal10": 9.6,
        "inhabitableAgency10": 9.9,
        "ontology": "human_vocational_aspirational",
        "worldLayer": "life_navigation_metaphor",
        "register": "deadpan_meta_restraint",
        "humanDomain": "commerce_hustle",
        "comedicDevice": "self_detonating_oxymoron"
    });
    let g = MockJudgeProvider::new("grok", critic_json.clone());
    let f = MockJudgeProvider::new("fable", critic_json.clone());
    let a = MockJudgeProvider::new("astra", critic_json.clone());
    let c = MockJudgeProvider::new("carbon", critic_json);
    let d2 = MockDecisionProvider::new(
        "decision2-real",
        Decision2SingleEvaluation {
            voice1_to5: 1.5,
            agency1_to5: 2.0,
            score10_equiv: 2.13,
            voice_probabilities: Some(BTreeMap::from([
                ("0".to_owned(), 0.5),
                ("1".to_owned(), 0.5),
            ])),
            agency_probabilities: None,
        },
    );
    let panel = evaluate_single_role_with_providers(
        [Power::Logic, Power::Wit],
        "a real decision2 test",
        (&g, DEFAULT_GROK_MODEL),
        (&f, DEFAULT_FABLE_MODEL),
        (&a, DEFAULT_ASTRA_MODEL),
        (&c, DEFAULT_CARBON_MODEL),
        (&d2, DEFAULT_DECISION2_MODEL),
    )
    .await
    .unwrap();
    // Synthetic proxy would have produced ~9.7; real provider MUST pass through 2.13 verbatim!
    assert_eq!(panel.decision2.voice1_to5, 1.5);
    assert_eq!(panel.decision2.agency1_to5, 2.0);
    assert_eq!(panel.decision2.score10_equiv, 2.13);
    assert_eq!(panel.panel_models, Some(PanelModelIds::legacy_five()));
}

struct FlakyOnceDecisionProvider {
    fail_once: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

impl DecisionJudgeProvider for FlakyOnceDecisionProvider {
    fn provider_name(&self) -> &'static str {
        "flaky-decision2"
    }

    fn evaluate_decision<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, JuryResult<Decision2SingleEvaluation>> {
        let fail_once = Arc::clone(&self.fail_once);
        let calls = Arc::clone(&self.calls);
        let target = req.flat_name.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            if target == "role b" && fail_once.swap(false, Ordering::SeqCst) {
                return Err(JuryError::ProviderFailed {
                    provider: "flaky-decision2".to_owned(),
                    detail: "simulated transient outage".to_owned(),
                });
            }
            Ok(Decision2SingleEvaluation {
                voice1_to5: 4.0,
                agency1_to5: 4.5,
                score10_equiv: 7.75,
                voice_probabilities: None,
                agency_probabilities: None,
            })
        })
    }
}

#[tokio::test]
async fn rescore_120_handles_duplicate_card_ids_resumes_atomically_and_merges_sources() {
    let tmp = test_temp_dir("lablife-rescore-120");
    let pool_path = tmp.path().join("pool.json");
    let base_path = tmp.path().join("base.json");
    let out_path = tmp.path().join("recalibration-v2-raw-120.json");

    // Pool has 3 roles sharing only 2 cardIds (`base-001` appears twice!)
    write_json_atomically(
        &pool_path,
        &json!({
            "poolId": "test-pool",
            "roles": [
                { "roleKey": "base-001::role a", "cardId": "base-001", "powers": ["brawn", "command"], "flatName": "role a", "printName": "role a" },
                { "roleKey": "base-001::role b", "cardId": "base-001", "powers": ["brawn", "command"], "flatName": "role b", "printName": "role b" },
                { "roleKey": "base-002::role c", "cardId": "base-002", "powers": ["logic", "wit"], "flatName": "role c", "printName": "role c" }
            ]
        }),
    )
    .unwrap();

    // Base overlaps `base-001::role a` and adds `base-003::role d` -> union = 4 unique roleKeys.
    write_json_atomically(
        &base_path,
        &json!({
            "version": 1,
            "roles": [
                { "id": "base-001", "powers": ["brawn", "command"], "name": "role a", "canon": true },
                { "id": "base-003", "powers": ["faith", "luck"], "name": "role d", "canon": true }
            ]
        }),
    )
    .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let fail_once = Arc::new(AtomicBool::new(true));
    let stub = |name: &str| -> Arc<dyn JudgeProvider> {
        Arc::new(MockJudgeProvider::new(
            name,
            json!({
                "note": "ok",
                "labyrinthWit10": 8.0,
                "deckFitAndAppeal10": 7.5,
                "inhabitableAgency10": 8.5,
                "ontology": "human_vocational_aspirational",
                "worldLayer": "life_navigation_metaphor",
                "register": "deadpan_meta_restraint",
                "humanDomain": "commerce_hustle",
                "comedicDevice": "self_detonating_oxymoron"
            }),
        ))
    };
    let panel = Arc::new(CriticPanelConfig {
        fable: (stub("fable"), DEFAULT_FABLE_MODEL.to_owned()),
        astra: (stub("astra"), DEFAULT_ASTRA_MODEL.to_owned()),
        decision2: (
            Arc::new(FlakyOnceDecisionProvider {
                fail_once: Arc::clone(&fail_once),
                calls: Arc::clone(&calls),
            }),
            DEFAULT_DECISION2_MODEL.to_owned(),
        ),
    });

    // Run 1: pool fails on `role b`, saves `role a` and `role c` atomically!
    let pool_input = Rescore120Input {
        roles_path: base_path.clone(),
        pool_path: Some(pool_path.clone()),
        out_path: out_path.clone(),
        limit: None,
        concurrency: 2,
        mock_panel: false,
    };
    let err = run_rescore_120_with_panel(&pool_input, Arc::clone(&panel))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("1 card(s) failed"));
    let ckpt1: Rescore120Checkpoint =
        serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(ckpt1.completed_count, 2);
    assert!(ckpt1.cards.contains_key("base-001::role a"));
    assert!(ckpt1.cards.contains_key("base-002::role c"));
    assert!(ckpt1.failed_cards.contains_key("base-001::role b"));
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    // Run 2: resume retries ONLY `role b` (1 API call, skips 2 existing).
    let out2 = run_rescore_120_with_panel(&pool_input, Arc::clone(&panel))
        .await
        .unwrap();
    assert_eq!(out2.skipped_existing_count, 2);
    assert_eq!(out2.newly_scored_count, 1);
    assert_eq!(out2.completed_count, 3);
    assert_eq!(out2.failed_count, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    // Run 3: top up `base.json` into SAME checkpoint -> skips overlapping `role a`, scores ONLY `role d` (union = 4).
    let base_input = Rescore120Input {
        roles_path: base_path.clone(),
        pool_path: None,
        out_path: out_path.clone(),
        limit: None,
        concurrency: 2,
        mock_panel: false,
    };
    let out3 = run_rescore_120_with_panel(&base_input, Arc::clone(&panel))
        .await
        .unwrap();
    assert_eq!(out3.skipped_existing_count, 1);
    assert_eq!(out3.newly_scored_count, 1);
    assert_eq!(out3.completed_count, 4);
    assert_eq!(out3.total_target_cards, 4);
    assert_eq!(calls.load(Ordering::SeqCst), 5);

    let final_ckpt: Rescore120Checkpoint =
        serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(final_ckpt.sources.len(), 2);
    assert_eq!(final_ckpt.panel_models, PanelModelIds::frontier());

    // Mixing mock into live checkpoint fails loudly!
    let mock_input = Rescore120Input {
        mock_panel: true,
        ..base_input
    };
    let mix_err = run_rescore_120_with_panel(&mock_input, Arc::new(CriticPanelConfig::mock()))
        .await
        .unwrap_err();
    assert!(mix_err.to_string().contains("refusing to mix"));
}

#[cfg(feature = "http")]
#[tokio::test]
async fn xai_provider_uses_official_api_x_ai_endpoint_and_bearer_auth() {
    use lablife_jury::provider::{DEFAULT_XAI_ENDPOINT, JudgeRequest, OpenRouterJudgeProvider};

    assert_eq!(DEFAULT_XAI_ENDPOINT, "https://api.x.ai/v1/chat/completions");
    let default_xai = OpenRouterJudgeProvider::from_xai_key("xai-secret-test").unwrap();
    assert_eq!(default_xai.endpoint(), DEFAULT_XAI_ENDPOINT);
    assert_eq!(default_xai.provider_name(), "xai");

    let srv = CaptureHttpServer::spawn(vec![(
        "200 OK",
        "",
        json!({
            "choices": [{ "message": { "content": "{\"ok\":true,\"slot\":\"grok5\"}" } }],
            "usage": { "prompt_tokens": 321, "completion_tokens": 45 }
        })
        .to_string(),
    )]);
    let xai = default_xai.with_endpoint(format!("{}/v1/chat/completions", srv.base_url));
    let req = JudgeRequest {
        model: "grok-5-beta".to_owned(),
        system_prompt: "sys".to_owned(),
        user_prompt: "user".to_owned(),
        json_schema: None,
        max_tokens: 512,
        timeout_secs: 10,
    };
    let (val, usage) = xai.judge_json_with_usage(&req).await.unwrap();
    assert_eq!(val["slot"], "grok5");
    assert_eq!(usage.unwrap()["prompt_tokens"], 321);
    let reqs = srv.join();
    assert_eq!(reqs.len(), 1);
    let first_line = reqs[0].lines().next().unwrap_or("");
    assert!(
        first_line.starts_with("POST /v1/chat/completions "),
        "unexpected request line: {first_line}"
    );
    assert!(
        reqs[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer xai-secret-test")
    );
}
