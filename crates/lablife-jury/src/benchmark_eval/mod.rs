//! Committed pure-Rust nested Leave-One-Card-Group-Out (LOCO) v4 benchmark report generator
//! (`lablife-jury benchmark-report`), recording SHA-256 input provenance, bootstrap parameters,
//! exact `d2-v1 + fable` vs fixed-weight development-pool `baseline-3w` and vs nested 5-model v3
//! paired contrasts, and honest development-set framing.

mod diagnostics;
mod fit;
mod types;

pub use diagnostics::format_benchmark_report_summary;
pub use types::{
    BENCHMARK_LAMBDA_GRID, BenchmarkModelSummary, BenchmarkReport, BenchmarkReportInput,
    CategoryResidualRow, ChoiceTagAgreementRow, DEFAULT_BOOTSTRAP_DRAWS, DEFAULT_BOOTSTRAP_SEED,
    InputFileProvenance, StratumMetrics, UsageStatsSummary,
};

use self::diagnostics::{build_choice_tag_audit, build_usage_summary};
use self::fit::{CohortData, ModelMeta, fit_nested_model, summarize_oof};
use self::types::FittedModel;
use crate::benchmark::BenchmarkCheckpoint;
use crate::benchmark_eval_math::{
    ALVARO_WEIGHT, ContrastEvalArrays, DEFAULT_MIN_PAIR_HUMAN_DIFF, MIKE_WEIGHT,
    PairedBootstrapContrast, group_bootstrap_paired, pairwise_concordance, pearson_r, round4,
};
use crate::calibration::HumanRoleRatingsStore;
use crate::error::{JuryError, JuryResult};
use crate::provider::EXPANDED_SCORE_KEYS;
use crate::recalibrate::RecalibratePoolFile;
use crate::rescore::{Rescore120Checkpoint, score_panel_raw10};
use crate::role_eval::write_json_atomically;
use crate::sha256::sha256_hex;
use jiff::Timestamp;
use lablife_audience::judge_calibration::{
    HumanRaterLabel, JudgeCalibrationConfig, JudgeItemScore, RaterAlignMode,
    try_fit_loco_judge_calibration,
};
use lablife_core::fnv1a_64_bytes;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn read_with_hashes<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> JuryResult<(T, InputFileProvenance, String)> {
    let bytes = std::fs::read(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let sha256 = sha256_hex(&bytes);
    let fnv1a64 = format!("{:016x}", fnv1a_64_bytes(&bytes));
    let parsed: T = serde_json::from_slice(&bytes)?;
    Ok((
        parsed,
        InputFileProvenance {
            path: path.display().to_string(),
            sha256,
            bytes: bytes.len(),
        },
        fnv1a64,
    ))
}

/// Runs the committed Rust nested LOCO v4 benchmark report (with fixed-weight dev-pool
/// `baseline-3w` contrast) and writes JSON atomically.
pub fn run_benchmark_report(input: &BenchmarkReportInput) -> JuryResult<BenchmarkReport> {
    let (v4_raw, prov_v4, _): (BenchmarkCheckpoint, _, _) = read_with_hashes(&input.v4_raw_path)?;
    let (v3_raw, prov_v3, _): (Rescore120Checkpoint, _, _) = read_with_hashes(&input.v3_raw_path)?;
    let (pool, prov_pool, pool_fnv1a64): (RecalibratePoolFile, _, _) =
        read_with_hashes(&input.pool_path)?;
    let (ratings, prov_ratings, _): (HumanRoleRatingsStore, _, _) =
        read_with_hashes(&input.ratings_path)?;
    if v3_raw.is_mock {
        return Err(JuryError::InvalidInput(format!(
            "refusing to generate benchmark-report from mock v3 checkpoint `{}`",
            input.v3_raw_path.display()
        )));
    }
    if v4_raw.is_mock {
        return Err(JuryError::InvalidInput(format!(
            "refusing to generate benchmark-report from mock v4 checkpoint `{}`",
            input.v4_raw_path.display()
        )));
    }
    if v4_raw.pool_fnv1a64 != pool_fnv1a64 {
        return Err(JuryError::InvalidInput(format!(
            "v4 raw checkpoint poolFnv1a64 `{}` does not match pool `{}` (`{pool_fnv1a64}`)",
            v4_raw.pool_fnv1a64,
            input.pool_path.display()
        )));
    }

    let mut r_by_key: BTreeMap<&str, BTreeMap<&str, f64>> = BTreeMap::new();
    for entry in &ratings.ratings {
        r_by_key
            .entry(entry.role_key.as_str())
            .or_default()
            .insert(entry.rater_slug.as_str(), f64::from(entry.rating1_to5));
    }

    let mut items = pool.roles.clone();
    items.sort_by(|a, b| a.role_key.cmp(&b.role_key));
    let n = items.len();
    if n < 3 {
        return Err(JuryError::InvalidInput(format!(
            "benchmark-report requires >= 3 pool items, got {n}"
        )));
    }

    let mut group_ids = Vec::with_capacity(n);
    let mut canon = Vec::with_capacity(n);
    let mut registers = Vec::with_capacity(n);
    let mut mike = Vec::with_capacity(n);
    let mut alvaro = Vec::with_capacity(n);
    let mut raw_y = Vec::with_capacity(n);
    let mut d2_v1 = Vec::with_capacity(n);
    let mut fable = Vec::with_capacity(n);
    let mut astra = Vec::with_capacity(n);
    let mut helium = Vec::with_capacity(n);
    let mut grok47 = Vec::with_capacity(n);
    let mut d2_exp_eq = Vec::with_capacity(n);
    let mut d2_exp_cols: Vec<Vec<f64>> = vec![Vec::with_capacity(n); EXPANDED_SCORE_KEYS.len()];

    let mut extra_intersection: Option<BTreeSet<String>> = None;
    for item in &items {
        let rk = item.role_key.as_str();
        let v3c = v3_raw.cards.get(rk).ok_or_else(|| {
            JuryError::InvalidInput(format!("role `{rk}` missing from v3 raw checkpoint"))
        })?;
        let v4c = v4_raw.cards.get(rk).ok_or_else(|| {
            JuryError::InvalidInput(format!("role `{rk}` missing from v4 raw checkpoint"))
        })?;
        let d2e = v4c.decision2_expanded.as_ref().ok_or_else(|| {
            JuryError::InvalidInput(format!("role `{rk}` missing decision2Expanded in v4 raw"))
        })?;
        let rmap = r_by_key
            .get(rk)
            .ok_or_else(|| JuryError::InvalidInput(format!("role `{rk}` missing human ratings")))?;
        let mv = *rmap
            .get("mike")
            .ok_or_else(|| JuryError::InvalidInput(format!("role `{rk}` missing mike rating")))?;
        let av = *rmap
            .get("alvaro")
            .ok_or_else(|| JuryError::InvalidInput(format!("role `{rk}` missing alvaro rating")))?;
        let r10 = score_panel_raw10(&v3c.panel);
        let gv = r10.grok.ok_or_else(|| {
            JuryError::InvalidInput(format!("role `{rk}` missing legacy grok score in v3 raw"))
        })?;
        let cv = r10.carbon.ok_or_else(|| {
            JuryError::InvalidInput(format!("role `{rk}` missing legacy carbon score in v3 raw"))
        })?;

        group_ids.push(item.card_id.clone());
        canon.push(item.is_canonical_original);
        registers.push(
            item.register
                .clone()
                .unwrap_or_else(|| "unknown".to_owned()),
        );
        mike.push(mv);
        alvaro.push(av);
        raw_y.push(MIKE_WEIGHT * mv + ALVARO_WEIGHT * av);
        d2_v1.push(r10.decision2);
        fable.push(r10.fable);
        astra.push(r10.astra);
        helium.push(cv);
        grok47.push(gv);
        d2_exp_eq.push(d2e.eval.equal_mean_1_to5);
        for (j, key) in EXPANDED_SCORE_KEYS.iter().enumerate() {
            let score = d2e.eval.scores.get(*key).ok_or_else(|| {
                JuryError::InvalidInput(format!("role `{rk}` missing d2-exp score `{key}`"))
            })?;
            d2_exp_cols[j].push(score.expected1_to5);
        }
        let card_extras: BTreeSet<String> = v4c.extra_critics.keys().cloned().collect();
        extra_intersection = Some(match extra_intersection {
            None => card_extras,
            Some(prev) => prev.intersection(&card_extras).cloned().collect(),
        });
    }

    let extra_names: Vec<String> = extra_intersection.unwrap_or_default().into_iter().collect();
    let mut extras: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for m in &extra_names {
        let mut col = Vec::with_capacity(n);
        for item in &items {
            col.push(v4_raw.cards[&item.role_key].extra_critics[m].raw10);
        }
        extras.insert(m.clone(), col);
    }

    let mut fold_map: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, gid) in group_ids.iter().enumerate() {
        fold_map.entry(gid.as_str()).or_default().push(i);
    }
    let folds: Vec<Vec<usize>> = fold_map.into_values().collect();
    let c = CohortData {
        group_ids: &group_ids,
        folds: &folds,
        raw_y: &raw_y,
        mike: &mike,
        alvaro: &alvaro,
        canon: &canon,
        registers: &registers,
    };

    // Exact nested 5-model v3 baseline via `lablife_audience::judge_calibration` (M8 parity).
    let v3_judge_names = vec![
        "grok-4.7".to_owned(),
        "claude-fable-5-2".to_owned(),
        "openai/gpt-6.3-astra".to_owned(),
        "gemini-4-helium".to_owned(),
        "gemini-decision-2".to_owned(),
    ];
    let v3_items: Vec<JudgeItemScore> = items
        .iter()
        .enumerate()
        .map(|(i, it)| JudgeItemScore {
            item_id: it.role_key.clone(),
            group_id: it.card_id.clone(),
            scores: vec![grok47[i], fable[i], astra[i], helium[i], d2_v1[i]],
            category: it.register.clone(),
            baseline_score: None,
        })
        .collect();
    let v3_labels: Vec<HumanRaterLabel> = ratings
        .ratings
        .iter()
        .map(|r| HumanRaterLabel {
            item_id: r.role_key.clone(),
            rater_id: r.rater_slug.clone(),
            rating: f64::from(r.rating1_to5),
        })
        .collect();
    let mut rater_weights = BTreeMap::new();
    rater_weights.insert("mike".to_owned(), MIKE_WEIGHT);
    rater_weights.insert("alvaro".to_owned(), ALVARO_WEIGHT);
    let v3_cfg = JudgeCalibrationConfig {
        rater_weights,
        align_mode: RaterAlignMode::MeanOffset,
        bootstrap_draws: 0,
        ..JudgeCalibrationConfig::default()
    };
    let v3_rep = try_fit_loco_judge_calibration(&v3_judge_names, &v3_items, &v3_labels, &v3_cfg)?;
    let mut v3_oof_z = vec![0.0; n];
    let mut v3_oof_y = vec![0.0; n];
    let idx_by_key: BTreeMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(i, it)| (it.role_key.as_str(), i))
        .collect();
    for p in &v3_rep.oof_predictions {
        if let Some(&idx) = idx_by_key.get(p.item_id.as_str()) {
            v3_oof_z[idx] = p.oof_blended_z;
            v3_oof_y[idx] = p.oof_rating_pred;
        }
    }
    let v3_nested = summarize_oof(
        ModelMeta {
            name: "nested-v3-5model (lablife-audience)",
            features: v3_judge_names,
            prior_u: vec![0.2; 5],
            inner_cv_criterion: "inner group-CV (concordance, rho, -RMSE)",
            lambda_grid: v3_cfg.lambda_grid.clone(),
            mean_fold_weights: None,
            full_fit_weights: Some(v3_rep.full_fit_weights),
            median_fold_lambda: v3_rep.selected_lambda,
        },
        v3_oof_z,
        v3_oof_y,
        c,
    );

    let mut fitted: BTreeMap<String, FittedModel> = BTreeMap::new();
    fitted.insert("nested-v3-5model".to_owned(), v3_nested);
    fitted.insert(
        "decision2-v1".to_owned(),
        fit_nested_model("decision2-v1", &[&d2_v1], &["decision2-v1"], None, None, c),
    );
    let mut baseline_3w = fit_nested_model(
        "baseline-3w (fixed-weight dev-pool baseline)",
        &[&d2_v1, &fable, &astra],
        &["decision2-v1", "claude-fable-5-2", "openai/gpt-6.3-astra"],
        None,
        Some(&[0.518, 0.357, 0.125]),
        c,
    );
    "none (fixed dev-pool weights 0.518/0.357/0.125; partial in-sample overlap)"
        .clone_into(&mut baseline_3w.summary.inner_cv_criterion);
    fitted.insert("baseline-3w".to_owned(), baseline_3w);
    fitted.insert(
        "claude-fable-5-2".to_owned(),
        fit_nested_model(
            "claude-fable-5-2",
            &[&fable],
            &["claude-fable-5-2"],
            None,
            None,
            c,
        ),
    );
    fitted.insert(
        "openai/gpt-6.3-astra".to_owned(),
        fit_nested_model(
            "openai/gpt-6.3-astra",
            &[&astra],
            &["openai/gpt-6.3-astra"],
            None,
            None,
            c,
        ),
    );
    fitted.insert(
        "gemini-4-helium".to_owned(),
        fit_nested_model(
            "gemini-4-helium",
            &[&helium],
            &["gemini-4-helium"],
            None,
            None,
            c,
        ),
    );
    fitted.insert(
        "grok-4.7".to_owned(),
        fit_nested_model("grok-4.7", &[&grok47], &["grok-4.7"], None, None, c),
    );
    fitted.insert(
        "d2-v1 + fable".to_owned(),
        fit_nested_model(
            "d2-v1 + fable",
            &[&d2_v1, &fable],
            &["decision2-v1", "claude-fable-5-2"],
            Some(vec![0.5, 0.5]),
            None,
            c,
        ),
    );
    fitted.insert(
        "d2-exp-eq".to_owned(),
        fit_nested_model("d2-exp-eq", &[&d2_exp_eq], &["d2-exp-eq"], None, None, c),
    );
    let sub_refs: Vec<&[f64]> = d2_exp_cols.iter().map(Vec::as_slice).collect();
    fitted.insert(
        "d2-exp-5sub".to_owned(),
        fit_nested_model(
            "d2-exp-5sub",
            &sub_refs,
            &EXPANDED_SCORE_KEYS,
            None,
            None,
            c,
        ),
    );
    fitted.insert(
        "d2-exp-eq + fable".to_owned(),
        fit_nested_model(
            "d2-exp-eq + fable",
            &[&d2_exp_eq, &fable],
            &["d2-exp-eq", "claude-fable-5-2"],
            Some(vec![0.5, 0.5]),
            None,
            c,
        ),
    );
    let mut sub_fable_cols = sub_refs.clone();
    sub_fable_cols.push(&fable);
    let mut sub_fable_names: Vec<&str> = EXPANDED_SCORE_KEYS.to_vec();
    sub_fable_names.push("claude-fable-5-2");
    fitted.insert(
        "d2-exp-5sub + fable".to_owned(),
        fit_nested_model(
            "d2-exp-5sub + fable",
            &sub_fable_cols,
            &sub_fable_names,
            Some(vec![0.1, 0.1, 0.1, 0.1, 0.1, 0.5]),
            None,
            c,
        ),
    );

    for (m, col) in &extras {
        fitted.insert(
            m.clone(),
            fit_nested_model(m, &[col], &[m.as_str()], None, None, c),
        );
        fitted.insert(
            format!("d2-v1 + {m}"),
            fit_nested_model(
                &format!("d2-v1 + {m}"),
                &[&d2_v1, col],
                &["decision2-v1", m.as_str()],
                Some(vec![0.5, 0.5]),
                None,
                c,
            ),
        );
        fitted.insert(
            format!("d2-exp-eq + {m}"),
            fit_nested_model(
                &format!("d2-exp-eq + {m}"),
                &[&d2_exp_eq, col],
                &["d2-exp-eq", m.as_str()],
                Some(vec![0.5, 0.5]),
                None,
                c,
            ),
        );
    }

    let cmp = |label: &str, a: &str, b: &str| -> PairedBootstrapContrast {
        let ma = &fitted[a];
        let mb = &fitted[b];
        group_bootstrap_paired(
            label,
            a,
            b,
            ContrastEvalArrays {
                groups: &folds,
                human: &raw_y,
                strata: &canon,
                a_z: &ma.oof_z,
                a_y: &ma.oof_y,
                b_z: &mb.oof_z,
                b_y: &mb.oof_y,
            },
            input.bootstrap_draws,
            input.bootstrap_seed,
        )
    };
    let mut paired_contrasts = vec![
        cmp(
            "[PRIMARY 1] d2-exp-eq vs d2-v1",
            "d2-exp-eq",
            "decision2-v1",
        ),
        cmp(
            "[PRIMARY 2] d2-exp-eq + fable vs baseline-3w",
            "d2-exp-eq + fable",
            "baseline-3w",
        ),
        cmp(
            "[LEAN-PANEL 1] d2-v1 + fable vs baseline-3w",
            "d2-v1 + fable",
            "baseline-3w",
        ),
        cmp(
            "[LEAN-PANEL 2] d2-v1 + fable vs nested-v3-5model (v3 uses audience conc/rho/-RMSE [0.05..64] CV)",
            "d2-v1 + fable",
            "nested-v3-5model",
        ),
    ];
    for m in &extra_names {
        paired_contrasts.push(cmp(
            &format!("[EXPLORATORY] {m} vs gemini-4-helium"),
            m,
            "gemini-4-helium",
        ));
        paired_contrasts.push(cmp(
            &format!("[EXPLORATORY] d2-v1 + {m} vs d2-v1 + fable"),
            &format!("d2-v1 + {m}"),
            "d2-v1 + fable",
        ));
    }

    let mut score_vecs: Vec<(&str, &[f64])> = vec![
        ("d2-v1", &d2_v1),
        ("d2-exp-eq", &d2_exp_eq),
        ("fable", &fable),
        ("astra", &astra),
        ("helium", &helium),
        ("grok-4.7", &grok47),
    ];
    for m in &extra_names {
        score_vecs.push((m.as_str(), &extras[m]));
    }
    let mut score_correlations = BTreeMap::new();
    for &(n1, v1) in &score_vecs {
        let row = score_vecs
            .iter()
            .map(|&(n2, v2)| (n2.to_owned(), round4(pearson_r(v1, v2).unwrap_or(0.0))))
            .collect();
        score_correlations.insert(n1.to_owned(), row);
    }

    let choice_tag_audit = build_choice_tag_audit(&items, &v4_raw, &v3_raw);
    let usage_summary = build_usage_summary(&items, &v4_raw, &extra_names);

    let mut inputs = BTreeMap::new();
    inputs.insert("v4Raw".to_owned(), prov_v4);
    inputs.insert("v3Raw".to_owned(), prov_v3);
    inputs.insert("pool".to_owned(), prov_pool);
    inputs.insert("ratings".to_owned(), prov_ratings);

    let report = BenchmarkReport {
        generated_at: Timestamp::now().to_string(),
        evaluation_cohort: "development_set_120_not_final_holdout".to_owned(),
        development_set_notice: "Both decision2-v1 and decision2-exp rubrics reference stylistic tropes present in this 120-card development pool. Fixed-weight baseline-3w (0.518/0.357/0.125) was derived from lambda=0.25 mean fold weights on this same 120-card pool (partial in-sample overlap, not zero-leakage). nested-v3-5model uses lablife-audience inner group-CV (concordance, rho, -RMSE) on [0.05..64] and reports fullFitWeights (not meanFoldWeights), whereas tuned v4 models use calibrated MSE/RMSE on BENCHMARK_LAMBDA_GRID. Promote Grok 5 or decision2-v2 only after fresh blind-rated holdout validation.".to_owned(),
        n_items: n,
        n_groups: folds.len(),
        bootstrap_draws: input.bootstrap_draws,
        bootstrap_seed: input.bootstrap_seed,
        inner_cv_criterion: "calibrated MSE/RMSE (tuned v4 models); see per-model innerCvCriterion/lambdaGrid".to_owned(),
        lambda_grid: BENCHMARK_LAMBDA_GRID.to_vec(),
        inputs,
        extra_critics: extra_names,
        mike_vs_alvaro_raw_conc_pct: pairwise_concordance(&mike, &alvaro, DEFAULT_MIN_PAIR_HUMAN_DIFF)
            .2
            .map(round4),
        models: fitted.into_iter().map(|(k, v)| (k, v.summary)).collect(),
        paired_contrasts,
        score_correlations,
        choice_tag_audit,
        usage_summary,
    };
    write_json_atomically(&input.out_path, &report)?;
    Ok(report)
}
