//! Unconfounded Multi (2P–6P) option-family performance & confidence summaries computed via
//! equal-weight Ridge regression (`avg_n >= 1`) + exact conditional G-computation over
//! `SweepSqliteReader::read_measured_axis_scores`, cached per `(db_path, wal_stamp, publish_seq)`.

use super::db::open_rules_publish_seq;
use crate::cache::{LabdCache, MpOptionPerfCacheKey, stat_sqlite_wal};
use crate::config::{LabdConfig, safe_resolve};
use crate::error::{LabdError, LabdResult};
use crate::manifest::MP_SQLITE_FILENAME;
use crate::option_perf::{
    OptionFamilyPerfWire, OptionLevelEvidence, build_family_perf_from_posterior,
};
use lablife_core::{AxisId, canonical_axis_catalog};
use lablife_lab::surrogate::cholesky_invert;
use lablife_store::mp::{MpAxisScoreRow, SweepSqliteReader};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MP_METRIC_LABEL: &str = "Combined";
const MP_HIGH_DEPTH_THRESHOLD: i64 = 4;

fn row_axis_value(row: &MpAxisScoreRow, axis: AxisId) -> &str {
    match axis {
        AxisId::Board => &row.board,
        AxisId::HazardMove => &row.hazard_move,
        AxisId::FreshHex => &row.fresh_hex,
        AxisId::GoalSwap => &row.goal_swap,
        AxisId::SanctuarySlot => &row.sanctuary_slot,
        AxisId::SanctuaryMode => &row.sanctuary_mode,
        AxisId::Luck => &row.luck,
        AxisId::Philosophy => &row.philosophy_mode,
        AxisId::Command => &row.command,
        AxisId::Stealth => &row.stealth_mode,
        AxisId::Charm => &row.charm_mode,
        AxisId::Chapters => &row.chapters_mode,
        AxisId::SideHustle => &row.side_hustle_mode,
        AxisId::GreedReinvention => &row.greed_reinvention,
    }
}

fn is_axis_active_for_slot(axis: AxisId, sanctuary_slot: &str) -> bool {
    match axis {
        AxisId::SanctuaryMode => sanctuary_slot != "none",
        AxisId::Luck => sanctuary_slot != "luck",
        AxisId::Philosophy => sanctuary_slot != "philosophy",
        AxisId::Board
        | AxisId::HazardMove
        | AxisId::FreshHex
        | AxisId::GoalSwap
        | AxisId::SanctuarySlot
        | AxisId::Command
        | AxisId::Stealth
        | AxisId::Charm
        | AxisId::Chapters
        | AxisId::SideHustle
        | AxisId::GreedReinvention => true,
    }
}

struct AxisColumnLayout {
    axis: AxisId,
    sweep_key: &'static str,
    options: Vec<&'static str>,
    col_start: usize,
}

/// Builds the G-computation marginal feature vector `bar_x(axis = opt)` across tested companion
/// options while respecting conditional activation of `sanctuary_mode`, `luck`, and
/// `philosophy_mode` (eliminating both `sanctuary_slot` collinearity and untested-companion
/// prior shrinkage/variance leakage on partial sweeps).
fn build_marginal_feature_vector(
    layouts: &[AxisColumnLayout],
    tested_opts: &[Vec<bool>],
    dim: usize,
    target_axis: AxisId,
    target_opt_idx: usize,
) -> Vec<f64> {
    let mut x = vec![0.0f64; dim];
    x[0] = 1.0;

    // Restrict companion slot averages to tested slots whenever at least one valid slot is tested.
    let slot_pos = layouts.iter().position(|l| l.axis == AxisId::SanctuarySlot);
    let active_slots: Vec<(usize, &str)> = match slot_pos {
        Some(sp) => {
            let sl = &layouts[sp];
            if target_axis == AxisId::SanctuarySlot {
                sl.options
                    .get(target_opt_idx)
                    .map_or_default(|&s| vec![(target_opt_idx, s)])
            } else {
                let all_valid: Vec<(usize, &str)> = sl
                    .options
                    .iter()
                    .enumerate()
                    .filter(|&(_, &slot)| is_axis_active_for_slot(target_axis, slot))
                    .map(|(idx, &slot)| (idx, slot))
                    .collect();
                let tested_valid: Vec<(usize, &str)> = all_valid
                    .iter()
                    .copied()
                    .filter(|&(idx, _)| tested_opts[sp].get(idx).copied().unwrap_or(false))
                    .collect();
                if tested_valid.is_empty() {
                    all_valid
                } else {
                    tested_valid
                }
            }
        }
        None => Vec::new(),
    };

    let n_slots = active_slots.len().max(1) as f64;
    let p_active = |ax: AxisId| -> f64 {
        let active_cnt = active_slots
            .iter()
            .filter(|&&(_, slot)| is_axis_active_for_slot(ax, slot))
            .count();
        (active_cnt as f64) / n_slots
    };

    for (ax_i, layout) in layouts.iter().enumerate() {
        let n_opts = layout.options.len();
        if n_opts == 0 {
            continue;
        }
        if layout.axis == target_axis {
            if target_opt_idx < n_opts {
                x[layout.col_start + target_opt_idx] = 1.0;
            }
            continue;
        }
        if layout.axis == AxisId::SanctuarySlot {
            let w = 1.0 / n_slots;
            for &(slot_idx, _) in &active_slots {
                x[layout.col_start + slot_idx] = w;
            }
            continue;
        }
        let prob = match layout.axis {
            AxisId::SanctuaryMode | AxisId::Luck | AxisId::Philosophy => p_active(layout.axis),
            AxisId::Board
            | AxisId::HazardMove
            | AxisId::FreshHex
            | AxisId::GoalSwap
            | AxisId::SanctuarySlot
            | AxisId::Command
            | AxisId::Stealth
            | AxisId::Charm
            | AxisId::Chapters
            | AxisId::SideHustle
            | AxisId::GreedReinvention => 1.0,
        };
        if prob > 0.0 {
            let tested_indices: Vec<usize> = (0..n_opts)
                .filter(|&i| tested_opts[ax_i].get(i).copied().unwrap_or(false))
                .collect();
            if tested_indices.is_empty() {
                let w = prob / (n_opts as f64);
                for i in 0..n_opts {
                    x[layout.col_start + i] = w;
                }
            } else {
                let w = prob / (tested_indices.len() as f64);
                for i in tested_indices {
                    x[layout.col_start + i] = w;
                }
            }
        }
    }
    x
}

/// Computes unconfounded Multi option-family performance & confidence summaries across all 14
/// canonical `AxisId` sweep families directly from measured coherent `MpAxisScoreRow`s.
#[must_use]
pub fn compute_mp_option_performance(
    rows: &[MpAxisScoreRow],
) -> BTreeMap<String, OptionFamilyPerfWire> {
    let catalog = canonical_axis_catalog();
    let mut layouts = Vec::with_capacity(catalog.axes.len());
    let mut col_lookup: Vec<HashMap<&'static str, usize>> = Vec::with_capacity(catalog.axes.len());
    let mut next_col = 1usize; // col 0 = intercept
    for spec in &catalog.axes {
        let opts: Vec<&'static str> = spec
            .options
            .iter()
            .filter(|o| o.in_sweep)
            .map(|o| o.value)
            .collect();
        let mut map = HashMap::with_capacity(opts.len());
        for (i, &val) in opts.iter().enumerate() {
            map.insert(val, i);
        }
        layouts.push(AxisColumnLayout {
            axis: spec.id,
            sweep_key: spec.sweep_key,
            options: opts,
            col_start: next_col,
        });
        next_col += map.len();
        col_lookup.push(map);
    }
    let dim = next_col;

    let mut counts: Vec<Vec<usize>> = layouts.iter().map(|l| vec![0; l.options.len()]).collect();
    let mut high_counts: Vec<Vec<usize>> =
        layouts.iter().map(|l| vec![0; l.options.len()]).collect();
    let mut best_obs: Vec<Vec<Option<f64>>> = layouts
        .iter()
        .map(|l| vec![None; l.options.len()])
        .collect();

    let mut xtwx = vec![0.0f64; dim * dim];
    let mut xtwy = vec![0.0f64; dim];
    let mut active_cols = Vec::with_capacity(15);

    for r in rows {
        let y = r.joint_score_5p;
        if !y.is_finite() || r.avg_n < 1 {
            continue;
        }
        // Equal weight across all non-surrogate measured configs (`avg_n >= 1`) avoids
        // adaptive-sampling winner's curse from up-weighting promoted high-scoring rulesets.
        let is_high = r.avg_n >= MP_HIGH_DEPTH_THRESHOLD;

        active_cols.clear();
        active_cols.push(0usize);
        for (ax_i, layout) in layouts.iter().enumerate() {
            if !is_axis_active_for_slot(layout.axis, &r.sanctuary_slot) {
                continue;
            }
            let val = row_axis_value(r, layout.axis);
            if let Some(&opt_i) = col_lookup[ax_i].get(val) {
                active_cols.push(layout.col_start + opt_i);
                counts[ax_i][opt_i] += 1;
                if is_high {
                    high_counts[ax_i][opt_i] += 1;
                }
                let slot = &mut best_obs[ax_i][opt_i];
                if slot.is_none_or(|prev| y > prev) {
                    *slot = Some(y);
                }
            }
        }

        for &a in &active_cols {
            xtwy[a] += y;
            let row_off = a * dim;
            for &b in &active_cols {
                xtwx[row_off + b] += 1.0;
            }
        }
    }

    let mut lam = vec![1.0 / 25.0; dim];
    lam[0] = 1e-6;

    // Pass 1: initial Ridge coefficients for DOF-adjusted empirical residual variance `sigma2`.
    let mut a1 = xtwx.clone();
    for i in 0..dim {
        a1[i * dim + i] += lam[i];
    }
    let inv1 = cholesky_invert(&a1, dim);
    let mut beta1 = vec![0.0f64; dim];
    for (i, slot) in beta1.iter_mut().enumerate() {
        let row_off = i * dim;
        *slot = (0..dim).map(|j| inv1[row_off + j] * xtwy[j]).sum();
    }

    let mut rss = 0.0f64;
    let mut n_valid = 0.0f64;
    for r in rows {
        let y = r.joint_score_5p;
        if !y.is_finite() || r.avg_n < 1 {
            continue;
        }
        let mut pred = beta1[0];
        for (ax_i, layout) in layouts.iter().enumerate() {
            if !is_axis_active_for_slot(layout.axis, &r.sanctuary_slot) {
                continue;
            }
            if let Some(&opt_i) = col_lookup[ax_i].get(row_axis_value(r, layout.axis)) {
                pred += beta1[layout.col_start + opt_i];
            }
        }
        let diff = y - pred;
        rss += diff * diff;
        n_valid += 1.0;
    }

    // Effective Ridge degrees of freedom `tr(X^T X (X^T X + Lambda)^-1) = sum(1 - lam_i * inv1_ii)`.
    // Apply a conservative `1.0 pt^2` variance floor to guard against Empirical-Bayes posterior
    // shrinkage understating variance on `joint_score_5p` rows.
    let eff_df: f64 = (0..dim)
        .map(|i| (1.0 - lam[i] * inv1[i * dim + i]).clamp(0.0, 1.0))
        .sum();
    let sigma2 = if n_valid > eff_df + 1.0 {
        (rss / (n_valid - eff_df)).max(1.0)
    } else if n_valid > 1.0 {
        (rss / n_valid).max(4.0)
    } else {
        4.0
    };
    let inv_s2 = 1.0 / sigma2;
    let mut a2 = vec![0.0f64; dim * dim];
    for i in 0..dim {
        let row_off = i * dim;
        for j in 0..dim {
            a2[row_off + j] = xtwx[row_off + j] * inv_s2;
        }
        a2[row_off + i] += lam[i];
    }
    let cov = cholesky_invert(&a2, dim);
    let mut beta = vec![0.0f64; dim];
    for (i, slot) in beta.iter_mut().enumerate() {
        let row_off = i * dim;
        *slot = (0..dim).map(|j| cov[row_off + j] * xtwy[j] * inv_s2).sum();
    }

    let tested_opts: Vec<Vec<bool>> = counts
        .iter()
        .map(|c_vec| c_vec.iter().map(|&c| c > 0).collect())
        .collect();

    let mut out = BTreeMap::new();
    for (ax_i, layout) in layouts.iter().enumerate() {
        let k = layout.options.len();
        let mut mean_vecs: Vec<Vec<f64>> = Vec::with_capacity(k);
        let mut levels: Vec<OptionLevelEvidence> = Vec::with_capacity(k);
        for (opt_i, &val) in layout.options.iter().enumerate() {
            let x_bar =
                build_marginal_feature_vector(&layouts, &tested_opts, dim, layout.axis, opt_i);
            let mean_score: f64 = x_bar.iter().zip(beta.iter()).map(|(xi, bi)| xi * bi).sum();
            levels.push(OptionLevelEvidence {
                value: val.to_owned(),
                mean_score,
                measured_count: counts[ax_i][opt_i],
                high_fidelity_count: high_counts[ax_i][opt_i],
                best_observed: best_obs[ax_i][opt_i],
            });
            mean_vecs.push(x_bar);
        }

        // Exact `K x K` G-computation posterior covariance `C[i, j] = x_bar_i^T cov x_bar_j`.
        let mut cov_x: Vec<Vec<f64>> = Vec::with_capacity(k);
        for xj in &mean_vecs {
            let mut tmp = vec![0.0f64; dim];
            for (r, slot) in tmp.iter_mut().enumerate() {
                let row_off = r * dim;
                let mut s = 0.0;
                for (c, &xc) in xj.iter().enumerate() {
                    if xc != 0.0 {
                        s += cov[row_off + c] * xc;
                    }
                }
                *slot = s;
            }
            cov_x.push(tmp);
        }
        let mut full_cov = vec![0.0f64; k * k];
        for i in 0..k {
            for j in 0..=i {
                let mut dot: f64 = mean_vecs[i]
                    .iter()
                    .zip(cov_x[j].iter())
                    .map(|(a, b)| a * b)
                    .sum();
                if i == j {
                    dot = dot.max(0.0);
                }
                full_cov[i * k + j] = dot;
                full_cov[j * k + i] = dot;
            }
        }

        let seed_key = format!("mp-opt-perf:{}", layout.sweep_key);
        let fam = build_family_perf_from_posterior(
            layout.sweep_key,
            MP_METRIC_LABEL,
            &levels,
            &full_cov,
            &seed_key,
        );
        out.insert(layout.sweep_key.to_owned(), fam);
    }

    out
}

/// Loads or computes cached Multi option-family performance from `mp-sweep.sqlite`.
/// Returns an empty map cleanly when `mp-sweep.sqlite` is absent or schema-incompatible.
pub async fn load_mp_option_performance_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> LabdResult<Arc<BTreeMap<String, OptionFamilyPerfWire>>> {
    let Some(db_path) = safe_resolve(&cfg.data_dir, MP_SQLITE_FILENAME) else {
        return Ok(Arc::new(BTreeMap::new()));
    };
    let Some((_, wal_stamp, publish_seq)) = open_rules_publish_seq(cache, &db_path).await? else {
        return Ok(Arc::new(BTreeMap::new()));
    };
    let fast_key = MpOptionPerfCacheKey {
        db_path: db_path.clone(),
        wal_stamp,
        publish_seq,
    };
    if let Some(hit) = cache.get_mp_option_perf(&fast_key) {
        return Ok(hit);
    }

    let _rebuild_guard = cache.lock_mp_option_perf_rebuild().await;
    let Some((_, fresh_wal, fresh_seq)) = open_rules_publish_seq(cache, &db_path).await? else {
        return Ok(Arc::new(BTreeMap::new()));
    };
    let fresh_key = MpOptionPerfCacheKey {
        db_path: db_path.clone(),
        wal_stamp: fresh_wal,
        publish_seq: fresh_seq,
    };
    if let Some(hit) = cache.get_mp_option_perf(&fresh_key) {
        return Ok(hit);
    }

    let db_path_ref = &db_path;
    let Some((_, post_wal, _, Some((pre_wal, tx_seq, rows)))) = cache
        .pools
        .open_consistent(db_path_ref, 4, |cp| async move {
            let pre_wal = stat_sqlite_wal(db_path_ref).map(|(w, _)| w);
            let mut tx = cp.pool.begin().await?;
            if SweepSqliteReader::verify_schema_version(&mut tx)
                .await
                .is_err()
            {
                return Ok(None);
            }
            let seq = SweepSqliteReader::read_publish_seq(&mut tx)
                .await?
                .unwrap_or_default();
            let rows = SweepSqliteReader::read_measured_axis_scores(&mut tx).await?;
            tx.commit().await?;
            Ok(Some((pre_wal, seq, rows)))
        })
        .await?
    else {
        return Ok(Arc::new(BTreeMap::new()));
    };

    let map = tokio::task::spawn_blocking(move || compute_mp_option_performance(&rows))
        .await
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("MP option perf task failed: {e}")))?;
    let arc = Arc::new(map);
    if pre_wal == Some(post_wal) {
        cache.set_mp_option_perf(
            MpOptionPerfCacheKey {
                db_path,
                wal_stamp: post_wal,
                publish_seq: tx_seq,
            },
            Arc::clone(&arc),
        );
    }
    Ok(arc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::option_perf::OptionConfidence;

    fn mk_row(
        board: &str,
        slot: &str,
        smode: &str,
        luck: &str,
        phil: &str,
        cmd: &str,
        score: f64,
    ) -> MpAxisScoreRow {
        MpAxisScoreRow {
            board: board.to_owned(),
            hazard_move: "stop".to_owned(),
            fresh_hex: "off".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: slot.to_owned(),
            sanctuary_mode: smode.to_owned(),
            luck: luck.to_owned(),
            philosophy_mode: phil.to_owned(),
            command: cmd.to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "on".to_owned(),
            avg_n: 12,
            joint_score_5p: score,
        }
    }

    #[test]
    fn conditional_sanctuary_slot_contrasts_have_tight_se_without_collinearity_explosion() {
        let mut rows = Vec::new();
        let slots = [
            ("know-how", 3.0),
            ("luck", 1.0),
            ("none", 0.0),
            ("philosophy", -2.0),
        ];
        let smodes = ["self-or-perim", "self-and-perim", "card-only"];
        let lucks = ["draw3-keep3", "draw2-keep3", "replace-hand"];
        let phils = ["discard-blind-top", "keep-goal-hand"];
        let cmds = [("hijack3", 2.0), ("canon3", 0.0)];

        for (slot, s_eff) in slots {
            for &sm in &smodes {
                for &lk in &lucks {
                    for &ph in &phils {
                        for (cmd, c_eff) in cmds {
                            let sm_eff = if slot == "none" {
                                0.0
                            } else if sm == "self-and-perim" {
                                0.8
                            } else {
                                0.0
                            };
                            let lk_eff = if slot == "luck" {
                                0.0
                            } else if lk == "replace-hand" {
                                0.5
                            } else {
                                0.0
                            };
                            let ph_eff = if slot == "philosophy" {
                                0.0
                            } else if ph == "keep-goal-hand" {
                                1.2
                            } else {
                                0.0
                            };
                            let score = 80.0 + s_eff + c_eff + sm_eff + lk_eff + ph_eff;
                            rows.push(mk_row("open", slot, sm, lk, ph, cmd, score));
                        }
                    }
                }
            }
        }

        let res = compute_mp_option_performance(&rows);
        let slot_fam = res.get("sanctuary_slot");
        assert!(slot_fam.is_some());
        if let Some(sf) = slot_fam {
            assert_eq!(sf.leader_value.as_deref(), Some("know-how"));
            let kh = sf.options.get("know-how");
            let ph = sf.options.get("philosophy");
            assert!(kh.is_some() && ph.is_some());
            if let (Some(k), Some(p)) = (kh, ph) {
                assert_eq!(k.confidence, OptionConfidence::High);
                assert_eq!(p.confidence, OptionConfidence::High);
                // Without G-computation, collinearity inflated SE to ~2.5! With it, SE < 0.2.
                assert!(
                    k.delta_se.unwrap_or(99.0) < 0.2,
                    "expected tight SE on sanctuary_slot, got {:?}",
                    k.delta_se
                );
                assert!(k.delta_vs_mean.unwrap_or(0.0) > 1.5);
                assert!(p.delta_vs_mean.unwrap_or(0.0) < -1.5);
            }
        }

        // Untested options (`canon5` in `command`, `pm18` in `board`) must be marked `untested`.
        if let Some(cmd_fam) = res.get("command") {
            assert_eq!(cmd_fam.leader_value.as_deref(), Some("hijack3"));
            assert_eq!(
                cmd_fam.options.get("canon5").map(|e| e.confidence),
                Some(OptionConfidence::Untested)
            );
        }
        if let Some(bd_fam) = res.get("board") {
            assert_eq!(
                bd_fam.options.get("pm18").map(|e| e.confidence),
                Some(OptionConfidence::Untested)
            );
        }
    }

    #[test]
    fn excludes_avg_n_zero_micro_scout_rows_from_counts_and_regression() {
        let mut scout = mk_row(
            "pm18",
            "know-how",
            "self-or-perim",
            "draw3-keep3",
            "discard-blind-top",
            "canon5",
            99.0,
        );
        scout.avg_n = 0;
        let real = mk_row(
            "open",
            "know-how",
            "self-or-perim",
            "draw3-keep3",
            "discard-blind-top",
            "hijack3",
            82.0,
        );
        let res = compute_mp_option_performance(&[scout, real]);
        if let Some(bd) = res.get("board") {
            assert_eq!(
                bd.options.get("pm18").map(|e| e.confidence),
                Some(OptionConfidence::Untested)
            );
            assert_eq!(bd.options.get("open").map(|e| e.measured_count), Some(1));
        }
    }
}
