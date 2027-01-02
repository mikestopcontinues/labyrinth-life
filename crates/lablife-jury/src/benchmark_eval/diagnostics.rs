//! Choice-tag agreement audit, cross-vendor token/latency usage summaries, and report formatting.

use super::types::{BenchmarkReport, ChoiceTagAgreementRow, UsageStatsSummary};
use crate::benchmark::BenchmarkCheckpoint;
use crate::benchmark_eval_math::round4;
use crate::provider::EXPANDED_CHOICE_KEYS;
use crate::recalibrate::RecalibratePoolEntry;
use crate::rescore::Rescore120Checkpoint;
use crate::role_eval::{CRITIC_PRIORITY_ORDER, SingleCriticEvaluation, majority_vote_slice};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

fn critic_tag_value(ev: &SingleCriticEvaluation, key: &str) -> Option<String> {
    let v = match key {
        "ontology" => serde_json::to_value(ev.ontology).ok()?,
        "world_layer" => serde_json::to_value(ev.world_layer).ok()?,
        "register" => serde_json::to_value(ev.register).ok()?,
        "human_domain" => serde_json::to_value(ev.human_domain).ok()?,
        _ => serde_json::to_value(ev.comedic_device).ok()?,
    };
    v.as_str().map(ToOwned::to_owned)
}

pub(super) fn build_choice_tag_audit(
    items: &[RecalibratePoolEntry],
    v4_raw: &BenchmarkCheckpoint,
    v3_raw: &Rescore120Checkpoint,
) -> BTreeMap<String, ChoiceTagAgreementRow> {
    let mut out = BTreeMap::new();
    let all_have_choices = items.iter().all(|it| {
        v4_raw.cards[&it.role_key]
            .decision2_expanded
            .as_ref()
            .is_some_and(|d| !d.eval.choices.is_empty())
    });
    if !all_have_choices {
        return out;
    }
    for ck in EXPANDED_CHOICE_KEYS {
        let (mut mp, mut pool_n, mut mm, mut mf, mut conf_sum, mut ans_n) =
            (0usize, 0usize, 0usize, 0usize, 0.0, 0usize);
        for it in items {
            let Some(ans) = v4_raw.cards[&it.role_key]
                .decision2_expanded
                .as_ref()
                .and_then(|d| d.eval.choices.get(ck))
            else {
                continue;
            };
            ans_n += 1;
            conf_sum += ans.confidence.unwrap_or(0.0);
            let top = ans.top_choice.as_str();
            let pool_val = match ck {
                "ontology" => it.ontology.as_deref(),
                "world_layer" => it.world_layer.as_deref(),
                "register" => it.register.as_deref(),
                _ => None,
            };
            if let Some(pv) = pool_val {
                pool_n += 1;
                if pv == top {
                    mp += 1;
                }
            }
            let p = &v3_raw.cards[&it.role_key].panel;
            if critic_tag_value(&p.fable, ck).as_deref() == Some(top) {
                mf += 1;
            }
            let votes: Vec<String> = CRITIC_PRIORITY_ORDER
                .iter()
                .filter_map(|name| {
                    let ev = match *name {
                        "fable" => Some(&p.fable),
                        "astra" => Some(&p.astra),
                        "carbon" => p.carbon.as_ref(),
                        "grok" => p.grok.as_ref(),
                        _ => None,
                    }?;
                    critic_tag_value(ev, ck)
                })
                .collect();
            let vote_refs: Vec<&str> = votes.iter().map(String::as_str).collect();
            if majority_vote_slice(&vote_refs) == Some(top) {
                mm += 1;
            }
        }
        let denom = ans_n.max(1) as f64;
        out.insert(
            ck.to_owned(),
            ChoiceTagAgreementRow {
                agree_pool_pct: (pool_n > 0).then(|| round4((mp as f64) * 100.0 / (pool_n as f64))),
                agree_v3_majority_pct: round4((mm as f64) * 100.0 / denom),
                agree_fable_pct: round4((mf as f64) * 100.0 / denom),
                mean_confidence: round4(conf_sum / denom),
            },
        );
    }
    out
}

fn extract_usage_tokens(usage: Option<&Value>) -> (u64, u64, u64) {
    let Some(u) = usage else {
        return (0, 0, 0);
    };
    let in_tok = u
        .get("total_input_tokens")
        .or_else(|| u.get("promptTokenCount"))
        .or_else(|| u.get("prompt_tokens"))
        .or_else(|| u.get("input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let out_tok = u
        .get("candidatesTokenCount")
        .or_else(|| u.get("completion_tokens"))
        .or_else(|| u.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reason_tok = u
        .get("thoughtsTokenCount")
        .or_else(|| {
            u.get("completion_tokens_details")
                .and_then(|d| d.get("reasoning_tokens"))
        })
        .and_then(Value::as_u64)
        .unwrap_or(0);
    (in_tok, out_tok, reason_tok)
}

fn median_ms(mut xs: Vec<u64>) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.sort_unstable();
    let mid = xs.len() / 2;
    if xs.len().is_multiple_of(2) {
        f64::midpoint(xs[mid - 1] as f64, xs[mid] as f64)
    } else {
        xs[mid] as f64
    }
}

pub(super) fn build_usage_summary(
    items: &[RecalibratePoolEntry],
    v4_raw: &BenchmarkCheckpoint,
    extra_names: &[String],
) -> BTreeMap<String, UsageStatsSummary> {
    let mut usage_summary = BTreeMap::new();
    let d2_lats: Vec<u64> = items
        .iter()
        .filter_map(|it| {
            v4_raw.cards[&it.role_key]
                .decision2_expanded
                .as_ref()
                .map(|d| d.elapsed_ms)
        })
        .collect();
    let (mut d2_in, mut d2_out, mut d2_r) = (0u64, 0u64, 0u64);
    for it in items {
        let u = v4_raw.cards[&it.role_key]
            .decision2_expanded
            .as_ref()
            .and_then(|d| d.eval.usage.as_ref());
        let (a, b, r) = extract_usage_tokens(u);
        d2_in += a;
        d2_out += b;
        d2_r += r;
    }
    usage_summary.insert(
        "decision2-expanded".to_owned(),
        UsageStatsSummary {
            n: d2_lats.len(),
            mean_elapsed_ms: round4(
                d2_lats.iter().sum::<u64>() as f64 / (d2_lats.len().max(1) as f64),
            ),
            median_elapsed_ms: round4(median_ms(d2_lats)),
            total_input_tokens: d2_in,
            total_output_tokens: d2_out,
            total_reasoning_tokens: d2_r,
        },
    );
    for m in extra_names {
        let lats: Vec<u64> = items
            .iter()
            .map(|it| v4_raw.cards[&it.role_key].extra_critics[m].elapsed_ms)
            .collect();
        let (mut ti, mut to, mut tr) = (0u64, 0u64, 0u64);
        for it in items {
            let u = v4_raw.cards[&it.role_key].extra_critics[m].usage.as_ref();
            let (a, b, r) = extract_usage_tokens(u);
            ti += a;
            to += b;
            tr += r;
        }
        usage_summary.insert(
            m.clone(),
            UsageStatsSummary {
                n: lats.len(),
                mean_elapsed_ms: round4(
                    lats.iter().sum::<u64>() as f64 / (lats.len().max(1) as f64),
                ),
                median_elapsed_ms: round4(median_ms(lats)),
                total_input_tokens: ti,
                total_output_tokens: to,
                total_reasoning_tokens: tr,
            },
        );
    }
    usage_summary
}

#[must_use]
pub fn format_benchmark_report_summary(rep: &BenchmarkReport) -> String {
    let mut out = String::with_capacity(2048);
    let _ = writeln!(
        out,
        "benchmark-report ({} items, {} groups, cohort={}, draws={}, seed={})",
        rep.n_items, rep.n_groups, rep.evaluation_cohort, rep.bootstrap_draws, rep.bootstrap_seed
    );
    let _ = writeln!(
        out,
        "{:<24} {:>7} {:>7} {:>7} {:>7} {:>6} {:>6}",
        "Model", "Pooled", "Strat", "cT(50)", "cF(70)", "Rho", "RMSE"
    );
    for m in rep.models.values() {
        let _ = writeln!(
            out,
            "{:<24} {:>6.2}% {:>6.2}% {:>6.2}% {:>6.2}% {:>6.3} {:>6.3}",
            m.name,
            m.loco_conc_pct.unwrap_or(0.0),
            m.within_stratum_conc_pct.unwrap_or(0.0),
            m.canon_true.conc_pct.unwrap_or(0.0),
            m.canon_false.conc_pct.unwrap_or(0.0),
            m.loco_spearman,
            m.loco_rmse
        );
    }
    let _ = writeln!(out, "\nPaired group-clustered bootstrap contrasts:");
    for c in &rep.paired_contrasts {
        let ci = c.conc.ci95.map_or_else(
            || "n/a".to_owned(),
            |[lo, hi]| format!("[{lo:+.2}, {hi:+.2}]"),
        );
        let sci = c.within_stratum_conc.ci95.map_or_else(
            || "n/a".to_owned(),
            |[lo, hi]| format!("[{lo:+.2}, {hi:+.2}]"),
        );
        let _ = writeln!(
            out,
            "  {}\n    dConc={:+.2} pp {} p={:.4} | dStrat={:+.2} pp {} p={:.4} | cT={:+.2} pp | cF={:+.2} pp | dRMSE={:+.4}",
            c.label,
            c.conc.delta,
            ci,
            c.conc.p_two_sided.unwrap_or(1.0),
            c.within_stratum_conc.delta,
            sci,
            c.within_stratum_conc.p_two_sided.unwrap_or(1.0),
            c.canon_true_conc.delta,
            c.canon_false_conc.delta,
            c.rmse.delta
        );
    }
    out
}
