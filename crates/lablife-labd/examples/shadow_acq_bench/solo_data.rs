//! Solo benchmark datasets, policies (including lower-kappa TS sweep & opt-in calibrated `tau2`
//! ablation), canonical SQLite complete-pair loader reusing `lablife_labd::solo::tuner_fit`, and
//! semi-synthetic multi-regime generator.

use crate::metrics::{fnv1a_step, keyed_normal};
use anyhow::{Context, Result, ensure};
use lablife_audience::solo::{SoloEvalProfileInput, try_evaluate_solo_eval_profile};
use lablife_audience::solo_space::solo_config_json_to_wave6_parts;
use lablife_lab::surrogate::{
    AcqDistribution, FactorAxisSpec, ModeSliceSpec, Mulberry32, MultiModeCellId,
    MultiModeFactorSpace, MultiModeResidualOptions, MultiModeSpaceSpec, SoloFactorSpaceSpec,
};
use lablife_labd::solo::audience::{
    DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE, extra_rules_count_from_config_json,
};
use lablife_labd::solo::screen_score::compute_screen_score_from_rows;
use lablife_labd::solo::tuner_fit::{
    SCREEN_AUDIENCE_MN_PLACEHOLDER, SCREEN_AUDIENCE_SF_PLACEHOLDER, encode_mode_levels,
    estimate_obs_se,
};
use lablife_store::solo::{SoloDatasetEvalRow, SoloSqliteReader};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use std::collections::HashMap;
use std::path::Path;

/// Opt-in calibrated residual variance bounds decoupling coefficient L2 regularization
/// (`score_prior_sd = 20.0`, `appeal_prior_sd = 0.80`) from cell-level residual variance (`tau2`).
pub const CALIBRATED_RES_OPTS: MultiModeResidualOptions = MultiModeResidualOptions {
    score_residual_init_sd: Some(2.0),
    score_residual_min_sd: Some(0.5),
    appeal_residual_init_sd: Some(0.08),
    appeal_residual_min_sd: Some(0.02),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoloFitMode {
    DefaultTau2,
    CalibratedTau2,
}

impl SoloFitMode {
    pub const fn residual_options(self) -> MultiModeResidualOptions {
        match self {
            Self::DefaultTau2 => MultiModeResidualOptions {
                score_residual_init_sd: None,
                score_residual_min_sd: None,
                appeal_residual_init_sd: None,
                appeal_residual_min_sd: None,
            },
            Self::CalibratedTau2 => CALIBRATED_RES_OPTS,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SoloPolicy {
    // Default production `tau2` (`tau2 >= 100` score, `>= 0.16` appeal).
    CurrentGreedy,
    UniformRandom,
    PureDOpt,
    CurrentPlusKbPure,
    GaussTsKb010Ep,
    GaussTsKb020Ep,
    GaussTsKb035Ep,
    GaussTsKb050Ep,
    GaussTsKb075Ep,
    GaussTsKb100Ep,
    StudentT5Kb010Ep,
    StudentT5Kb020Ep,
    StudentT5Kb035Ep,
    StudentT5Kb050Ep,
    StudentT5Kb075Ep,
    StudentT5Kb100Ep,
    // Opt-in calibrated `tau2` ablation (LOO residual variance decoupled from coef prior).
    CurrentGreedyCal,
    CurrentPlusKbCal,
    GaussTsKb020Cal,
    GaussTsKb035Cal,
    GaussTsKb050Cal,
    GaussTsKb075Cal,
    GaussTsKb100Cal,
    StudentT5Kb035Cal,
    StudentT5Kb050Cal,
    StudentT5Kb075Cal,
    StudentT5Kb100Cal,
}

impl SoloPolicy {
    pub const ALL: [Self; 27] = [
        Self::CurrentGreedy,
        Self::UniformRandom,
        Self::PureDOpt,
        Self::CurrentPlusKbPure,
        Self::GaussTsKb010Ep,
        Self::GaussTsKb020Ep,
        Self::GaussTsKb035Ep,
        Self::GaussTsKb050Ep,
        Self::GaussTsKb075Ep,
        Self::GaussTsKb100Ep,
        Self::StudentT5Kb010Ep,
        Self::StudentT5Kb020Ep,
        Self::StudentT5Kb035Ep,
        Self::StudentT5Kb050Ep,
        Self::StudentT5Kb075Ep,
        Self::StudentT5Kb100Ep,
        Self::CurrentGreedyCal,
        Self::CurrentPlusKbCal,
        Self::GaussTsKb020Cal,
        Self::GaussTsKb035Cal,
        Self::GaussTsKb050Cal,
        Self::GaussTsKb075Cal,
        Self::GaussTsKb100Cal,
        Self::StudentT5Kb035Cal,
        Self::StudentT5Kb050Cal,
        Self::StudentT5Kb075Cal,
        Self::StudentT5Kb100Cal,
    ];

    pub const fn fit_mode(self) -> SoloFitMode {
        match self {
            Self::CurrentGreedyCal
            | Self::CurrentPlusKbCal
            | Self::GaussTsKb020Cal
            | Self::GaussTsKb035Cal
            | Self::GaussTsKb050Cal
            | Self::GaussTsKb075Cal
            | Self::GaussTsKb100Cal
            | Self::StudentT5Kb035Cal
            | Self::StudentT5Kb050Cal
            | Self::StudentT5Kb075Cal
            | Self::StudentT5Kb100Cal => SoloFitMode::CalibratedTau2,
            Self::CurrentGreedy
            | Self::UniformRandom
            | Self::PureDOpt
            | Self::CurrentPlusKbPure
            | Self::GaussTsKb010Ep
            | Self::GaussTsKb020Ep
            | Self::GaussTsKb035Ep
            | Self::GaussTsKb050Ep
            | Self::GaussTsKb075Ep
            | Self::GaussTsKb100Ep
            | Self::StudentT5Kb010Ep
            | Self::StudentT5Kb020Ep
            | Self::StudentT5Kb035Ep
            | Self::StudentT5Kb050Ep
            | Self::StudentT5Kb075Ep
            | Self::StudentT5Kb100Ep => SoloFitMode::DefaultTau2,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::CurrentGreedy => "Current Solo (default τ²)",
            Self::UniformRandom => "Uniform Eligible Random",
            Self::PureDOpt => "Pure D-Optimal (Stage-Matched KB)",
            Self::CurrentPlusKbPure => "Current Solo + KB (default τ²)",
            Self::GaussTsKb010Ep => "Gaussian TS+KB (κ=0.10, def)",
            Self::GaussTsKb020Ep => "Gaussian TS+KB (κ=0.20, def)",
            Self::GaussTsKb035Ep => "Gaussian TS+KB (κ=0.35, def)",
            Self::GaussTsKb050Ep => "Gaussian TS+KB (κ=0.50, def)",
            Self::GaussTsKb075Ep => "Gaussian TS+KB (κ=0.75, def)",
            Self::GaussTsKb100Ep => "Gaussian TS+KB (κ=1.00, def)",
            Self::StudentT5Kb010Ep => "Student-t5 TS+KB (κ=0.10, def)",
            Self::StudentT5Kb020Ep => "Student-t5 TS+KB (κ=0.20, def)",
            Self::StudentT5Kb035Ep => "Student-t5 TS+KB (κ=0.35, def)",
            Self::StudentT5Kb050Ep => "Student-t5 TS+KB (κ=0.50, def)",
            Self::StudentT5Kb075Ep => "Student-t5 TS+KB (κ=0.75, def)",
            Self::StudentT5Kb100Ep => "Student-t5 TS+KB (κ=1.00, def)",
            Self::CurrentGreedyCal => "Current Solo (cal τ²)",
            Self::CurrentPlusKbCal => "Current Solo + KB (cal τ²)",
            Self::GaussTsKb020Cal => "Gaussian TS+KB (κ=0.20, cal τ²)",
            Self::GaussTsKb035Cal => "Gaussian TS+KB (κ=0.35, cal τ²)",
            Self::GaussTsKb050Cal => "Gaussian TS+KB (κ=0.50, cal τ²)",
            Self::GaussTsKb075Cal => "Gaussian TS+KB (κ=0.75, cal τ²)",
            Self::GaussTsKb100Cal => "Gaussian TS+KB (κ=1.00, cal τ²)",
            Self::StudentT5Kb035Cal => "Student-t5 TS+KB (κ=0.35, cal τ²)",
            Self::StudentT5Kb050Cal => "Student-t5 TS+KB (κ=0.50, cal τ²)",
            Self::StudentT5Kb075Cal => "Student-t5 TS+KB (κ=0.75, cal τ²)",
            Self::StudentT5Kb100Cal => "Student-t5 TS+KB (κ=1.00, cal τ²)",
        }
    }

    pub const fn unified_params(self) -> Option<(AcqDistribution, f64, bool)> {
        let t5 = AcqDistribution::StudentT { df_nu: 5.0 };
        let g = AcqDistribution::Gaussian;
        match self {
            Self::GaussTsKb010Ep => Some((g, 0.10, false)),
            Self::GaussTsKb020Ep | Self::GaussTsKb020Cal => Some((g, 0.20, false)),
            Self::GaussTsKb035Ep | Self::GaussTsKb035Cal => Some((g, 0.35, false)),
            Self::GaussTsKb050Ep | Self::GaussTsKb050Cal => Some((g, 0.50, false)),
            Self::GaussTsKb075Ep | Self::GaussTsKb075Cal => Some((g, 0.75, false)),
            Self::GaussTsKb100Ep | Self::GaussTsKb100Cal => Some((g, 1.00, false)),
            Self::StudentT5Kb010Ep => Some((t5, 0.10, false)),
            Self::StudentT5Kb020Ep => Some((t5, 0.20, false)),
            Self::StudentT5Kb035Ep | Self::StudentT5Kb035Cal => Some((t5, 0.35, false)),
            Self::StudentT5Kb050Ep | Self::StudentT5Kb050Cal => Some((t5, 0.50, false)),
            Self::StudentT5Kb075Ep | Self::StudentT5Kb075Cal => Some((t5, 0.75, false)),
            Self::StudentT5Kb100Ep | Self::StudentT5Kb100Cal => Some((t5, 1.00, false)),
            Self::CurrentGreedy
            | Self::UniformRandom
            | Self::PureDOpt
            | Self::CurrentPlusKbPure
            | Self::CurrentGreedyCal
            | Self::CurrentPlusKbCal => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PairOutcome {
    pub screen_score: f64,
    pub screen_se: f64,
    pub screen_appeal: f64,
    pub screen_appeal_se: f64,
    pub high_score: f64,
    pub high_se: f64,
    pub high_appeal: f64,
    pub high_appeal_se: f64,
    pub true_high_score: f64,
    pub true_high_appeal: f64,
}

#[derive(Debug, Clone, Copy)]
pub enum SemiSyntheticRegime {
    LinearGaussian,
    RareInteraction,
    OutlierShockOmitted,
}

impl SemiSyntheticRegime {
    pub const fn label(self) -> &'static str {
        match self {
            Self::LinearGaussian => "Linear-Gaussian Truth (matched SEs)",
            Self::RareInteraction => "Rare Representable Interaction (+10 spike, matched SEs)",
            Self::OutlierShockOmitted => "Outlier Latent Cell Shocks + Omitted 3-Way Interaction",
        }
    }
}

pub async fn load_complete_pairs_from_sqlite(
    db_path: &Path,
    space: &MultiModeFactorSpace,
) -> Result<(HashMap<MultiModeCellId, PairOutcome>, u64)> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true);
    let mut conn = SqliteConnection::connect_with(&opts).await?;
    let mut tx = conn.begin().await?;
    let snap = SoloSqliteReader::read_dataset_snapshot(&mut tx).await?;
    tx.commit().await?;
    conn.close().await?;

    let mut evals_by_cfg: HashMap<&str, HashMap<&str, &SoloDatasetEvalRow>> = HashMap::new();
    for ev in &snap.evals {
        evals_by_cfg
            .entry(ev.config_id.as_str())
            .or_default()
            .insert(ev.agent_tier.as_str(), ev);
    }

    let mut out = HashMap::new();
    let mut cfg_rows: Vec<&_> = snap.configs.iter().collect();
    cfg_rows.sort_by(|a, b| a.config_id.cmp(&b.config_id));
    let mut fp = 0xcbf2_9ce4_8422_2325u64;

    for row in cfg_rows {
        if row.is_control || !row.total.is_finite() {
            continue;
        }
        if !row.sk.is_finite()
            || !row.dr.is_finite()
            || !row.tn.is_finite()
            || !row.ae.is_finite()
            || !row.sf.is_finite()
            || !row.mn.is_finite()
        {
            continue;
        }
        let Some((mode_id, levels)) = solo_config_json_to_wave6_parts(&row.config_json) else {
            continue;
        };
        let Some(cell) = encode_mode_levels(space, mode_id, &levels) else {
            continue;
        };
        let Some(tiers) = evals_by_cfg.get(row.config_id.as_str()) else {
            continue;
        };
        let Some(high_ev) = tiers.get("az").or_else(|| tiers.get("exp128")).copied() else {
            continue;
        };
        let orc_ev = tiers.get("az_orc").or_else(|| tiers.get("orc128")).copied();
        let Some((rnd_r, grd_r, clb_r)) = tiers
            .get("screen_rnd")
            .zip(tiers.get("screen_grd"))
            .zip(tiers.get("screen_clb32"))
            .map(|((a, b), c)| (*a, *b, *c))
        else {
            continue;
        };

        let extra = extra_rules_count_from_config_json(mode_id, &row.config_json).unwrap_or(0);
        let sc = compute_screen_score_from_rows(rnd_r, grd_r, clb_r);
        let s_clb_wr = clb_r.win_rate.clamp(0.0, 1.0);
        let s_clb_games = clb_r.num_games.max(1) as u32;
        let s_in = SoloEvalProfileInput {
            archetype: mode_id.to_owned(),
            label: row.label.clone(),
            sk: sc.sk,
            dr: sc.dr,
            tn: sc.tn,
            ae: sc.ae,
            sf: SCREEN_AUDIENCE_SF_PLACEHOLDER,
            mn: SCREEN_AUDIENCE_MN_PLACEHOLDER,
            win_rate: s_clb_wr,
            avg_turns: clb_r.avg_turns.clamp(6.0, 50.0),
            pure_rotary_rate: clb_r.pure_rotary_rate.clamp(0.0, 1.0),
            stall_rotary_rate: clb_r.stall_rotary_rate.unwrap_or(0.0).clamp(0.0, 1.0),
            extra_rules_count: extra,
        };

        let clb_hi = tiers.get("clb32").copied();
        let h_clb_wr = clb_hi
            .map_or(high_ev.win_rate, |c| c.win_rate)
            .clamp(0.0, 1.0);
        let h_clb_games = clb_hi.map_or(high_ev.num_games, |c| c.num_games).max(1) as u32;
        let h_pri_games = high_ev.num_games.max(1) as u32;
        let orc_meta = orc_ev.map(|o| (o.win_rate, o.num_games.max(1) as u32));
        let h_in = SoloEvalProfileInput {
            archetype: mode_id.to_owned(),
            label: row.label.clone(),
            sk: row.sk,
            dr: row.dr,
            tn: row.tn,
            ae: row.ae,
            sf: row.sf,
            mn: row.mn,
            win_rate: h_clb_wr,
            avg_turns: high_ev.avg_turns.clamp(6.0, 50.0),
            pure_rotary_rate: high_ev.pure_rotary_rate.clamp(0.0, 1.0),
            stall_rotary_rate: high_ev.stall_rotary_rate.unwrap_or(0.0).clamp(0.0, 1.0),
            extra_rules_count: extra,
        };
        let Ok(sb) =
            try_evaluate_solo_eval_profile(&s_in, DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE)
        else {
            continue;
        };
        let Ok(hb) =
            try_evaluate_solo_eval_profile(&h_in, DEFAULT_BASE_MP_BGG, DEFAULT_SOLO_VOTER_SHARE)
        else {
            continue;
        };
        if !sc.total.is_finite()
            || !sb.audience.solo_bgg.is_finite()
            || !hb.audience.solo_bgg.is_finite()
        {
            continue;
        }
        let (screen_se, screen_appeal_se) =
            estimate_obs_se(false, s_clb_wr, s_clb_games, s_clb_wr, s_clb_games, None);
        let (high_se, high_appeal_se) = estimate_obs_se(
            true,
            h_clb_wr,
            h_clb_games,
            high_ev.win_rate,
            h_pri_games,
            orc_meta,
        );
        fp = fnv1a_step(fp, row.config_id.as_bytes());
        for v in [
            sc.total,
            screen_se,
            sb.audience.solo_bgg,
            screen_appeal_se,
            row.total,
            high_se,
            hb.audience.solo_bgg,
            high_appeal_se,
        ] {
            fp = fnv1a_step(fp, &v.to_bits().to_le_bytes());
        }
        out.insert(
            cell,
            PairOutcome {
                screen_score: sc.total,
                screen_se,
                screen_appeal: sb.audience.solo_bgg,
                screen_appeal_se,
                high_score: row.total,
                high_se,
                high_appeal: hb.audience.solo_bgg,
                high_appeal_se,
                true_high_score: row.total,
                true_high_appeal: hb.audience.solo_bgg,
            },
        );
    }
    ensure!(
        !out.is_empty(),
        "zero complete pairs loaded from {}",
        db_path.display()
    );
    Ok((out, fp))
}

pub fn build_compact_4mode_space() -> Result<MultiModeFactorSpace> {
    let make_mode = |id: &str| ModeSliceSpec {
        mode_id: id.to_owned(),
        space: SoloFactorSpaceSpec {
            axes: vec![
                FactorAxisSpec::new("deck", ["22", "26", "30", "34"]),
                FactorAxisSpec::new("target", ["7", "9", "11", "13"]),
                FactorAxisSpec::new("twist", ["a", "b", "c"]),
                FactorAxisSpec::new("risk", ["low", "mid", "high"]),
            ],
            forbidden_pairs: Vec::new(),
            interactions: vec![
                ("twist".into(), "c".into(), "risk".into(), "high".into()),
                ("deck".into(), "22".into(), "target".into(), "13".into()),
            ],
        },
    };
    let spec = MultiModeSpaceSpec {
        modes: vec![
            make_mode("m0"),
            make_mode("m1"),
            make_mode("m2"),
            make_mode("m3"),
        ],
        shared_axes: vec!["deck".to_owned()],
    };
    Ok(MultiModeFactorSpace::try_new(&spec)?)
}

pub struct SoloEnv {
    pub active_cells: Vec<MultiModeCellId>,
    pub holdout_cells: Vec<MultiModeCellId>,
    pub outcomes: HashMap<MultiModeCellId, PairOutcome>,
    pub anchors: Vec<MultiModeCellId>,
}

pub fn synthesize_solo_env(
    space: &MultiModeFactorSpace,
    env_id: u64,
    regime: SemiSyntheticRegime,
) -> Result<SoloEnv> {
    let all_cells = space.enumerate_coherent_cells();
    let d = space.dim();
    let mut beta_s = vec![0.0; d];
    let mut beta_a = vec![0.0; d];
    beta_s[0] = 74.0;
    beta_a[0] = 7.28;
    for j in 1..d {
        beta_s[j] = 2.6 * keyed_normal(env_id, j as u64, 1, 1);
        beta_a[j] = 0.08 * keyed_normal(env_id, j as u64, 1, 2);
    }
    let mode_delta_s: Vec<f64> = (0..space.mode_count())
        .map(|m| 3.5 * keyed_normal(env_id, m as u64, 2, 1))
        .collect();
    let mode_delta_a: Vec<f64> = (0..space.mode_count())
        .map(|m| 0.10 * keyed_normal(env_id, m as u64, 2, 2))
        .collect();

    let spike_mode = (env_id as usize) % space.mode_count();
    let mut outcomes = HashMap::with_capacity(all_cells.len());
    for (ci, &cell) in all_cells.iter().enumerate() {
        let row = space.encode_cell(cell).context("encode solo cell")?;
        let mut s_lin = 0.0;
        let mut a_lin = 0.0;
        for (&idx, &v) in row.idx.iter().zip(&row.val) {
            s_lin += v * beta_s[usize::from(idx)];
            a_lin += v * beta_a[usize::from(idx)];
        }
        let lvls = space.cell_axis_levels(cell).unwrap_or_default();
        let is_rare_pair = cell.mode_idx == spike_mode
            && lvls.get("twist").map(String::as_str) == Some("c")
            && lvls.get("risk").map(String::as_str) == Some("high");
        let is_omitted_3way = is_rare_pair && lvls.get("target").map(String::as_str) == Some("9");

        let extra_s = match regime {
            SemiSyntheticRegime::LinearGaussian => 0.0,
            SemiSyntheticRegime::RareInteraction => {
                if is_rare_pair {
                    10.0
                } else {
                    0.0
                }
            }
            SemiSyntheticRegime::OutlierShockOmitted => {
                let shock = if keyed_normal(env_id, ci as u64, 9, 1).abs() > 2.2 {
                    4.5 * keyed_normal(env_id, ci as u64, 9, 2)
                } else {
                    0.0
                };
                shock + if is_omitted_3way { 11.0 } else { 0.0 }
            }
        };
        let extra_a = if matches!(
            regime,
            SemiSyntheticRegime::RareInteraction | SemiSyntheticRegime::OutlierShockOmitted
        ) && is_rare_pair
        {
            0.22
        } else {
            0.0
        };

        let true_high_s = s_lin + extra_s + mode_delta_s[cell.mode_idx];
        let true_high_a = a_lin + extra_a + mode_delta_a[cell.mode_idx];
        let screen_sd = 2.2;
        let screen_a_sd = 0.08;
        let high_sd = 1.0;
        let high_a_sd = 0.04;
        outcomes.insert(
            cell,
            PairOutcome {
                screen_score: s_lin + extra_s + screen_sd * keyed_normal(env_id, ci as u64, 3, 1),
                screen_se: screen_sd,
                screen_appeal: a_lin
                    + extra_a
                    + screen_a_sd * keyed_normal(env_id, ci as u64, 3, 2),
                screen_appeal_se: screen_a_sd,
                high_score: true_high_s + high_sd * keyed_normal(env_id, ci as u64, 4, 1),
                high_se: high_sd,
                high_appeal: true_high_a + high_a_sd * keyed_normal(env_id, ci as u64, 4, 2),
                high_appeal_se: high_a_sd,
                true_high_score: true_high_s,
                true_high_appeal: true_high_a,
            },
        );
    }

    let mut active_cells = Vec::new();
    let mut holdout_cells = Vec::new();
    let mut anchors = Vec::new();
    let mut rng = Mulberry32::new((env_id as u32).wrapping_mul(17).max(1));
    for m in 0..space.mode_count() {
        let mut mc: Vec<MultiModeCellId> = all_cells
            .iter()
            .copied()
            .filter(|c| c.mode_idx == m)
            .collect();
        if mc.is_empty() {
            continue;
        }
        let last = mc.len() - 1;
        for i in 0..mc.len() {
            let j = i + (rng.next_f64() * ((mc.len() - i) as f64)).floor() as usize;
            mc.swap(i, j.min(last));
        }
        let n_hold = (mc.len() / 5).max(1).min(mc.len().saturating_sub(1));
        holdout_cells.extend_from_slice(&mc[..n_hold]);
        let act = &mc[n_hold..];
        active_cells.extend_from_slice(act);
        for &a in act.iter().take(2) {
            anchors.push(a);
        }
    }
    ensure!(
        !active_cells.is_empty() && !holdout_cells.is_empty(),
        "synthesized Solo environment must have non-empty active and holdout sets"
    );
    Ok(SoloEnv {
        active_cells,
        holdout_cells,
        outcomes,
        anchors,
    })
}
