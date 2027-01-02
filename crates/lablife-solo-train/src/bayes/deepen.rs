//! Disjoint CRN delta evaluation and exact re-scoring for Phase-2 continuous solo deepening.

use super::deepen_merge::{PersistedCellEvalState, merge_eval_summaries, target_oracle_games};
use super::eval_cell::{
    CellEvalOutcome, EvalStageParams, EvaluatedCellRecord, SeSample, estimate_obs_se,
    evaluate_audience_bundle, mode_seed_prefix, to_config_row, to_eval_row, to_score_row,
};
use super::space::cell_to_solo_config;
use super::space_map::signature_ablations_for;
use crate::deck_mode::{
    eval_net_tier_range_for_deck_mode, eval_tier_range_for_deck_mode,
    measure_paired_crn_jsd_range_for_deck_mode,
    measure_paired_crn_jsd_range_with_net_for_deck_mode,
};
use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeCellId, MultiModeFactorSpace, MultiModeObservation,
};
use lablife_rules::types::CardDef;
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    SoloAblationSignal, SoloAgentTier, SoloEvalSummary, SoloFastNet, SoloGameResult,
    SoloGumbelConfig, compute_solo_score, paired_win_delta_se,
};
use lablife_store::solo::SoloAblationRow;
use std::sync::Arc;

const JSD_MAX_SEEDS: u32 = 24;

/// Output of deepening one promoted cell from `prev_primary_games` to `next_primary_games`.
#[derive(Debug, Clone)]
pub struct DeepenOutcome {
    pub cell_outcome: CellEvalOutcome,
    pub prev_primary_games: u32,
    pub next_primary_games: u32,
    pub delta_primary_games: u32,
    pub delta_oracle_games: u32,
}

#[allow(clippy::too_many_arguments)]
fn eval_tier_delta_and_merge(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: Option<&SoloFastNet>,
    tier: SoloAgentTier,
    prev: &SoloEvalSummary,
    target_games: u32,
    az_sims: usize,
    prefix: &str,
) -> Result<(SoloEvalSummary, Option<Vec<SoloGameResult>>)> {
    if target_games <= prev.num_games {
        return Ok((prev.clone(), None));
    }
    let (delta, results) = match (net, tier) {
        (Some(n), SoloAgentTier::AlphaZero) => eval_net_tier_range_for_deck_mode(
            cfg,
            canonical_cards,
            n,
            tier,
            SoloGumbelConfig::eval_az(az_sims),
            prev.num_games,
            target_games,
            prefix,
        )?,
        (Some(n), SoloAgentTier::AlphaZeroOracle) => eval_net_tier_range_for_deck_mode(
            cfg,
            canonical_cards,
            n,
            tier,
            SoloGumbelConfig::eval_az_oracle(az_sims),
            prev.num_games,
            target_games,
            prefix,
        )?,
        _ => eval_tier_range_for_deck_mode(
            cfg,
            canonical_cards,
            tier,
            prev.num_games,
            target_games,
            prefix,
        )?,
    };
    Ok((merge_eval_summaries(cfg, prev, &delta)?, Some(results)))
}

#[allow(clippy::too_many_arguments)]
fn eval_or_backfill_tier(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: Option<&SoloFastNet>,
    tier: SoloAgentTier,
    prev: Option<&SoloEvalSummary>,
    target_games: u32,
    az_sims: usize,
    prefix: &str,
) -> Result<(SoloEvalSummary, Option<Vec<SoloGameResult>>)> {
    if let Some(p) = prev {
        return eval_tier_delta_and_merge(
            cfg,
            canonical_cards,
            net,
            tier,
            p,
            target_games,
            az_sims,
            prefix,
        );
    }
    tracing::warn!(
        label = %cfg.label,
        tier = tier.as_str(),
        target_games,
        "Backfilling missing non-primary tier from seed 0 during deepening"
    );
    let (summary, results) = match (net, tier) {
        (Some(n), SoloAgentTier::AlphaZero) => eval_net_tier_range_for_deck_mode(
            cfg,
            canonical_cards,
            n,
            tier,
            SoloGumbelConfig::eval_az(az_sims),
            0,
            target_games,
            prefix,
        )?,
        (Some(n), SoloAgentTier::AlphaZeroOracle) => eval_net_tier_range_for_deck_mode(
            cfg,
            canonical_cards,
            n,
            tier,
            SoloGumbelConfig::eval_az_oracle(az_sims),
            0,
            target_games,
            prefix,
        )?,
        _ => eval_tier_range_for_deck_mode(cfg, canonical_cards, tier, 0, target_games, prefix)?,
    };
    Ok((summary, Some(results)))
}

#[allow(clippy::too_many_arguments)]
fn deepen_ablations(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: Option<&SoloFastNet>,
    prev_state: &PersistedCellEvalState,
    prev_high_games: u32,
    delta_high_results: Option<&[SoloGameResult]>,
    target_primary_games: u32,
    params: &EvalStageParams<'_>,
    prefix: &str,
) -> Result<(Vec<SoloAblationRow>, Vec<SoloAblationSignal>)> {
    let config_id = cfg.config_id();
    let abls = signature_ablations_for(cfg);
    let mut signals = Vec::with_capacity(abls.len());
    let mut rows = Vec::with_capacity(abls.len());
    for abl in abls {
        let existing = prev_state.ablations_by_kind.get(abl.kind);
        let prev_n = existing.map_or(0u32, |r| r.num_seeds.max(0) as u32);
        let abl_ns_id = format!("{}#abl:{}", abl.ablated.config_id(), abl.kind);
        if prev_n >= target_primary_games
            && let Some(prev_row) = existing
        {
            let est_se = if prev_row.win_rate_delta == 0.0 || prev_n == 0 {
                0.0
            } else {
                ((prev_row.win_rate_delta.abs() * f64::from(prev_n)).sqrt() / f64::from(prev_n))
                    as f32
            };
            rows.push(prev_row.clone());
            signals.push(SoloAblationSignal {
                kind: abl.kind.to_owned(),
                win_delta: prev_row.win_rate_delta as f32,
                win_delta_se: est_se,
                prog_delta: prev_row.progress_delta as f32,
                play_card_jsd: prev_row.policy_jsd as f32,
            });
            continue;
        }
        let (delta_abl_eval, delta_abl_results) = if let Some(n) = net {
            eval_net_tier_range_for_deck_mode(
                &abl.ablated,
                canonical_cards,
                n,
                SoloAgentTier::AlphaZero,
                SoloGumbelConfig::eval_az(params.az_sims),
                prev_n,
                target_primary_games,
                prefix,
            )?
        } else {
            eval_tier_range_for_deck_mode(
                &abl.ablated,
                canonical_cards,
                SoloAgentTier::Ismcts128,
                prev_n,
                target_primary_games,
                prefix,
            )?
        };
        let (matched_wr, matched_prog, matched_res) = if prev_n == prev_high_games
            && let Some(cached) = delta_high_results
        {
            let d_wr = cached.iter().filter(|r| r.won).count() as f64 / cached.len().max(1) as f64;
            let d_prog = cached
                .iter()
                .map(|r| f64::from(r.progress_norm))
                .sum::<f64>()
                / cached.len().max(1) as f64;
            (d_wr, d_prog, cached.to_vec())
        } else if let Some(n) = net {
            let (s, r) = eval_net_tier_range_for_deck_mode(
                cfg,
                canonical_cards,
                n,
                SoloAgentTier::AlphaZero,
                SoloGumbelConfig::eval_az(params.az_sims),
                prev_n,
                target_primary_games,
                prefix,
            )?;
            (f64::from(s.win_rate), f64::from(s.avg_progress_norm), r)
        } else {
            let (s, r) = eval_tier_range_for_deck_mode(
                cfg,
                canonical_cards,
                SoloAgentTier::Ismcts128,
                prev_n,
                target_primary_games,
                prefix,
            )?;
            (f64::from(s.win_rate), f64::from(s.avg_progress_norm), r)
        };
        let delta_n = target_primary_games - prev_n;
        let d_wr = matched_wr - f64::from(delta_abl_eval.win_rate);
        let d_prog = matched_prog - f64::from(delta_abl_eval.avg_progress_norm);
        let (merged_wr_d, merged_prog_d, merged_se) = if let Some(prev_row) = existing
            && prev_n > 0
        {
            let (n1, n2, nt) = (
                f64::from(prev_n),
                f64::from(delta_n),
                f64::from(target_primary_games),
            );
            let wr_m = (prev_row.win_rate_delta * n1 + d_wr * n2) / nt;
            let pr_m = (prev_row.progress_delta * n1 + d_prog * n2) / nt;
            let disc_delta = matched_res
                .iter()
                .zip(delta_abl_results.iter())
                .filter(|(b, a)| b.won != a.won)
                .count() as f64;
            let disc_prev_est = (disc_delta / n2 * n1).max(prev_row.win_rate_delta.abs() * n1);
            (
                wr_m,
                pr_m,
                ((disc_prev_est + disc_delta).sqrt() / nt) as f32,
            )
        } else {
            (
                d_wr,
                d_prog,
                paired_win_delta_se(&matched_res, &delta_abl_results),
            )
        };
        let target_jsd = target_primary_games.clamp(4, JSD_MAX_SEEDS);
        let merged_jsd = if prev_n >= JSD_MAX_SEEDS {
            existing.map_or(0.0, |r| r.policy_jsd as f32)
        } else {
            // Re-measure `[0..target_jsd)` cleanly when `prev_n < 24` to avoid overlapping or
            // sample-count-biased averages across partial JSD prefixes.
            let (d_sum, d_cnt) = if let Some(n) = net {
                measure_paired_crn_jsd_range_with_net_for_deck_mode(
                    cfg,
                    &abl.ablated,
                    canonical_cards,
                    n,
                    SoloGumbelConfig::eval_az(params.az_sims.clamp(4, 32)),
                    0,
                    target_jsd,
                    prefix,
                )?
            } else {
                measure_paired_crn_jsd_range_for_deck_mode(
                    cfg,
                    &abl.ablated,
                    canonical_cards,
                    0,
                    target_jsd,
                    prefix,
                )?
            };
            if d_cnt > 0 { d_sum / d_cnt as f32 } else { 0.0 }
        };
        rows.push(SoloAblationRow {
            run_id: params.run_id.to_owned(),
            base_config_id: config_id.clone(),
            ablation_config_id: abl_ns_id,
            ablation_kind: abl.kind.to_owned(),
            win_rate_delta: merged_wr_d,
            progress_delta: merged_prog_d,
            policy_jsd: f64::from(merged_jsd),
            num_seeds: i64::from(target_primary_games),
        });
        signals.push(SoloAblationSignal {
            kind: abl.kind.to_owned(),
            win_delta: merged_wr_d as f32,
            win_delta_se: merged_se,
            prog_delta: merged_prog_d as f32,
            play_card_jsd: merged_jsd,
        });
    }
    Ok((rows, signals))
}

/// Deepens one already-promoted cell strictly across disjoint CRN seed slices
/// `[prev_games..target_games)`, merges exact sufficient statistics with persisted SQLite rows,
/// recomputes score + audience + shrunk SE, and returns only High-seed `eval_rows`.
#[allow(clippy::too_many_arguments)]
pub fn deepen_cell_high(
    space: &MultiModeFactorSpace,
    cell: MultiModeCellId,
    target_primary_games: u32,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: Option<&SoloFastNet>,
    prev_state: &PersistedCellEvalState,
    params: &EvalStageParams<'_>,
) -> Result<DeepenOutcome> {
    let cfg = cell_to_solo_config(space, cell)?;
    let prefix = mode_seed_prefix("high", cfg.archetype.key());
    let is_neural = net.is_some();
    let Some(prev_primary_games) = prev_state.primary_games(is_neural)? else {
        anyhow::bail!("cannot deepen unpromoted cell `{}`", cfg.label);
    };
    let (high_tier, orc_tier) = if is_neural {
        (SoloAgentTier::AlphaZero, SoloAgentTier::AlphaZeroOracle)
    } else {
        (SoloAgentTier::Ismcts128, SoloAgentTier::Oracle128)
    };
    let prev_high = prev_state
        .summaries_by_tier
        .get(high_tier.as_str())
        .with_context(|| {
            format!(
                "missing persisted `{}` row for `{}`",
                high_tier.as_str(),
                cfg.label
            )
        })?;
    let prev_orc = prev_state.summaries_by_tier.get(orc_tier.as_str());
    let prev_orc_games = prev_orc.map_or(0, |o| o.num_games);
    let target_oracle =
        target_oracle_games(target_primary_games, params.games, params.oracle_games);
    let (m_rnd, _) = eval_or_backfill_tier(
        &cfg,
        canonical_cards,
        None,
        SoloAgentTier::Random,
        prev_state.summaries_by_tier.get("rnd"),
        target_primary_games,
        params.az_sims,
        &prefix,
    )?;
    let (m_grd, _) = eval_or_backfill_tier(
        &cfg,
        canonical_cards,
        None,
        SoloAgentTier::Greedy,
        prev_state.summaries_by_tier.get("grd"),
        target_primary_games,
        params.az_sims,
        &prefix,
    )?;
    let (m_clb, _) = eval_or_backfill_tier(
        &cfg,
        canonical_cards,
        None,
        SoloAgentTier::Ismcts32,
        prev_state.summaries_by_tier.get("clb32"),
        target_primary_games,
        params.az_sims,
        &prefix,
    )?;
    let (m_high, d_hi_res) = eval_tier_delta_and_merge(
        &cfg,
        canonical_cards,
        net,
        high_tier,
        prev_high,
        target_primary_games,
        params.az_sims,
        &prefix,
    )?;
    let (m_orc, _) = eval_or_backfill_tier(
        &cfg,
        canonical_cards,
        net,
        orc_tier,
        prev_orc,
        target_oracle,
        params.az_sims,
        &prefix,
    )?;
    let (ablation_rows, signals) = deepen_ablations(
        &cfg,
        canonical_cards,
        net,
        prev_state,
        prev_high.num_games,
        d_hi_res.as_deref(),
        target_primary_games,
        params,
        &prefix,
    )?;

    let config_id = cfg.config_id();
    let score = compute_solo_score(
        &m_rnd,
        &m_grd,
        &m_clb,
        Some(&m_high),
        Some(&m_orc),
        &signals,
    );
    let bundle = evaluate_audience_bundle(
        &cfg,
        &score,
        None,
        None,
        f64::from(m_clb.win_rate),
        f64::from(m_high.avg_turns),
        f64::from(m_high.pure_rotary_rate),
        f64::from(m_high.stall_rotary_rate),
        params.base_mp_bgg,
        params.solo_voter_share,
    )?;
    let (score_se, appeal_se) = estimate_obs_se(SeSample {
        fidelity: EvalFidelity::High,
        clb_win_rate: f64::from(m_clb.win_rate),
        clb_games: m_clb.num_games,
        primary_win_rate: f64::from(m_high.win_rate),
        primary_games: m_high.num_games,
        oracle_win_rate: Some(f64::from(m_orc.win_rate)),
        oracle_games: m_orc.num_games,
    });
    let eval_rows = vec![
        to_eval_row(params.run_id, &m_rnd)?,
        to_eval_row(params.run_id, &m_grd)?,
        to_eval_row(params.run_id, &m_clb)?,
        to_eval_row(params.run_id, &m_high)?,
        to_eval_row(params.run_id, &m_orc)?,
    ];
    let config_row = to_config_row(&cfg)?;
    let score_row = to_score_row(params.run_id, &config_id, &score);
    let high_minus_clb32 = f64::from(m_high.win_rate) - f64::from(m_clb.win_rate);
    let is_inverted = m_high.win_rate < m_clb.win_rate;
    let delta_primary_games = m_high.num_games.saturating_sub(prev_primary_games);
    let delta_oracle_games = m_orc.num_games.saturating_sub(prev_orc_games);
    let appeal = bundle.audience.solo_bgg;

    Ok(DeepenOutcome {
        cell_outcome: CellEvalOutcome {
            record: EvaluatedCellRecord {
                cell,
                config_id,
                archetype: cfg.archetype.key().to_owned(),
                label: cfg.label,
                fidelity: EvalFidelity::High,
                score: f64::from(score.total),
                audience: bundle.audience,
                high_minus_clb32: Some(high_minus_clb32),
                is_inverted: Some(is_inverted),
                high_games: Some(m_high.num_games),
            },
            observation: MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score: f64::from(score.total),
                score_se,
                appeal,
                appeal_se,
            },
            config_row,
            eval_rows,
            score_row,
            ablation_rows,
        },
        prev_primary_games,
        next_primary_games: m_high.num_games,
        delta_primary_games,
        delta_oracle_games,
    })
}
