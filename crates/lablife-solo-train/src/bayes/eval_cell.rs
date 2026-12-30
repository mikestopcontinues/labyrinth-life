//! Stage A (`Screen`) and Stage B (`High`) cell evaluators, canonical `lablife-audience` 1P BGG
//! projection, multi-tier uncertainty estimates, and `lablife-store` row mapping.

use super::space::cell_to_solo_config;
use super::space_map::signature_ablations_for;
use crate::cmd_eval_nn::measure_paired_crn_policy_jsd_with_net_parallel;
use crate::cmd_sweep::{eval_tier_parallel, measure_paired_crn_policy_jsd_parallel};
use anyhow::Result;
use lablife_audience::solo::{
    SoloAudienceResult, SoloEvalAudienceBundle, SoloEvalProfileInput,
    try_evaluate_solo_eval_profile,
};
use lablife_lab::surrogate::{
    EvalFidelity, MultiModeCellId, MultiModeFactorSpace, MultiModeObservation,
};
use lablife_rules::types::CardDef;
use lablife_solo::config::{
    DefenseSlot, ErosionRule, PatronScoring, SoloArchetypeConfig, SoloConfig, UsurperCoupRule,
    UsurperObsession,
};
use lablife_solo_ai::{
    MAX_SOLO_TRUNK_BATCH, SoloAblationSignal, SoloAgentConfig, SoloAgentTier, SoloEvalSummary,
    SoloFastNet, SoloGumbelConfig, SoloScoreBreakdown, compute_solo_score,
    compute_solo_screen_score, play_solo_games_with_net_batched, summarize_results,
};
use lablife_store::solo::{SoloAblationRow, SoloConfigRow, SoloEvalRow, SoloScoreRow};
use rayon::prelude::*;
use std::sync::Arc;

/// Shared `lablife-labd` solo audience voter share (`DEFAULT_SOLO_VOTER_SHARE`).
pub const DEFAULT_SOLO_VOTER_SHARE: f64 = 0.22;

/// Neutral `SF` and `MN` placeholders used ONLY for Stage A `1P BGG` audience projection so
/// unmeasured Oracle/ablation pillars do not inject `-0.12..-0.30` bias.
pub const SCREEN_AUDIENCE_SF_PLACEHOLDER: f64 = 75.0;
pub const SCREEN_AUDIENCE_MN_PLACEHOLDER: f64 = 65.0;

/// Shared parameters for Stage A / Stage B cell evaluation.
#[derive(Debug, Clone, Copy)]
pub struct EvalStageParams<'a> {
    pub run_id: &'a str,
    pub games: u32,
    pub az_sims: usize,
    pub oracle_games: u32,
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
}

/// Multi-tier binomial sample metadata for [`estimate_obs_se`].
#[derive(Debug, Clone, Copy)]
pub struct SeSample {
    pub fidelity: EvalFidelity,
    pub clb_win_rate: f64,
    pub clb_games: u32,
    pub primary_win_rate: f64,
    pub primary_games: u32,
    pub oracle_win_rate: Option<f64>,
    pub oracle_games: u32,
}

/// One evaluated cell record ready for both `MultiModeSurrogate` and portfolio status summaries.
#[derive(Debug, Clone)]
pub struct EvaluatedCellRecord {
    pub cell: MultiModeCellId,
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub fidelity: EvalFidelity,
    pub score: f64,
    pub audience: SoloAudienceResult,
    pub high_minus_clb32: Option<f64>,
    pub is_inverted: Option<bool>,
}

/// Output of evaluating one cell at either Stage A (`Screen`) or Stage B (`High`).
#[derive(Debug, Clone)]
pub struct CellEvalOutcome {
    pub record: EvaluatedCellRecord,
    pub observation: MultiModeObservation,
    pub config_row: SoloConfigRow,
    pub eval_rows: Vec<SoloEvalRow>,
    pub score_row: SoloScoreRow,
    pub ablation_rows: Vec<SoloAblationRow>,
}

/// Counts both common optional rules and active archetype-specific optional rules (contract
/// synchronized with `lablife-labd/src/solo/audience.rs`).
#[must_use]
pub fn extra_rules_count_for_config(cfg: &SoloConfig) -> usize {
    let mut count = 0usize;
    if cfg.common.erosion != ErosionRule::None {
        count += 1;
    }
    if cfg.common.restless_labyrinth {
        count += 1;
    }
    if cfg.common.defense_slot == DefenseSlot::Sanctuary {
        count += 1;
    }
    match &cfg.archetype {
        SoloArchetypeConfig::ShadowHunt {
            stalker_stun_on_match,
            gaze_dare,
            dare_bonus,
            ..
        } => {
            count += usize::from(*stalker_stun_on_match)
                + usize::from(*gaze_dare)
                + usize::from(*dare_bonus);
        }
        SoloArchetypeConfig::UsurpersWake {
            obsession,
            auditor_spotlight,
            coup,
            ..
        } => {
            count += usize::from(*obsession != UsurperObsession::None)
                + usize::from(*auditor_spotlight)
                + usize::from(*coup != UsurperCoupRule::None);
        }
        SoloArchetypeConfig::TheOtherYou {
            muse_on_bank,
            mentor_persona,
            spent_reunion,
            zero_death_burn_cards,
            ..
        } => {
            count += usize::from(*muse_on_bank)
                + usize::from(*mentor_persona)
                + usize::from(*spent_reunion)
                + usize::from(*zero_death_burn_cards > 0);
        }
        SoloArchetypeConfig::PatronTour {
            taste_persona,
            diva_selfie,
            scoring,
            ..
        } => {
            count += usize::from(*taste_persona)
                + usize::from(*diva_selfie)
                + usize::from(*scoring == PatronScoring::DualLens);
        }
    }
    count
}

fn binomial_var(p: f64, n: u32) -> f64 {
    let p_c = p.clamp(0.0, 1.0);
    (p_c * (1.0 - p_c) + 0.01) / n.max(1) as f64
}

/// Computes analytical `(score_se, appeal_se)` from combined multi-tier binomial variance
/// (`~4.5–6.5 pt` at `32` Screen games, `~2.3–3.5 pt` at `96/64` High/Oracle games).
#[must_use]
pub fn estimate_obs_se(sample: SeSample) -> (f64, f64) {
    let clb_var = binomial_var(sample.clb_win_rate, sample.clb_games);
    match sample.fidelity {
        EvalFidelity::Screen => {
            let clb_se = clb_var.sqrt();
            (
                (55.0 * clb_se + 0.6).clamp(1.5, 18.0),
                (0.75 * clb_se + 0.025).clamp(0.03, 0.45),
            )
        }
        EvalFidelity::High => {
            let pri_var = binomial_var(sample.primary_win_rate, sample.primary_games);
            let orc_var = sample
                .oracle_win_rate
                .map_or(pri_var, |op| binomial_var(op, sample.oracle_games.max(1)));
            let comb_se = (0.35 * clb_var + 0.45 * pri_var + 0.20 * orc_var).sqrt();
            (
                (50.0 * comb_se + 0.4).clamp(0.8, 12.0),
                (0.60 * comb_se + 0.015).clamp(0.02, 0.30),
            )
        }
    }
}

/// Evaluates canonical `1P BGG` audience rating & uplift for a `(cfg, score, clb_win_rate)`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_audience_bundle(
    cfg: &SoloConfig,
    score: &SoloScoreBreakdown,
    sf_override: Option<f64>,
    mn_override: Option<f64>,
    human_clb_win_rate: f64,
    avg_turns: f64,
    pure_rotary_rate: f64,
    stall_rotary_rate: f64,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Result<SoloEvalAudienceBundle> {
    let input = SoloEvalProfileInput {
        archetype: cfg.archetype.key().to_owned(),
        label: cfg.label.clone(),
        sk: f64::from(score.sk),
        dr: f64::from(score.dr),
        tn: f64::from(score.tn),
        ae: f64::from(score.ae),
        sf: sf_override.unwrap_or_else(|| f64::from(score.sf)),
        mn: mn_override.unwrap_or_else(|| f64::from(score.mn)),
        win_rate: human_clb_win_rate,
        avg_turns,
        pure_rotary_rate,
        stall_rotary_rate,
        extra_rules_count: extra_rules_count_for_config(cfg),
    };
    try_evaluate_solo_eval_profile(&input, base_mp_bgg, solo_voter_share)
        .map_err(|e| anyhow::anyhow!("audience evaluation failed on {}: {e}", cfg.label))
}

fn mode_seed_prefix(stage: &str, mode_id: &str) -> String {
    format!("solo-bayes-{stage}-{mode_id}")
}

fn eval_net_tier(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    tier: SoloAgentTier,
    search_cfg: SoloGumbelConfig,
    n_games: u32,
    seed_prefix: &str,
) -> Result<SoloEvalSummary> {
    let jobs: Vec<(String, u64)> = (0..n_games)
        .map(|i| {
            let seed = format!("{seed_prefix}:{i}");
            let act_seed = 0x717C_C1B7_2722_0A95u64
                .wrapping_add(u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                .wrapping_add(u64::from(search_cfg.sims as u32));
            (seed, act_seed)
        })
        .collect();
    let chunk_sz = (n_games as usize)
        .div_ceil(rayon::current_num_threads().max(1))
        .clamp(1, MAX_SOLO_TRUNK_BATCH);
    let chunks: Vec<&[(String, u64)]> = jobs.chunks(chunk_sz).collect();
    let nested: Result<Vec<Vec<_>>, _> = chunks
        .into_par_iter()
        .map(|chunk| play_solo_games_with_net_batched(chunk, cfg, cards, net, search_cfg))
        .collect();
    let results: Vec<_> = nested
        .map_err(|e| anyhow::anyhow!("nn eval error on {}: {e}", cfg.label))?
        .into_iter()
        .flatten()
        .collect();
    Ok(summarize_results(cfg, tier, &results))
}

pub fn to_config_row(cfg: &SoloConfig) -> Result<SoloConfigRow> {
    Ok(SoloConfigRow {
        config_id: cfg.config_id(),
        archetype: cfg.archetype.key().to_owned(),
        label: cfg.label.clone(),
        is_control: cfg.is_control,
        config_json: serde_json::to_string(cfg)?,
    })
}

pub fn to_eval_row(run_id: &str, s: &SoloEvalSummary) -> Result<SoloEvalRow> {
    Ok(SoloEvalRow {
        run_id: run_id.to_owned(),
        config_id: s.config_id.clone(),
        agent_tier: s.agent_tier.clone(),
        num_games: i64::from(s.num_games),
        win_rate: f64::from(s.win_rate),
        avg_turns: f64::from(s.avg_turns),
        avg_progress_norm: f64::from(s.avg_progress_norm),
        zero_exit_rate: f64::from(s.zero_exit_rate),
        pure_rotary_rate: f64::from(s.pure_rotary_rate),
        stall_rotary_rate: f64::from(s.stall_rotary_rate),
        unique_coord_ratio: f64::from(s.unique_coord_ratio),
        charm_cmd_pick_rate: f64::from(s.charm_cmd_pick_rate),
        charm_cmd_offer_rate: f64::from(s.charm_cmd_offer_rate),
        sanctuary_use_rate: f64::from(s.sanctuary_use_rate),
        clutch_rate: f64::from(s.clutch_rate),
        walking_dead_frac: f64::from(s.walking_dead_frac),
        avg_q_gap: f64::from(s.avg_q_gap),
        avg_max_no_progress: f64::from(s.avg_max_no_progress),
        min_power_pick_rate: f64::from(s.min_power_pick_rate),
        defeat_reasons_json: serde_json::to_string(&s.defeat_reasons)?,
        power_offered_json: serde_json::to_string(&s.power_offered)?,
        power_picked_json: serde_json::to_string(&s.power_picked)?,
        mode_metrics_json: serde_json::to_string(&s.mode_metrics)?,
    })
}

pub fn to_score_row(run_id: &str, config_id: &str, sc: &SoloScoreBreakdown) -> SoloScoreRow {
    SoloScoreRow {
        run_id: run_id.to_owned(),
        config_id: config_id.to_owned(),
        total: f64::from(sc.total),
        sk: f64::from(sc.sk),
        dr: f64::from(sc.dr),
        tn: f64::from(sc.tn),
        ae: f64::from(sc.ae),
        sf: f64::from(sc.sf),
        mn: f64::from(sc.mn),
        pass_phase0: sc.pass_phase0,
        notes: sc.notes.clone(),
    }
}

/// Evaluates Stage A (`Screen`): strictly `(Rnd, Grd, Clb32)` with zero weak `Pol` inversion.
pub fn evaluate_cell_screen(
    space: &MultiModeFactorSpace,
    cell: MultiModeCellId,
    cards: &Arc<[CardDef]>,
    params: &EvalStageParams<'_>,
) -> Result<CellEvalOutcome> {
    let cfg = cell_to_solo_config(space, cell)?;
    let prefix = mode_seed_prefix("screen", cfg.archetype.key());
    let rnd = eval_tier_parallel(&cfg, cards, SoloAgentTier::Random, params.games, &prefix)?;
    let grd = eval_tier_parallel(&cfg, cards, SoloAgentTier::Greedy, params.games, &prefix)?;
    let clb = eval_tier_parallel(&cfg, cards, SoloAgentTier::Ismcts32, params.games, &prefix)?;

    let score = compute_solo_screen_score(&rnd, &grd, &clb);
    let bundle = evaluate_audience_bundle(
        &cfg,
        &score,
        Some(SCREEN_AUDIENCE_SF_PLACEHOLDER),
        Some(SCREEN_AUDIENCE_MN_PLACEHOLDER),
        f64::from(clb.win_rate),
        f64::from(clb.avg_turns),
        f64::from(clb.pure_rotary_rate),
        f64::from(clb.stall_rotary_rate),
        params.base_mp_bgg,
        params.solo_voter_share,
    )?;
    let (score_se, appeal_se) = estimate_obs_se(SeSample {
        fidelity: EvalFidelity::Screen,
        clb_win_rate: f64::from(clb.win_rate),
        clb_games: params.games,
        primary_win_rate: f64::from(clb.win_rate),
        primary_games: params.games,
        oracle_win_rate: None,
        oracle_games: 0,
    });

    let eval_rows = vec![
        to_eval_row(params.run_id, &rnd)?,
        to_eval_row(params.run_id, &grd)?,
        to_eval_row(params.run_id, &clb)?,
    ];
    let config_id = cfg.config_id();
    let config_row = to_config_row(&cfg)?;
    let score_row = to_score_row(params.run_id, &config_id, &score);
    let obs = MultiModeObservation {
        cell,
        fidelity: EvalFidelity::Screen,
        score: f64::from(score.total),
        score_se,
        appeal: bundle.audience.solo_bgg,
        appeal_se,
    };
    let record = EvaluatedCellRecord {
        cell,
        config_id,
        archetype: cfg.archetype.key().to_owned(),
        label: cfg.label,
        fidelity: EvalFidelity::Screen,
        score: f64::from(score.total),
        audience: bundle.audience,
        high_minus_clb32: None,
        is_inverted: None,
    };

    Ok(CellEvalOutcome {
        record,
        observation: obs,
        config_row,
        eval_rows,
        score_row,
        ablation_rows: Vec::new(),
    })
}

/// Evaluates Stage B (`High`): `Exp128` + `Orc128` (default) or explicit `--model` `AZ` + `Oracle`,
/// plus namespaced paired-CRN ablations (`MN`) stored strictly in `solo_ablations` (never colliding
/// with `solo_configs` or polluting `solo_evaluations`).
pub fn evaluate_cell_high(
    space: &MultiModeFactorSpace,
    cell: MultiModeCellId,
    cards: &Arc<[CardDef]>,
    net: Option<&SoloFastNet>,
    screen_archive: &[SoloEvalRow],
    params: &EvalStageParams<'_>,
) -> Result<CellEvalOutcome> {
    let cfg = cell_to_solo_config(space, cell)?;
    let prefix = mode_seed_prefix("high", cfg.archetype.key());
    let rnd = eval_tier_parallel(&cfg, cards, SoloAgentTier::Random, params.games, &prefix)?;
    let grd = eval_tier_parallel(&cfg, cards, SoloAgentTier::Greedy, params.games, &prefix)?;
    let clb = eval_tier_parallel(&cfg, cards, SoloAgentTier::Ismcts32, params.games, &prefix)?;

    let (high, orc) = if let Some(n) = net {
        let az = eval_net_tier(
            &cfg,
            cards,
            n,
            SoloAgentTier::AlphaZero,
            SoloGumbelConfig::eval_az(params.az_sims),
            params.games,
            &prefix,
        )?;
        let az_orc = eval_net_tier(
            &cfg,
            cards,
            n,
            SoloAgentTier::AlphaZeroOracle,
            SoloGumbelConfig::eval_az_oracle(params.az_sims),
            params.oracle_games,
            &prefix,
        )?;
        (az, az_orc)
    } else {
        let exp = eval_tier_parallel(&cfg, cards, SoloAgentTier::Ismcts128, params.games, &prefix)?;
        let o = eval_tier_parallel(
            &cfg,
            cards,
            SoloAgentTier::Oracle128,
            params.oracle_games,
            &prefix,
        )?;
        (exp, o)
    };

    let high_minus_clb32 = f64::from(high.win_rate) - f64::from(clb.win_rate);
    let is_inverted = high.win_rate < clb.win_rate;
    if net.is_some() && high.win_rate < clb.win_rate + 0.03 {
        tracing::warn!(
            label = %cfg.label,
            az_wr = %format!("{:.3}", high.win_rate),
            clb32_wr = %format!("{:.3}", clb.win_rate),
            delta = %format!("{:+.3}", high_minus_clb32),
            "Neural AZ failed to clear Clb32 + 0.03 margin (OOD inversion signal)"
        );
    }

    let config_id = cfg.config_id();
    let abls = signature_ablations_for(&cfg);
    let jsd_seeds = params.games.clamp(4, 24);
    let mut signals = Vec::with_capacity(abls.len());
    let mut ablation_rows = Vec::with_capacity(abls.len());

    // Canonical CRN-aligned High-seed rows + archived Stage A `screen_*` rows inside one tx.
    let mut eval_rows = Vec::with_capacity(5 + screen_archive.len());
    eval_rows.extend(screen_archive.iter().cloned());
    eval_rows.push(to_eval_row(params.run_id, &rnd)?);
    eval_rows.push(to_eval_row(params.run_id, &grd)?);
    eval_rows.push(to_eval_row(params.run_id, &clb)?);
    eval_rows.push(to_eval_row(params.run_id, &high)?);
    eval_rows.push(to_eval_row(params.run_id, &orc)?);

    for abl in abls {
        let abl_eval = if let Some(n) = net {
            eval_net_tier(
                &abl.ablated,
                cards,
                n,
                SoloAgentTier::AlphaZero,
                SoloGumbelConfig::eval_az(params.az_sims),
                params.games,
                &prefix,
            )?
        } else {
            eval_tier_parallel(
                &abl.ablated,
                cards,
                SoloAgentTier::Ismcts128,
                params.games,
                &prefix,
            )?
        };
        let jsd = if let Some(n) = net {
            measure_paired_crn_policy_jsd_with_net_parallel(
                &cfg,
                &abl.ablated,
                cards,
                n,
                SoloGumbelConfig::eval_az(params.az_sims.clamp(4, 32)),
                jsd_seeds,
                &prefix,
            )
            .map_err(|e| anyhow::anyhow!("nn paired JSD error on {}: {e}", abl.ablated.label))?
        } else {
            measure_paired_crn_policy_jsd_parallel(
                &cfg,
                &abl.ablated,
                cards,
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32),
                jsd_seeds,
                &prefix,
            )
            .map_err(|e| anyhow::anyhow!("paired JSD error on {}: {e}", abl.ablated.label))?
        };
        let wr_delta = high.win_rate - abl_eval.win_rate;
        let prog_delta = high.avg_progress_norm - abl_eval.avg_progress_norm;
        // Namespace ablation IDs so 1-edit sibling configs never collide in `solo_configs` or
        // inject stray rows into `solo_evaluations`.
        let abl_ns_id = format!("{}#abl:{}", abl.ablated.config_id(), abl.kind);
        ablation_rows.push(SoloAblationRow {
            run_id: params.run_id.to_owned(),
            base_config_id: config_id.clone(),
            ablation_config_id: abl_ns_id,
            ablation_kind: abl.kind.to_owned(),
            win_rate_delta: f64::from(wr_delta),
            progress_delta: f64::from(prog_delta),
            policy_jsd: f64::from(jsd),
            num_seeds: i64::from(params.games),
        });
        signals.push(SoloAblationSignal {
            kind: abl.kind.to_owned(),
            win_delta: wr_delta,
            prog_delta,
            play_card_jsd: jsd,
        });
    }

    let score = compute_solo_score(&rnd, &grd, &clb, Some(&high), Some(&orc), &signals);
    let bundle = evaluate_audience_bundle(
        &cfg,
        &score,
        None,
        None,
        f64::from(clb.win_rate),
        f64::from(high.avg_turns),
        f64::from(high.pure_rotary_rate),
        f64::from(high.stall_rotary_rate),
        params.base_mp_bgg,
        params.solo_voter_share,
    )?;
    let (score_se, appeal_se) = estimate_obs_se(SeSample {
        fidelity: EvalFidelity::High,
        clb_win_rate: f64::from(clb.win_rate),
        clb_games: params.games,
        primary_win_rate: f64::from(high.win_rate),
        primary_games: params.games,
        oracle_win_rate: Some(f64::from(orc.win_rate)),
        oracle_games: params.oracle_games,
    });

    let config_row = to_config_row(&cfg)?;
    let score_row = to_score_row(params.run_id, &config_id, &score);
    let obs = MultiModeObservation {
        cell,
        fidelity: EvalFidelity::High,
        score: f64::from(score.total),
        score_se,
        appeal: bundle.audience.solo_bgg,
        appeal_se,
    };
    let record = EvaluatedCellRecord {
        cell,
        config_id,
        archetype: cfg.archetype.key().to_owned(),
        label: cfg.label,
        fidelity: EvalFidelity::High,
        score: f64::from(score.total),
        audience: bundle.audience,
        high_minus_clb32: Some(high_minus_clb32),
        is_inverted: Some(is_inverted),
    };

    Ok(CellEvalOutcome {
        record,
        observation: obs,
        config_row,
        eval_rows,
        score_row,
        ablation_rows,
    })
}
