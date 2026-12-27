use super::metrics::{MetricId, MetricVec, NUM_METRICS};
use serde::{Deserialize, Serialize};


#[inline]
fn band(x: f64, lo: f64, hi: f64, falloff: f64) -> f64 {
    if x >= lo && x <= hi {
        return 1.0;
    }
    let d = if x < lo { lo - x } else { x - hi };
    (1.0 - d / falloff.max(1e-6)).clamp(0.0, 1.0)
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
    let s_ec = ((m[MetricId::ExpMinusClb] - 0.08) / ec_span).clamp(0.0, 1.0);
    let s_cp = ((m[MetricId::ClbMinusPol] - 0.12) / cp_span).clamp(0.0, 1.0);
    let s_kl = band(m[MetricId::Kl], 0.08, 0.55, 0.15);
    // Avoid punishing strong tactical Q-spread with a narrow upper cliff: full score over [0.025, 0.35],
    // gentle falloff only for pathological runaway Q-spread (> 0.35).
    let qs_scaled = m[MetricId::QSpread] * (players as f64) * 0.5;
    let s_qs = if qs_scaled < 0.025 {
        (qs_scaled / 0.025).clamp(0.0, 1.0)
    } else if qs_scaled <= 0.35 {
        1.0
    } else {
        (1.0 - (qs_scaled - 0.35) / 0.30).clamp(0.0, 1.0)
    };
    let sk = (s_ec * 35.0 + s_cp * 25.0 + s_kl * 20.0 + s_qs * 20.0).clamp(0.0, 100.0);

    let rpp = m[MetricId::Turns] / (players as f64);
    let (rpp_lo, rpp_hi) = match players {
        2 => (14.0, 24.0),
        3 => (11.0, 18.0),
        4 => (9.0, 15.0),
        5 => (7.5, 13.0),
        _ => (6.5, 11.0),
    };
    let s_tot_t = band(m[MetricId::Turns], 34.0, 58.0, 24.0);
    let s_rpp = band(rpp, rpp_lo, rpp_hi, 6.0);
    let p95_knee = 72.0 + 5.0 * (players.saturating_sub(4) as f64);
    let s_p95 = (1.0 - (m[MetricId::P95] - p95_knee).max(0.0) / 40.0).clamp(0.0, 1.0);
    let s_cv = (1.0 - (m[MetricId::Cv] - 0.32).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_clean = (1.0 - (m[MetricId::SdPlusDraw] - 0.05).max(0.0) / 0.25).clamp(0.0, 1.0);
    let pc = (s_tot_t * 24.0 + s_rpp * 20.0 + s_p95 * 16.0 + s_cv * 12.0 + s_clean * 28.0)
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
        2 => 0.36,
        3 => 0.30,
        4 => 0.26,
        5 => 0.24,
        _ => 0.22,
    };
    let s_ru = (1.0 - (m[MetricId::RuMargin] - ru_knee).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_loss = (1.0 - (m[MetricId::UnclampLoss] - 0.32).max(0.0) / 0.35).clamp(0.0, 1.0);
    let s_score_rate = ((m[MetricId::ScoringRate] - 0.35) / 0.30).clamp(0.0, 1.0);
    let ar = (s_late * 22.0
        + s_close * 20.0
        + s_mid * 18.0
        + s_ru * 15.0
        + s_loss * 15.0
        + s_score_rate * 10.0)
        .clamp(0.0, 100.0);

    let s_seat = (1.0 - (m[MetricId::SeatSkewExcess] - 0.04).max(0.0) / 0.16).clamp(0.0, 1.0);
    let s_hp = ((m[MetricId::MinHp] - 0.18) / 0.18).clamp(0.0, 1.0);
    let s_fz = (1.0 - (m[MetricId::MaxFizzle] - 0.02).max(0.0) / 0.1).clamp(0.0, 1.0);
    let s_bt = (1.0 - (m[MetricId::BtSpread] - 1.5).max(0.0) / 2.5).clamp(0.0, 1.0);
    let fr = (s_seat * 30.0 + s_hp * 25.0 + s_fz * 25.0 + s_bt * 20.0).clamp(0.0, 100.0);

    let p95_gate = 108.0 + 4.0 * (players.saturating_sub(4) as f64);
    let rpp_gate = match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    };
    let ok = m[MetricId::SdPlusDraw] <= 0.2
        && m[MetricId::VoidLive] <= 3.5
        && m[MetricId::Ded] <= 5.0
        && m[MetricId::MaxFizzle] <= 0.1
        && m[MetricId::P95] <= p95_gate
        && rpp >= rpp_gate;

    let pm = 0.3 * sk + 0.3 * pc + 0.25 * ar + 0.15 * fr;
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
