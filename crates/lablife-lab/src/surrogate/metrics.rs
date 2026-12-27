use crate::row::{CellUncertaintySummary, LabRow, dup_deal_len_for_players};


pub const NUM_METRICS: usize = 22;

/// Compiler-checked domain enum for all 22 per-cell telemetry metrics, eliminating
/// raw magic indices (`0..22`) and wildcard catch-alls in SE / scoring code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MetricId {
    ExpMinusClb = 0,
    ClbMinusPol = 1,
    Kl = 2,
    QSpread = 3,
    Turns = 4,
    P95 = 5,
    Cv = 6,
    SdPlusDraw = 7,
    LateLc = 8,
    Close2nd = 9,
    MidLift = 10,
    RuMargin = 11,
    UnclampLoss = 12,
    ScoringRate = 13,
    SeatSkewExcess = 14,
    MinHp = 15,
    MaxFizzle = 16,
    BtSpread = 17,
    VoidLive = 18,
    Ded = 19,
    DeadEnds = 20,
    Voids = 21,
}

impl MetricId {
    pub const ALL: [Self; NUM_METRICS] = [
        Self::ExpMinusClb,
        Self::ClbMinusPol,
        Self::Kl,
        Self::QSpread,
        Self::Turns,
        Self::P95,
        Self::Cv,
        Self::SdPlusDraw,
        Self::LateLc,
        Self::Close2nd,
        Self::MidLift,
        Self::RuMargin,
        Self::UnclampLoss,
        Self::ScoringRate,
        Self::SeatSkewExcess,
        Self::MinHp,
        Self::MaxFizzle,
        Self::BtSpread,
        Self::VoidLive,
        Self::Ded,
        Self::DeadEnds,
        Self::Voids,
    ];

    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    #[must_use]
    pub const fn from_index(idx: usize) -> Option<Self> {
        if idx < NUM_METRICS {
            Some(Self::ALL[idx])
        } else {
            None
        }
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ExpMinusClb => "exp_minus_clb",
            Self::ClbMinusPol => "clb_minus_pol",
            Self::Kl => "kl",
            Self::QSpread => "q_spread",
            Self::Turns => "turns",
            Self::P95 => "p95",
            Self::Cv => "cv",
            Self::SdPlusDraw => "sd_plus_draw",
            Self::LateLc => "late_lc",
            Self::Close2nd => "close_2nd",
            Self::MidLift => "mid_lift",
            Self::RuMargin => "ru_margin",
            Self::UnclampLoss => "unclamp_loss",
            Self::ScoringRate => "scoring_rate",
            Self::SeatSkewExcess => "seat_skew_excess",
            Self::MinHp => "min_hp",
            Self::MaxFizzle => "max_fizzle",
            Self::BtSpread => "bt_spread",
            Self::VoidLive => "void_live",
            Self::Ded => "ded",
            Self::DeadEnds => "dead_ends",
            Self::Voids => "voids",
        }
    }

    #[inline]
    #[must_use]
    pub const fn bounds(self) -> (f64, f64) {
        METRIC_BOUNDS[self.index()]
    }

    #[inline]
    #[must_use]
    pub const fn prior_sd(self) -> f64 {
        METRIC_BASE_PRIOR_SD[self.index()]
    }

    #[inline]
    #[must_use]
    pub const fn default_val(self) -> f64 {
        METRIC_DEFAULTS[self.index()]
    }
}

/// Zero-cost typed fixed-length array indexed by [`MetricId`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricVec<T>(pub [T; NUM_METRICS]);

impl<T> std::ops::Index<MetricId> for MetricVec<T> {
    type Output = T;
    #[inline]
    fn index(&self, id: MetricId) -> &Self::Output {
        &self.0[id.index()]
    }
}

impl<T> std::ops::IndexMut<MetricId> for MetricVec<T> {
    #[inline]
    fn index_mut(&mut self, id: MetricId) -> &mut Self::Output {
        &mut self.0[id.index()]
    }
}

impl<T> From<[T; NUM_METRICS]> for MetricVec<T> {
    #[inline]
    fn from(arr: [T; NUM_METRICS]) -> Self {
        Self(arr)
    }
}

/// Compiler-checked player count (`2P..=6P`) eliminating dead `[0..=1]` slots in `[T; 7]` arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum PlayerCount {
    P2 = 2,
    P3 = 3,
    P4 = 4,
    P5 = 5,
    P6 = 6,
}

impl PlayerCount {
    pub const ALL: [Self; 5] = [Self::P2, Self::P3, Self::P4, Self::P5, Self::P6];

    #[inline]
    #[must_use]
    pub const fn from_usize(p: usize) -> Option<Self> {
        match p {
            2 => Some(Self::P2),
            3 => Some(Self::P3),
            4 => Some(Self::P4),
            5 => Some(Self::P5),
            6 => Some(Self::P6),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self as usize
    }

    #[inline]
    #[must_use]
    pub const fn idx(self) -> usize {
        (self as usize) - 2
    }

    #[inline]
    #[must_use]
    pub const fn canon_target(self) -> i16 {
        match self {
            Self::P2 => 24,
            Self::P3 => 20,
            Self::P4 => 18,
            Self::P5 => 16,
            Self::P6 => 15,
        }
    }

    /// Extreme-value SE multiplier for `max_seat_skew = max_{s=1..p} |w_s - 1/p|`.
    #[inline]
    #[must_use]
    pub const fn seat_ev_mult(self) -> f64 {
        match self {
            Self::P2 => 1.00,
            Self::P3 => 1.25,
            Self::P4 => 1.40,
            Self::P5 => 1.50,
            Self::P6 => 1.60,
        }
    }
}

/// Zero-cost 5-slot array indexed directly by [`PlayerCount`] (`2P..=6P`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerPlayer<T>(pub [T; 5]);

impl<T> std::ops::Index<PlayerCount> for PerPlayer<T> {
    type Output = T;
    #[inline]
    fn index(&self, p: PlayerCount) -> &Self::Output {
        &self.0[p.idx()]
    }
}

impl<T> std::ops::IndexMut<PlayerCount> for PerPlayer<T> {
    #[inline]
    fn index_mut(&mut self, p: PlayerCount) -> &mut Self::Output {
        &mut self.0[p.idx()]
    }
}

pub const METRIC_NAMES: [&str; NUM_METRICS] = [
    "exp_minus_clb",
    "clb_minus_pol",
    "kl",
    "q_spread",
    "turns",
    "p95",
    "cv",
    "sd_plus_draw",
    "late_lc",
    "close_2nd",
    "mid_lift",
    "ru_margin",
    "unclamp_loss",
    "scoring_rate",
    "seat_skew_excess",
    "min_hp",
    "max_fizzle",
    "bt_spread",
    "void_live",
    "ded",
    "dead_ends",
    "voids",
];

pub const METRIC_BOUNDS: [(f64, f64); NUM_METRICS] = [
    (-0.5, 1.0),
    (-0.5, 1.0),
    (0.0, 2.5),
    (0.0, 0.5),
    (12.0, 140.0),
    (18.0, 200.0),
    (0.05, 1.0),
    (0.0, 1.0),
    (0.0, 15.0),
    (0.0, 1.0),
    (0.5, 4.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 0.5),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.2, 6.0),
    (0.0, 15.0),
    (0.0, 15.0),
    (0.0, 20.0),
    (0.0, 20.0),
];

pub const METRIC_BASE_PRIOR_SD: [f64; NUM_METRICS] = [
    0.14, 0.14, 0.06, 0.025, 4.5, 9.0, 0.05, 0.04, 0.7, 0.08, 0.25, 0.05, 0.04, 0.06, 0.04, 0.08,
    0.025, 0.45, 0.35, 0.2, 0.7, 0.8,
];

pub const METRIC_DEFAULTS: [f64; NUM_METRICS] = [
    0.45, 0.55, 0.25, 0.08, 38.0, 62.0, 0.05, 0.05, 2.5, 0.5, 1.7, 0.05, 0.05, 0.48, 0.05, 0.35,
    0.05, 1.6, 0.05, 0.05, 0.05, 0.05,
];

/// Converts a measured cell row into the 22-metric surrogate vector, shrinking binomial
/// `max_seat_skew` using the exact `sym_games` denominator (critical under Phase 3 Neyman
/// tapering where `ec_games > sym_games`).
#[must_use]
pub fn cell_to_metrics(r: &LabRow, sym_games: usize) -> [f64; NUM_METRICS] {
    let fair = 1.0 / (r.players as f64);
    let sym_n = if sym_games > 0 {
        sym_games
    } else {
        r.games_per_match
    };
    let seat_ev_mult = PlayerCount::from_usize(r.players)
        .map_or(1.60, PlayerCount::seat_ev_mult);
    let null_seat_se = ((fair * (1.0 - fair)) / (sym_n.max(1) as f64)).sqrt() * seat_ev_mult;
    [
        f64::from(r.exp_minus_clb_rank),
        f64::from(r.clb_minus_pol_rank),
        f64::from(r.avg_kl_policy_prior),
        f64::from(r.avg_q_spread),
        f64::from(r.avg_turns),
        f64::from(r.p95_turns),
        f64::from(r.turns_cv),
        (f64::from(r.sd_rate) + f64::from(r.draw_rate)).min(1.0),
        f64::from(r.avg_late_lead_changes),
        f64::from(r.second_half_close_tension),
        f64::from(r.midpoint_leader_conversion_lift),
        f64::from(r.avg_runner_up_margin),
        f64::from(r.unclamped_punished_turn_rate),
        f64::from(r.scoring_turn_rate),
        (f64::from(r.max_seat_skew) - null_seat_se).max(0.0),
        f64::from(r.min_power_hand_play_ratio),
        f64::from(r.max_power_fizzle_rate),
        f64::from(r.power_bt_spread),
        f64::from(r.void_rate_when_goal_live),
        f64::from(r.dead_end_dodge_rate),
        f64::from(r.avg_dead_ends),
        f64::from(r.avg_voids),
    ]
}

#[must_use]
pub fn row_to_metrics(r: &LabRow) -> [f64; NUM_METRICS] {
    cell_to_metrics(r, r.games_per_match)
}

/// Smooth conjugate Empirical-Bayes block SE (`nu0 = 3.0`) eliminating the discontinuous
/// `block_count >= 3` cutoff that previously discarded empirical SE on 71.7% of 5P cells.
#[inline]
#[must_use]
pub fn empirical_bayes_block_se(
    emp_se: Option<f64>,
    block_count: usize,
    prior_block_sd: f64,
    floor: f64,
) -> f64 {
    const NU0: f64 = 3.0;
    let s0_sq = prior_block_sd * prior_block_sd;
    if block_count == 0 {
        return f64::INFINITY;
    }
    let b = block_count as f64;
    if let Some(se) = emp_se
        && block_count >= 2
        && se.is_finite()
    {
        // emp_se = sqrt(s_hat^2 / B) => s_hat^2 = emp_se^2 * B
        let s_hat_sq = se * se * b;
        let s_eb_sq = (NU0 * s0_sq + (b - 1.0) * s_hat_sq) / (NU0 + b - 1.0);
        (s_eb_sq / b).sqrt().max(floor)
    } else {
        (s0_sq / b).sqrt().max(floor)
    }
}

#[must_use]
pub fn sampling_se_for_metric_id(
    metric: MetricId,
    u: &CellUncertaintySummary,
    players: usize,
) -> f64 {
    let sym_n = if u.sym_games > 0 {
        u.sym_games
    } else {
        u.games_per_match
    };
    let ec_n = if u.ec_games > 0 {
        u.ec_games
    } else if u.sym_games == 0 {
        u.games_per_match
    } else {
        0
    };
    let cp_n = if u.cp_games > 0 {
        u.cp_games
    } else if u.sym_games == 0 {
        u.games_per_match
    } else {
        0
    };
    let n = (sym_n.max(1)) as f64;
    let sqrt_n = n.sqrt();
    let beta_se = |cnt: u64, den: u64| -> f64 {
        if den == 0 {
            return f64::INFINITY;
        }
        let clamped = cnt.min(den);
        let p_hat = ((clamped as f64) + 0.5) / ((den as f64) + 1.0);
        ((p_hat * (1.0 - p_hat)).max(0.0) / ((den as f64) + 2.0)).sqrt()
    };
    let sym_blocks = sym_n.max(1);
    match metric {
        MetricId::ExpMinusClb => {
            if ec_n == 0 {
                f64::INFINITY
            } else {
                let blocks = if u.ec_block_count > 0 {
                    u.ec_block_count
                } else {
                    (ec_n / dup_deal_len_for_players(players)).max(1)
                };
                empirical_bayes_block_se(u.ec_gap_se, blocks, 0.42, 0.015)
            }
        }
        MetricId::ClbMinusPol => {
            if cp_n == 0 {
                f64::INFINITY
            } else {
                let blocks = if u.cp_block_count > 0 {
                    u.cp_block_count
                } else {
                    (cp_n / dup_deal_len_for_players(players)).max(1)
                };
                empirical_bayes_block_se(u.cp_gap_se, blocks, 0.36, 0.015)
            }
        }
        // Conjugate Empirical-Bayes SE shrinkage (`nu0 = 3`) on all continuous `Sym` metrics so
        // `N = 3` (`df = 2`) micro-scouts never collapse to near-zero sample SE!
        MetricId::Kl => empirical_bayes_block_se(u.kl_se, sym_blocks, 0.08, 0.004),
        MetricId::QSpread => empirical_bayes_block_se(u.q_spread_se, sym_blocks, 0.035, 0.002),
        MetricId::Turns => empirical_bayes_block_se(u.turns_se, sym_blocks, 10.0, 0.25),
        MetricId::P95 => {
            // At `N < 10`, empirical `p95` is a small-sample order statistic (`max_3` at `N=3`), so
            // widen SE to prevent optimistic small-N p95 scouts from overpowering the surrogate.
            let base = empirical_bayes_block_se(u.turns_se, sym_blocks, 10.0, 0.25) * 2.1;
            if sym_n < 10 { base * 1.6 } else { base }
        }
        MetricId::Cv => 0.14 / sqrt_n,
        MetricId::SdPlusDraw => {
            let sd_or_draw = u
                .sd_or_draw_count
                .unwrap_or_else(|| u.sd_count.saturating_add(u.draw_count));
            beta_se(u64::from(sd_or_draw), sym_n.max(1) as u64)
        }
        MetricId::LateLc => empirical_bayes_block_se(u.late_lc_se, sym_blocks, 2.1, 0.05),
        MetricId::Close2nd => empirical_bayes_block_se(u.close_2nd_se, sym_blocks, 0.24, 0.01),
        MetricId::MidLift => 0.65 / sqrt_n,
        MetricId::RuMargin => empirical_bayes_block_se(u.ru_margin_se, sym_blocks, 0.14, 0.008),
        // Turn-level proportions have within-game correlation (~1.8x effective design effect).
        MetricId::UnclampLoss => beta_se(u.unclamp_tot, u.pturn_tot.max(1)) * 1.8,
        MetricId::ScoringRate => beta_se(u.scoring_turn_tot, u.pturn_tot.max(1)) * 1.8,
        MetricId::SeatSkewExcess => {
            let fair = 1.0 / (players as f64);
            ((fair * (1.0 - fair)) / n).sqrt() * 0.85
        }
        MetricId::MinHp => 0.18 / sqrt_n,
        MetricId::MaxFizzle => {
            if u.max_fizzle_den >= 10 {
                beta_se(u.max_fizzle_num, u.max_fizzle_den)
            } else {
                // `max_fizzle` is censored to 0.0 when no power reached 10 activations (e.g. N=3 scouts):
                // treat as unobserved (`INFINITY`) so synthetic zeroes never poison the fizzle surrogate!
                f64::INFINITY
            }
        }
        MetricId::BtSpread => 1.1 / sqrt_n,
        MetricId::VoidLive => beta_se(u.vvl_tot, u.mv_tot.max(1)) * 100.0 * 1.6,
        MetricId::Ded => beta_se(u.ded_tot, u.mv_tot.max(1)) * 100.0 * 1.6,
        MetricId::DeadEnds => empirical_bayes_block_se(u.dead_ends_se, sym_blocks, 1.5, 0.04),
        MetricId::Voids => empirical_bayes_block_se(u.voids_se, sym_blocks, 1.6, 0.04),
    }
}

#[must_use]
pub fn sampling_se_for_metric(
    idx: usize,
    u: &CellUncertaintySummary,
    players: usize,
) -> f64 {
    MetricId::from_index(idx).map_or(f64::INFINITY, |m| sampling_se_for_metric_id(m, u, players))
}
