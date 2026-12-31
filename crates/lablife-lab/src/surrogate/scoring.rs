use super::metrics::{MetricId, MetricVec, NUM_METRICS};
use serde::{Deserialize, Serialize};

#[inline]
fn band(x: f64, lo: f64, hi: f64, falloff: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if x >= lo && x <= hi {
        return 1.0;
    }
    let d = if x < lo { lo - x } else { x - hi };
    (1.0 - d / falloff.max(1e-6)).clamp(0.0, 1.0)
}

#[inline]
fn ramp_up(x: f64, start: f64, span: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    ((x - start) / span.max(1e-6)).clamp(0.0, 1.0)
}

#[inline]
fn ramp_down(x: f64, knee: f64, span: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    (1.0 - (x - knee).max(0.0) / span.max(1e-6)).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AiCellScore {
    pub pm: f64,
    pub sk: f64,
    pub pc: f64,
    pub ar: f64,
    pub fr: f64,
    pub ok: bool,
}

#[must_use]
pub fn score_cell_ai(raw_m: &[f64; NUM_METRICS], players: usize) -> AiCellScore {
    let m = MetricVec(*raw_m);
    // Calibrated Mix/2P spans accounting for 3P-6P cross-tier rank amplification `(1 + c_p/2)`
    // so 5P/6P skill separation retains real dynamic range instead of prematurely saturating at 1.0.
    let (ec_span, cp_span) = match players {
        2 => (0.42f64, 0.48f64),
        3 => (0.48, 0.54),
        4 => (0.44, 0.50),
        5 => (0.48, 0.52),
        _ => (0.42, 0.46),
    };
    let s_ec = ramp_up(m[MetricId::ExpMinusClb], 0.08, ec_span);
    let s_cp = ramp_up(m[MetricId::ClbMinusPol], 0.12, cp_span);
    let s_kl = band(m[MetricId::Kl], 0.15, 0.50, 0.14);
    // Avoid punishing strong tactical Q-spread with a narrow upper cliff: full score over [0.050, 0.35],
    // gentle falloff only for pathological runaway Q-spread (> 0.35).
    let qs_scaled = m[MetricId::QSpread] * (players as f64) * 0.5;
    let s_qs = if !qs_scaled.is_finite() {
        0.0
    } else if qs_scaled < 0.050 {
        (qs_scaled / 0.050).clamp(0.0, 1.0)
    } else if qs_scaled <= 0.35 {
        1.0
    } else {
        (1.0 - (qs_scaled - 0.35) / 0.30).clamp(0.0, 1.0)
    };
    let sk = (s_ec * 35.0 + s_cp * 25.0 + s_kl * 20.0 + s_qs * 20.0).clamp(0.0, 100.0);

    let rpp = m[MetricId::Turns] / (players as f64);
    let (rpp_lo, rpp_hi) = match players {
        2 => (15.0, 21.0),
        3 => (11.0, 16.0),
        4 => (9.0, 13.0),
        5 => (7.5, 11.0),
        _ => (6.5, 10.0),
    };
    let s_tot_t = band(m[MetricId::Turns], 32.0, 44.0, 18.0);
    let s_rpp = band(rpp, rpp_lo, rpp_hi, 5.0);
    let p95_knee = 50.0 + 4.0 * (players.saturating_sub(2) as f64);
    let s_p95 = ramp_down(m[MetricId::P95], p95_knee, 28.0);
    let s_cv = ramp_down(m[MetricId::Cv], 0.20, 0.25);
    let s_clean = ramp_down(m[MetricId::SdPlusDraw], 0.01, 0.18);
    let pc = (s_tot_t * 22.0 + s_rpp * 18.0 + s_p95 * 22.0 + s_cv * 14.0 + s_clean * 24.0)
        .clamp(0.0, 100.0);

    let s_late = band(m[MetricId::LateLc], 1.2, 5.5, 2.0);
    let s_close = band(m[MetricId::Close2nd], 0.3, 0.85, 0.25);
    // Player-count-normalized midpoint lift in [0, 1] (`0` = coinflip, `1` = 100% snowball):
    // rewards healthy mid-game progress (`0.25..0.65`) while penalizing both coinflips and runaway snowballs!
    let norm_mid = (m[MetricId::MidLift] - 1.0) / ((players as f64) - 1.0).max(1.0);
    let s_mid = band(norm_mid, 0.25, 0.65, 0.30);
    // Player-count-normalized runner-up margin knee: `second_s` is the maximum of `(N - 1)`
    // chasers, so 2P (1 chaser) naturally has a wider expected gap than 6P (5 chasers).
    let ru_knee = match players {
        2 => 0.32,
        3 => 0.27,
        4 => 0.23,
        5 => 0.21,
        _ => 0.19,
    };
    let s_ru = ramp_down(m[MetricId::RuMargin], ru_knee, 0.28);
    let s_loss = ramp_down(m[MetricId::UnclampLoss], 0.05, 0.18);
    let s_score_rate = ramp_up(m[MetricId::ScoringRate], 0.35, 0.22);
    let ar = (s_late * 20.0
        + s_close * 18.0
        + s_mid * 16.0
        + s_ru * 16.0
        + s_loss * 14.0
        + s_score_rate * 16.0)
        .clamp(0.0, 100.0);

    let s_seat = ramp_down(m[MetricId::SeatSkewExcess], 0.04, 0.16);
    let s_hp = ramp_up(m[MetricId::MinHp], 0.28, 0.30);
    let s_fz = ramp_down(m[MetricId::MaxFizzle], 0.005, 0.08);
    let s_bt = ramp_down(m[MetricId::BtSpread], 1.5, 2.5);
    let fr = (s_seat * 30.0 + s_hp * 25.0 + s_fz * 25.0 + s_bt * 20.0).clamp(0.0, 100.0);

    let p95_gate = 108.0 + 4.0 * (players.saturating_sub(4) as f64);
    let rpp_gate = match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    };
    let ok = raw_m.iter().all(|v| v.is_finite())
        && m[MetricId::SdPlusDraw] <= 0.2
        && m[MetricId::VoidLive] <= 3.5
        && m[MetricId::Ded] <= 5.0
        && m[MetricId::MaxFizzle] <= 0.1
        && m[MetricId::P95] <= p95_gate
        && rpp >= rpp_gate;

    let pm = 0.32 * sk + 0.20 * pc + 0.28 * ar + 0.20 * fr;
    AiCellScore {
        pm,
        sk,
        pc,
        ar,
        fr,
        ok,
    }
}

pub use lablife_core::Mulberry32;

pub struct NormalSampler {
    rng: Mulberry32,
    spare: Option<f64>,
}

impl NormalSampler {
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self {
            rng: Mulberry32::new(seed),
            spare: None,
        }
    }

    pub fn sample(&mut self) -> f64 {
        if let Some(val) = self.spare.take() {
            return val;
        }
        let u1 = self.rng.next_f64().max(1e-12);
        let u2 = self.rng.next_f64();
        let r = (-2.0 * u1.ln()).sqrt();
        let th = std::f64::consts::TAU * u2;
        self.spare = Some(r * th.sin());
        r * th.cos()
    }
}

#[must_use]
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        sorted[lo] * ((hi as f64) - pos) + sorted[hi] * (pos - (lo as f64))
    }
}

#[must_use]
pub fn compute_hypervolume(points: &[(f64, f64)], ref_x: f64, ref_y: f64) -> f64 {
    let mut valid: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|&(x, y)| x > ref_x && y > ref_y)
        .collect();
    valid.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut hv = 0.0;
    let mut max_y = ref_y;
    for (x, y) in valid {
        if y > max_y {
            hv += (x - ref_x) * (y - max_y);
            max_y = y;
        }
    }
    hv
}

// ================================================================================================
// Wave 1 & Wave 2 Statistical Accelerators:
// 1. Two-Regime Cross-Player-Count Hierarchical Ridge + Exact Algebraic Projection to Per-P
// 2. 5x5 Multi-Output Co-Kriging (Sigma_tau) + Correlated 5-Vector Cholesky Factor
// 3. Sherman-Morrison Rank-1 Precision Inverse Update (D-Optimal Equalization)
// 4. Pooled-Alpha Paired-CRN `pol0` MFMC + CRN Deal-Effect Centering + Margin Co-Kriging
// ================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline_4p() -> [f64; NUM_METRICS] {
        let mut m = [0.0f64; NUM_METRICS];
        m[MetricId::ExpMinusClb.index()] = 0.30;
        m[MetricId::ClbMinusPol.index()] = 0.35;
        m[MetricId::Kl.index()] = 0.14;
        m[MetricId::QSpread.index()] = 0.020; // qs_scaled = 0.040 at 4P
        m[MetricId::Turns.index()] = 40.0; // rpp = 10.0 at 4P
        m[MetricId::P95.index()] = 56.0;
        m[MetricId::Cv.index()] = 0.24;
        m[MetricId::SdPlusDraw.index()] = 0.0;
        m[MetricId::LateLc.index()] = 2.5;
        m[MetricId::Close2nd.index()] = 0.50;
        m[MetricId::MidLift.index()] = 2.2; // norm_mid = 0.40 at 4P
        m[MetricId::RuMargin.index()] = 0.28;
        m[MetricId::UnclampLoss.index()] = 0.08;
        m[MetricId::ScoringRate.index()] = 0.46;
        m[MetricId::SeatSkewExcess.index()] = 0.02;
        m[MetricId::MinHp.index()] = 0.48;
        m[MetricId::MaxFizzle.index()] = 0.005;
        m[MetricId::BtSpread.index()] = 3.0;
        m
    }

    #[test]
    fn recalibrated_knees_separate_live_regime_and_preserve_bounds_and_weights() {
        let base = baseline_4p();
        let sc = score_cell_ai(&base, 4);
        assert!(sc.ok);
        let expected_pm = 0.32 * sc.sk + 0.20 * sc.pc + 0.28 * sc.ar + 0.20 * sc.fr;
        assert!((sc.pm - expected_pm).abs() < 1e-12);
        // Live-regime 4P cells must stay strictly inside (0, 100) on all 4 pillars.
        for pillar in [sc.sk, sc.pc, sc.ar, sc.fr, sc.pm] {
            assert!(pillar > 0.0 && pillar < 100.0);
        }

        // Monotonic separation on tightened knees:
        let mut sharper_sk = base;
        sharper_sk[MetricId::Kl.index()] = 0.20;
        sharper_sk[MetricId::QSpread.index()] = 0.030;
        assert!(score_cell_ai(&sharper_sk, 4).sk > sc.sk + 1.5);

        let mut slower_tail = base;
        slower_tail[MetricId::P95.index()] = 70.0;
        slower_tail[MetricId::Cv.index()] = 0.34;
        assert!(score_cell_ai(&slower_tail, 4).pc < sc.pc - 15.0);

        let mut harsher_loss = base;
        harsher_loss[MetricId::UnclampLoss.index()] = 0.16;
        assert!(score_cell_ai(&harsher_loss, 4).ar < sc.ar - 5.0);

        let mut weaker_power = base;
        weaker_power[MetricId::MinHp.index()] = 0.32;
        assert!(score_cell_ai(&weaker_power, 4).fr < sc.fr - 10.0);

        let low = [0.0f64; NUM_METRICS];
        let high = [100.0f64; NUM_METRICS];
        for vec in [low, high] {
            for p in 2..=6 {
                let s = score_cell_ai(&vec, p);
                for v in [s.sk, s.pc, s.ar, s.fr, s.pm] {
                    assert!((0.0..=100.0).contains(&v) && v.is_finite());
                }
            }
        }
    }

    #[test]
    fn hard_disqualification_gates_remain_unchanged() {
        let base = baseline_4p();
        assert!(score_cell_ai(&base, 4).ok);

        let cases: [(usize, MetricId, f64); 8] = [
            (4, MetricId::SdPlusDraw, 0.201),
            (4, MetricId::VoidLive, 3.51),
            (4, MetricId::Ded, 5.01),
            (4, MetricId::MaxFizzle, 0.101),
            (4, MetricId::P95, 108.1),
            (6, MetricId::P95, 116.1),
            (2, MetricId::Turns, 19.9), // rpp 9.95 < 10.0
            (6, MetricId::Turns, 28.7), // rpp 4.78 < 4.8
        ];
        for (p, metric, bad_val) in cases {
            let mut m = base;
            m[metric.index()] = bad_val;
            assert!(!score_cell_ai(&m, p).ok);
        }
    }

    #[test]
    fn non_finite_inputs_fail_closed_with_bounded_scores() {
        let base = baseline_4p();
        let base_sc = score_cell_ai(&base, 4);
        assert!(base_sc.ok);

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let all_bad = [bad; NUM_METRICS];
            let s = score_cell_ai(&all_bad, 4);
            assert!(!s.ok);
            for v in [s.sk, s.pc, s.ar, s.fr, s.pm] {
                assert!(v.is_finite() && (0.0..=100.0).contains(&v));
                assert!((v - 0.0).abs() < 1e-12);
            }

            // Single non-finite metric on upper-bounded ramp must never coerce to 1.0 or pass `ok`.
            for metric in [
                MetricId::P95,
                MetricId::UnclampLoss,
                MetricId::Kl,
                MetricId::QSpread,
                MetricId::MinHp,
                MetricId::MaxFizzle,
                MetricId::DeadEnds,
            ] {
                let mut m = base;
                m[metric.index()] = bad;
                let ms = score_cell_ai(&m, 4);
                assert!(!ms.ok);
                for v in [ms.sk, ms.pc, ms.ar, ms.fr, ms.pm] {
                    assert!(v.is_finite() && (0.0..=100.0).contains(&v));
                }
                if !matches!(metric, MetricId::DeadEnds) {
                    assert!(ms.pm < base_sc.pm);
                }
            }
        }
    }
}
