//! Canonical observation standard-error estimators for 1P Solo multi-tier evaluations.

use super::multi_mode_bayes::EvalFidelity;

#[inline]
fn binomial_var(p: f64, n: u32) -> f64 {
    let pc = if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (pc * (1.0 - pc) + 0.01) / f64::from(n.max(1))
}

/// Computes canonical `(score_se, appeal_se)` from multi-tier binomial win-rate variance.
///
/// - [`EvalFidelity::High`] scales strictly as `1 / sqrt(N)` with no additive constant floor so
///   progressive doubling (`96 -> 192 -> 384 -> 768 -> 1536 -> 3072 -> 6144` games) continuously
///   sharpens surrogate weights and marginal SEs.
/// - [`EvalFidelity::Screen`] retains a modest fidelity-tier floor reflecting single-tier (`clb32`)
///   screening noise.
#[must_use]
pub fn estimate_solo_obs_se(
    fidelity: EvalFidelity,
    clb_win_rate: f64,
    clb_games: u32,
    primary_win_rate: f64,
    primary_games: u32,
    oracle: Option<(f64, u32)>,
) -> (f64, f64) {
    let clb_var = binomial_var(clb_win_rate, clb_games);
    match fidelity {
        EvalFidelity::High => {
            let pri_var = binomial_var(primary_win_rate, primary_games);
            let orc_var = oracle.map_or(pri_var, |(owr, og)| binomial_var(owr, og.max(1)));
            let comb_se = (0.35 * clb_var + 0.45 * pri_var + 0.20 * orc_var).sqrt();
            (
                (50.0 * comb_se).clamp(0.10, 12.0),
                (0.60 * comb_se).clamp(0.001, 0.30),
            )
        }
        EvalFidelity::Screen => {
            let clb_se = clb_var.sqrt();
            (
                (55.0 * clb_se + 0.3).clamp(0.50, 18.0),
                (0.75 * clb_se + 0.01).clamp(0.01, 0.45),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_fidelity_se_shrinks_monotonically_as_inv_sqrt_n() {
        let rungs = [96u32, 192, 384, 768, 1536, 3072, 6144];
        let mut prev: Option<(f64, f64)> = None;
        let mut by_n = Vec::with_capacity(rungs.len());
        for &n in &rungs {
            let pair = estimate_solo_obs_se(EvalFidelity::High, 0.45, n, 0.48, n, Some((0.50, n)));
            assert!(pair.0.is_finite() && pair.1.is_finite());
            if let Some(p) = prev {
                assert!(
                    pair.0 < p.0 && pair.1 < p.1,
                    "expected strict shrinkage at n={n}: prev={p:?}, cur={pair:?}"
                );
            }
            prev = Some(pair);
            by_n.push((n, pair));
        }
        // Quadrupling N must halve both score_se and appeal_se in the unclamped `1/sqrt(N)` regime.
        for (idx_small, idx_quad) in [(0, 2), (2, 4), (4, 6)] {
            let (ns, ss) = by_n[idx_small];
            let (nq, sq) = by_n[idx_quad];
            assert_eq!(nq, ns * 4);
            let r_score = sq.0 / ss.0;
            let r_appeal = sq.1 / ss.1;
            assert!(
                (r_score - 0.5).abs() < 1e-12,
                "expected 0.5 score ratio for {ns}->{nq}, got {r_score}"
            );
            assert!(
                (r_appeal - 0.5).abs() < 1e-12,
                "expected 0.5 appeal ratio for {ns}->{nq}, got {r_appeal}"
            );
        }
    }

    #[test]
    fn screen_fidelity_uses_single_tier_clb_and_honors_clamps() {
        let s1 = estimate_solo_obs_se(EvalFidelity::Screen, 0.50, 32, 0.10, 1, Some((0.90, 1)));
        let s2 = estimate_solo_obs_se(EvalFidelity::Screen, 0.50, 32, 0.90, 9999, None);
        assert_eq!(s1, s2);
        let expected_se = ((0.5 * 0.5 + 0.01) / 32.0_f64).sqrt();
        assert!((s1.0 - (55.0 * expected_se + 0.3).clamp(0.50, 18.0)).abs() < 1e-12);
        assert!((s1.1 - (0.75 * expected_se + 0.01).clamp(0.01, 0.45)).abs() < 1e-12);

        // Extreme high N hits lower clamp cleanly.
        let hi_tiny = estimate_solo_obs_se(
            EvalFidelity::High,
            0.0,
            10_000_000,
            0.0,
            10_000_000,
            Some((0.0, 10_000_000)),
        );
        assert_eq!(hi_tiny, (0.10, 0.001));
        // Extreme win rates (<17% or >83%) keep shrinking cleanly through 6,144g.
        let hi_3072 = estimate_solo_obs_se(
            EvalFidelity::High,
            0.05,
            3072,
            0.05,
            3072,
            Some((0.05, 3072)),
        );
        let hi_6144 = estimate_solo_obs_se(
            EvalFidelity::High,
            0.05,
            6144,
            0.05,
            6144,
            Some((0.05, 6144)),
        );
        assert!(hi_6144.0 < hi_3072.0 && hi_6144.1 < hi_3072.1);
        assert!(hi_6144.1 > 0.001);
        // Extreme N=1 hits upper clamp cleanly.
        let hi_huge = estimate_solo_obs_se(EvalFidelity::High, 0.5, 1, 0.5, 1, None);
        assert_eq!(hi_huge, (12.0, 0.30));
    }

    #[test]
    fn non_finite_win_rates_fall_back_to_conservative_half() {
        let base = estimate_solo_obs_se(EvalFidelity::High, 0.5, 96, 0.5, 96, Some((0.5, 96)));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let got = estimate_solo_obs_se(EvalFidelity::High, bad, 96, bad, 96, Some((bad, 96)));
            assert!(got.0.is_finite() && got.1.is_finite());
            assert_eq!(got, base);
            let sc = estimate_solo_obs_se(EvalFidelity::Screen, bad, 32, bad, 32, None);
            let sc_base = estimate_solo_obs_se(EvalFidelity::Screen, 0.5, 32, 0.5, 32, None);
            assert_eq!(sc, sc_base);
        }
    }
}
