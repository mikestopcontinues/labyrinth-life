//! Resumable, fail-closed 120-card benchmark runner (`lablife-jury benchmark-panel`) for
//! expanded `gemini-decision-2` PMF/choice evaluation and additional Prompt-v2 critic models
//! (e.g. `gemini-4-neon`, `grok-5-beta` via direct xAI `XAI_API_KEY` or `OpenRouter`).
//!
//! **Development-set caveat:** The 120-card calibration pool is a development set (both `d2-v1`
//! and `d2-exp` rubrics reference stylistic tropes present in it). Promoting `Grok 5` or a future
//! `decision2-v2` rubric requires validation on a fresh blind-rated holdout cohort.

mod checkpoint;
mod types;

pub use types::{
    BENCHMARK_RAW10_FORMULA, BENCHMARK_SCHEMA_VERSION, BenchmarkCardEntry, BenchmarkCheckpoint,
    BenchmarkPanelInput, BenchmarkPanelOutput, CriticVendor, Decision2ExpCardResult,
    ExtraCriticCardResult,
};

use self::checkpoint::{
    ensure_card_entry, flush_checkpoint_on_err, load_or_init_checkpoint, resolve_d2_model_name,
    summarize_counts,
};
use crate::error::{JuryError, JuryResult};
#[cfg(feature = "http")]
use crate::provider::{
    AnthropicJudgeProvider, GeminiDecisionProvider, GeminiJudgeProvider, OpenRouterJudgeProvider,
};
use crate::provider::{
    Decision2ExpandedEvaluation, DecisionRequest, ExpandedDecisionJudgeProvider, JudgeProvider,
    JudgeRequest, MIN_FRONTIER_MAX_TOKENS, build_decision2_expanded_request_body,
};
use crate::rescore::load_rescore_targets_from_pool_json;
use crate::role_eval::{
    SingleCriticEvaluation, validate_critic_eval_scores, write_json_atomically,
};
use crate::role_prompts::{
    SINGLE_CRITIC_SYSTEM_PROMPT, build_single_critic_prompt, single_critic_json_schema,
};
use jiff::Timestamp;
use lablife_core::{Power, fnv1a_64_bytes};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const HASH_PLACEHOLDER: &str = "__BENCHMARK_HASH_PLACEHOLDER__";

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn fnv1a64_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a_64_bytes(bytes))
}

/// Deterministic prompt hash for the expanded `gemini-decision-2` rubric (+ choice flag).
pub fn compute_decision2_exp_prompt_hash(include_choices: bool) -> JuryResult<String> {
    let body = build_decision2_expanded_request_body(
        &DecisionRequest {
            model: String::new(),
            powers: [Power::Logic, Power::Wit],
            flat_name: HASH_PLACEHOLDER.to_owned(),
            timeout_secs: 0,
        },
        include_choices,
    )?;
    let raw = serde_json::to_string(&body)?;
    Ok(fnv1a64_hex(raw.as_bytes()))
}

/// Deterministic prompt hash for the Prompt-v2 single-critic prompt and JSON schema.
pub fn compute_critic_prompt_hash() -> JuryResult<String> {
    let prompt = build_single_critic_prompt([Power::Logic, Power::Wit], HASH_PLACEHOLDER)?;
    let schema = serde_json::to_string(&single_critic_json_schema())?;
    let buf = format!("sys:{SINGLE_CRITIC_SYSTEM_PROMPT}\ncritic:{prompt}\nschema:{schema}\n");
    Ok(fnv1a64_hex(buf.as_bytes()))
}

/// Trait-object-friendly critic call returning `(parsed_json, optional_usage)` so unit tests
/// inject offline mocks identically to HTTP providers.
pub type CriticWithUsageFn = Arc<
    dyn Fn(JudgeRequest) -> crate::provider::BoxFuture<'static, JuryResult<(Value, Option<Value>)>>
        + Send
        + Sync,
>;

/// Injected provider bundle for [`run_benchmark_panel_with_providers`].
#[derive(Default)]
pub struct BenchmarkProviders {
    pub decision2_exp: Option<Arc<dyn ExpandedDecisionJudgeProvider>>,
    pub critics: BTreeMap<(String, String), CriticWithUsageFn>,
}

enum TaskOutcome {
    Decision2Exp {
        role_key: String,
        res: JuryResult<(u64, Decision2ExpCardResult)>,
    },
    ExtraCritic {
        role_key: String,
        model: String,
        res: JuryResult<(u64, ExtraCriticCardResult)>,
    },
}

/// Runs the resumable `benchmark-panel` workflow using injected providers (offline-testable!).
pub async fn run_benchmark_panel_with_providers(
    input: &BenchmarkPanelInput,
    providers: &BenchmarkProviders,
) -> JuryResult<BenchmarkPanelOutput> {
    let started = Instant::now();
    if !input.run_decision2_exp && input.extra_critics.is_empty() {
        return Err(JuryError::InvalidInput(
            "pass --run-decision2-exp and/or at least one --extra-*-model flag".to_owned(),
        ));
    }

    let (pool_hash, mut targets) = load_rescore_targets_from_pool_json(&input.pool_path)?;
    let full_pool_len = targets.len();
    if let Some(lim) = input.limit {
        targets.truncate(lim);
    }

    let d2_model = resolve_d2_model_name(&input.decision2_model);
    let d2_hash = input
        .run_decision2_exp
        .then(|| compute_decision2_exp_prompt_hash(input.include_choices))
        .transpose()?;
    let critic_hash = (!input.extra_critics.is_empty())
        .then(compute_critic_prompt_hash)
        .transpose()?;

    let mut cp = load_or_init_checkpoint(
        input,
        &pool_hash,
        &d2_model,
        d2_hash.as_deref(),
        critic_hash.as_deref(),
        full_pool_len,
    )?;

    let sem = Arc::new(Semaphore::new(input.concurrency.max(1)));
    let mut join_set: JoinSet<TaskOutcome> = JoinSet::new();

    if input.run_decision2_exp && providers.decision2_exp.is_none() {
        return Err(JuryError::ProviderFailed {
            provider: "gemini-decision-2".to_owned(),
            detail: "run_decision2_exp requested but no ExpandedDecisionJudgeProvider configured"
                .to_owned(),
        });
    }

    for target in &targets {
        ensure_card_entry(&mut cp.cards, target);
        let existing = &cp.cards[&target.role_key];

        if input.run_decision2_exp
            && existing.decision2_expanded.is_none()
            && let Some(p) = &providers.decision2_exp
        {
            let sem = Arc::clone(&sem);
            let p = Arc::clone(p);
            let target = target.clone();
            let model = d2_model.clone();
            let include_choices = input.include_choices;
            join_set.spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return TaskOutcome::Decision2Exp {
                        role_key: target.role_key,
                        res: Err(JuryError::ProviderFailed {
                            provider: "benchmark-panel".to_owned(),
                            detail: "semaphore closed".to_owned(),
                        }),
                    };
                };
                let t0 = Instant::now();
                let req = DecisionRequest {
                    model: model.clone(),
                    powers: target.powers,
                    flat_name: target.flat_name,
                    timeout_secs: 90,
                };
                let res = p
                    .evaluate_decision_expanded(&req, include_choices)
                    .await
                    .map(|eval: Decision2ExpandedEvaluation| {
                        let ms = t0.elapsed().as_millis() as u64;
                        (
                            ms,
                            Decision2ExpCardResult {
                                model,
                                include_choices,
                                scored_at: Timestamp::now().to_string(),
                                elapsed_ms: ms,
                                eval,
                            },
                        )
                    });
                TaskOutcome::Decision2Exp {
                    role_key: target.role_key,
                    res,
                }
            });
        }

        for (vendor, model) in &input.extra_critics {
            if existing.extra_critics.contains_key(model) {
                continue;
            }
            let key = (vendor.label().to_owned(), model.clone());
            let Some(critic_fn) = providers.critics.get(&key).cloned() else {
                return Err(JuryError::ProviderFailed {
                    provider: vendor.label().to_owned(),
                    detail: format!("critic provider not configured for model `{model}`"),
                });
            };
            let sem = Arc::clone(&sem);
            let target = target.clone();
            let vendor_label = vendor.label().to_owned();
            let model = model.clone();
            join_set.spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return TaskOutcome::ExtraCritic {
                        role_key: target.role_key,
                        model,
                        res: Err(JuryError::ProviderFailed {
                            provider: "benchmark-panel".to_owned(),
                            detail: "semaphore closed".to_owned(),
                        }),
                    };
                };
                let res = async {
                    let prompt = build_single_critic_prompt(target.powers, &target.flat_name)?;
                    let req = JudgeRequest {
                        model: model.clone(),
                        system_prompt: SINGLE_CRITIC_SYSTEM_PROMPT.to_owned(),
                        user_prompt: prompt,
                        json_schema: Some(single_critic_json_schema()),
                        max_tokens: MIN_FRONTIER_MAX_TOKENS,
                        timeout_secs: 180,
                    };
                    let t0 = Instant::now();
                    let (val, usage) = critic_fn(req).await?;
                    let elapsed_ms = t0.elapsed().as_millis() as u64;
                    let eval: SingleCriticEvaluation = serde_json::from_value(val)?;
                    validate_critic_eval_scores(&eval, &format!("{vendor_label}:{model}"))?;
                    let raw10 =
                        round2(0.55 * eval.labyrinth_wit10 + 0.45 * eval.deck_fit_and_appeal10);
                    Ok((
                        elapsed_ms,
                        ExtraCriticCardResult {
                            model: model.clone(),
                            provider: vendor_label,
                            scored_at: Timestamp::now().to_string(),
                            elapsed_ms,
                            raw10,
                            eval,
                            usage,
                        },
                    ))
                }
                .await;
                TaskOutcome::ExtraCritic {
                    role_key: target.role_key,
                    model,
                    res,
                }
            });
        }
    }

    let mut newly_completed_calls = 0usize;
    let mut failed_this_run = 0usize;
    let mut dirty = 0usize;
    let mut last_flush = Instant::now();
    let flush_every = input.concurrency.clamp(1, 12).max(2);
    let flush_interval = Duration::from_secs(2);

    while !join_set.is_empty() {
        let joined = if dirty > 0 {
            let rem = flush_interval.saturating_sub(last_flush.elapsed());
            tokio::select! {
                j = join_set.join_next() => j,
                () = tokio::time::sleep(rem) => {
                    write_json_atomically(&input.out_path, &cp)?;
                    dirty = 0;
                    last_flush = Instant::now();
                    continue;
                }
            }
        } else {
            join_set.join_next().await
        };
        let Some(outcome) = joined else { break };
        let task_out = match outcome {
            Ok(out) => out,
            Err(join_err) => {
                join_set.abort_all();
                let flush_note = flush_checkpoint_on_err(&input.out_path, &cp, dirty);
                return Err(JuryError::ProviderFailed {
                    provider: "benchmark-panel".to_owned(),
                    detail: format!("task panicked/aborted: {join_err}{flush_note}"),
                });
            }
        };
        match task_out {
            TaskOutcome::Decision2Exp { role_key, res } => {
                let fail_key = format!("{role_key}::decision2-exp");
                match res {
                    Ok((_, card_res)) => {
                        cp.failed_tasks.remove(&fail_key);
                        if let Some(entry) = cp.cards.get_mut(&role_key) {
                            entry.decision2_expanded = Some(card_res);
                        }
                        newly_completed_calls += 1;
                    }
                    Err(err) => {
                        cp.failed_tasks.insert(fail_key, err.to_string());
                        failed_this_run += 1;
                    }
                }
            }
            TaskOutcome::ExtraCritic {
                role_key,
                model,
                res,
            } => {
                let fail_key = format!("{role_key}::{model}");
                match res {
                    Ok((_, card_res)) => {
                        cp.failed_tasks.remove(&fail_key);
                        if let Some(entry) = cp.cards.get_mut(&role_key) {
                            entry.extra_critics.insert(model, card_res);
                        }
                        newly_completed_calls += 1;
                    }
                    Err(err) => {
                        cp.failed_tasks.insert(fail_key, err.to_string());
                        failed_this_run += 1;
                    }
                }
            }
        }
        cp.updated_at = Timestamp::now().to_string();
        dirty += 1;
        if dirty >= flush_every || last_flush.elapsed() >= flush_interval {
            write_json_atomically(&input.out_path, &cp)?;
            dirty = 0;
            last_flush = Instant::now();
        }
    }
    if dirty > 0 || !input.out_path.exists() {
        write_json_atomically(&input.out_path, &cp)?;
    }

    let (d2_done, extras_done) = summarize_counts(&cp, &input.extra_critics);
    if failed_this_run > 0 {
        return Err(JuryError::ProviderFailed {
            provider: "benchmark-panel".to_owned(),
            detail: format!(
                "{failed_this_run} call(s) failed ({newly_completed_calls} succeeded, saved to `{}`); re-run to resume",
                input.out_path.display()
            ),
        });
    }

    Ok(BenchmarkPanelOutput {
        ok: cp.failed_tasks.is_empty(),
        out_path: input.out_path.display().to_string(),
        target_cards: targets.len(),
        decision2_exp_completed: d2_done,
        extra_critic_completed: extras_done,
        newly_completed_calls,
        failed_calls: cp.failed_tasks.len(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// Runs the resumable `benchmark-panel` workflow using live HTTP providers (requires `http` feature).
#[cfg(feature = "http")]
pub async fn run_benchmark_panel(input: &BenchmarkPanelInput) -> JuryResult<BenchmarkPanelOutput> {
    let mut providers = BenchmarkProviders::default();
    if input.run_decision2_exp {
        providers.decision2_exp = Some(Arc::new(GeminiDecisionProvider::from_env()?));
    }
    let need_gemini = input
        .extra_critics
        .iter()
        .any(|(v, _)| *v == CriticVendor::Gemini);
    let need_openrouter = input
        .extra_critics
        .iter()
        .any(|(v, _)| *v == CriticVendor::OpenRouter);
    let need_xai = input
        .extra_critics
        .iter()
        .any(|(v, _)| *v == CriticVendor::Xai);
    let need_anthropic = input
        .extra_critics
        .iter()
        .any(|(v, _)| *v == CriticVendor::Anthropic);

    let gemini_p = need_gemini
        .then(GeminiJudgeProvider::from_env)
        .transpose()?
        .map(Arc::new);
    let openrouter_p = need_openrouter
        .then(OpenRouterJudgeProvider::from_env)
        .transpose()?
        .map(Arc::new);
    let xai_p = need_xai
        .then(OpenRouterJudgeProvider::from_xai_env)
        .transpose()?
        .map(Arc::new);
    let anthropic_p = need_anthropic
        .then(AnthropicJudgeProvider::from_env)
        .transpose()?
        .map(Arc::new);

    for (vendor, model) in &input.extra_critics {
        let key = (vendor.label().to_owned(), model.clone());
        let f: CriticWithUsageFn = match vendor {
            CriticVendor::Gemini => {
                let Some(p) = gemini_p.clone() else {
                    return Err(JuryError::InvalidInput(
                        "gemini provider missing".to_owned(),
                    ));
                };
                Arc::new(move |req| {
                    let p = Arc::clone(&p);
                    Box::pin(async move { p.judge_json_with_usage(&req).await })
                })
            }
            CriticVendor::OpenRouter => {
                let Some(p) = openrouter_p.clone() else {
                    return Err(JuryError::InvalidInput(
                        "openrouter provider missing".to_owned(),
                    ));
                };
                Arc::new(move |req| {
                    let p = Arc::clone(&p);
                    Box::pin(async move { p.judge_json_with_usage(&req).await })
                })
            }
            CriticVendor::Xai => {
                let Some(p) = xai_p.clone() else {
                    return Err(JuryError::InvalidInput("xai provider missing".to_owned()));
                };
                Arc::new(move |req| {
                    let p = Arc::clone(&p);
                    Box::pin(async move { p.judge_json_with_usage(&req).await })
                })
            }
            CriticVendor::Anthropic => {
                let Some(p) = anthropic_p.clone() else {
                    return Err(JuryError::InvalidInput(
                        "anthropic provider missing".to_owned(),
                    ));
                };
                Arc::new(move |req| {
                    let p = Arc::clone(&p);
                    Box::pin(async move { p.judge_json_with_usage(&req).await })
                })
            }
        };
        providers.critics.insert(key, f);
    }

    run_benchmark_panel_with_providers(input, &providers).await
}

/// Stub error when compiled with `--no-default-features`.
#[cfg(not(feature = "http"))]
pub async fn run_benchmark_panel(_input: &BenchmarkPanelInput) -> JuryResult<BenchmarkPanelOutput> {
    Err(JuryError::ProviderFailed {
        provider: "benchmark-panel".to_owned(),
        detail: "compile lablife-jury with default `http` feature for live API benchmarks"
            .to_owned(),
    })
}

/// Helper wrapping a plain [`JudgeProvider`] with `None` usage for mock tests.
#[must_use]
pub fn wrap_critic_no_usage(provider: Arc<dyn JudgeProvider>) -> CriticWithUsageFn {
    Arc::new(move |req| {
        let p = Arc::clone(&provider);
        Box::pin(async move { Ok((p.judge_json(&req).await?, None)) })
    })
}
