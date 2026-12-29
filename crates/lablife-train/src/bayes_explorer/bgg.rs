use super::types::{BggGradVec, to_telemetry_slice};
use anyhow::{Context, Result};
use lablife_audience::{
    AudienceInput, AvatarCohortDeck, BggCqrModelV3, CqrAudienceSummaryInput, CqrTelemetryInput,
    PlayerCountTelemetrySlice, evaluate_cqr_ruleset, evaluate_single_permutation,
    load_cqr_model_v3,
};
use lablife_lab::surrogate::{
    CartesianSpace, GridConfig, MetricId, NUM_METRICS, PLAYERS, PRIMARY_PLAYERS, score_cell_ai,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn discover_and_load_cqr_model(
    cohorts_path: &Path,
) -> Result<Option<Arc<BggCqrModelV3>>> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = cohorts_path.parent() {
        candidates.push(parent.join("bgg-cqr-runtime-model.json"));
    }
    candidates.push(PathBuf::from("data/audience/bgg-cqr-runtime-model.json"));
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/audience/bgg-cqr-runtime-model.json"),
    );
    for path in candidates {
        if path.exists() {
            let model = load_cqr_model_v3(&path)?;
            eprintln!(
                "[rust-bayes-explore] Loaded BGG CQR v3 runtime model from {} (v{}, hash={})",
                path.display(),
                model.version,
                model.feature_spec_hash
            );
            return Ok(Some(Arc::new(model)));
        }
    }
    Ok(None)
}

fn eval_bgg_from_anchor_metrics(
    cfg: &GridConfig,
    metrics_5: &[[f64; NUM_METRICS]; 5],
    deck: &AvatarCohortDeck,
    cqr_model: Option<&BggCqrModelV3>,
) -> Result<f64> {
    let slices: Vec<PlayerCountTelemetrySlice> = PRIMARY_PLAYERS
        .iter()
        .enumerate()
        .map(|(pi, &p)| to_telemetry_slice(p, &metrics_5[pi]))
        .collect();
    let aud = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "anchor",
            label: "anchor",
            ruleset: &cfg.ruleset,
            slices: &slices,
        },
        deck,
    );
    if let Some(model) = cqr_model {
        let n_p = PRIMARY_PLAYERS.len() as f64;
        let (mut sk_s, mut pc_s, mut ar_s, mut fr_s) = (0.0, 0.0, 0.0, 0.0);
        let (mut tr_s, mut p95_m, mut sd_s, mut ls_s) = (0.0, 0.0f64, 0.0, 0.0);
        let (mut de_s, mut vl_s, mut sr_s) = (0.0, 0.0, 0.0);
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            let m = &metrics_5[pi];
            let sc = score_cell_ai(m, p);
            sk_s += sc.sk;
            pc_s += sc.pc;
            ar_s += sc.ar;
            fr_s += sc.fr;
            tr_s += m[MetricId::Turns.index()];
            p95_m = p95_m.max(m[MetricId::P95.index()]);
            sd_s += m[MetricId::SdPlusDraw.index()];
            ls_s += m[MetricId::UnclampLoss.index()];
            de_s += m[MetricId::Ded.index()];
            vl_s += m[MetricId::VoidLive.index()];
            sr_s += m[MetricId::ScoringRate.index()];
        }
        let ai_in = CqrTelemetryInput {
            skill: sk_s / n_p,
            pacing: pc_s / n_p,
            arc: ar_s / n_p,
            fairness: fr_s / n_p,
            turns: tr_s / n_p,
            p95: p95_m,
            sd_pct: (sd_s / n_p) * 100.0,
            loss_pct: (ls_s / n_p) * 100.0,
            ded: de_s / n_p,
            vl: vl_s / n_p,
            avg_n: 36.0,
            scoring_rate: Some(sr_s / n_p),
        };
        let aud_in = CqrAudienceSummaryInput {
            loss_aversion: aud.loss_aversion,
            teach_min: Some(aud.teach_min),
            play_time_min: Some(aud.play_time_min_exact),
        };
        let res =
            evaluate_cqr_ruleset(model, &cfg.axes, &ai_in, &aud_in, None).with_context(|| {
                format!(
                    "fail-loud CQR v3 anchor evaluation for config '{}'",
                    cfg.key
                )
            })?;
        return Ok(res.raw_mean_bgg);
    }
    Ok(aud.coalition)
}

pub(super) fn compute_bgg_gradients(
    space: &CartesianSpace,
    deck: &AvatarCohortDeck,
    cqr_model: Option<&BggCqrModelV3>,
) -> Result<HashMap<usize, BggGradVec>> {
    // Average central-difference BGG gradients over up to 5 evenly-spaced representative configs
    // directly on the active CQR v3 objective (falling back to legacy coalition only if absent).
    let n_anchors = space.per_board_total.clamp(1, 5);
    let anchors: Vec<GridConfig> = (0..n_anchors)
        .map(|k| {
            let idx = if n_anchors <= 1 {
                0
            } else {
                (k * (space.per_board_total - 1)) / (n_anchors - 1)
            };
            space.decode_index(space.boards[0], idx)
        })
        .collect();
    let anchor_metrics: [[f64; NUM_METRICS]; 5] = std::array::from_fn(|pi| {
        let p = PLAYERS[pi];
        let turns = match p {
            2 => 40.0,
            3 => 42.0,
            4 => 44.0,
            5 => 46.0,
            _ => 48.0,
        };
        let mut m = [0.0f64; NUM_METRICS];
        m[MetricId::ExpMinusClb.index()] = 0.50;
        m[MetricId::ClbMinusPol.index()] = 0.55;
        m[MetricId::Kl.index()] = 0.25;
        m[MetricId::QSpread.index()] = 0.08;
        m[MetricId::Turns.index()] = turns;
        m[MetricId::P95.index()] = turns + 18.0;
        m[MetricId::Cv.index()] = 0.22;
        m[MetricId::SdPlusDraw.index()] = 0.045;
        m[MetricId::LateLc.index()] = 2.6;
        m[MetricId::Close2nd.index()] = 0.55;
        m[MetricId::MidLift.index()] = 1.0 + 0.45 * ((p - 1) as f64);
        m[MetricId::RuMargin.index()] = 0.16;
        m[MetricId::UnclampLoss.index()] = 0.09;
        m[MetricId::ScoringRate.index()] = 0.45;
        m[MetricId::SeatSkewExcess.index()] = 0.02;
        m[MetricId::MinHp.index()] = 0.35;
        m[MetricId::MaxFizzle.index()] = 0.03;
        m[MetricId::BtSpread.index()] = 1.4;
        m[MetricId::VoidLive.index()] = 0.75;
        m[MetricId::Ded.index()] = 0.20;
        m[MetricId::DeadEnds.index()] = 1.6;
        m[MetricId::Voids.index()] = 2.2;
        m
    });

    let mut out = HashMap::new();
    let inv_n = 1.0 / (anchors.len() as f64);
    for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
        let eval_central = |delta: f64, mut_fn: fn(&mut [f64; NUM_METRICS], f64)| -> Result<f64> {
            let mut pert_hi = anchor_metrics;
            mut_fn(&mut pert_hi[pi], delta);
            let mut pert_lo = anchor_metrics;
            mut_fn(&mut pert_lo[pi], -delta);
            let mut sum = 0.0;
            for cfg in &anchors {
                let s_hi = eval_bgg_from_anchor_metrics(cfg, &pert_hi, deck, cqr_model)?;
                let s_lo = eval_bgg_from_anchor_metrics(cfg, &pert_lo, deck, cqr_model)?;
                sum += (s_hi - s_lo) / (2.0 * delta);
            }
            Ok(sum * inv_n)
        };

        out.insert(
            p,
            BggGradVec {
                turns: eval_central(4.0, |m, d| {
                    m[MetricId::Turns.index()] = (m[MetricId::Turns.index()] + d).max(12.0);
                    m[MetricId::P95.index()] = (m[MetricId::P95.index()] + d * 1.2).max(18.0);
                })?,
                sd_plus_draw: eval_central(0.03, |m, d| {
                    m[MetricId::SdPlusDraw.index()] =
                        (m[MetricId::SdPlusDraw.index()] + d).clamp(0.0, 1.0);
                })?,
                unclamp_loss: eval_central(0.03, |m, d| {
                    m[MetricId::UnclampLoss.index()] =
                        (m[MetricId::UnclampLoss.index()] + d).clamp(0.0, 1.0);
                })?,
                void_live: eval_central(0.30, |m, d| {
                    m[MetricId::VoidLive.index()] = (m[MetricId::VoidLive.index()] + d).max(0.0);
                })?,
                ded: eval_central(0.15, |m, d| {
                    m[MetricId::Ded.index()] = (m[MetricId::Ded.index()] + d).max(0.0);
                })?,
                max_fizzle: eval_central(0.02, |m, d| {
                    m[MetricId::MaxFizzle.index()] =
                        (m[MetricId::MaxFizzle.index()] + d).clamp(0.0, 1.0);
                })?,
                dead_ends: eval_central(0.5, |m, d| {
                    m[MetricId::DeadEnds.index()] = (m[MetricId::DeadEnds.index()] + d).max(0.0);
                })?,
                voids: eval_central(0.5, |m, d| {
                    m[MetricId::Voids.index()] = (m[MetricId::Voids.index()] + d).max(0.0);
                })?,
                skill_lift: eval_central(0.06, |m, d| {
                    m[MetricId::ExpMinusClb.index()] =
                        (m[MetricId::ExpMinusClb.index()] + d).clamp(-0.5, 1.0);
                    m[MetricId::ClbMinusPol.index()] =
                        (m[MetricId::ClbMinusPol.index()] + d).clamp(-0.5, 1.0);
                })?,
                scoring_rate: eval_central(0.06, |m, d| {
                    m[MetricId::ScoringRate.index()] =
                        (m[MetricId::ScoringRate.index()] + d).clamp(0.0, 1.0);
                })?,
            },
        );
    }
    Ok(out)
}
