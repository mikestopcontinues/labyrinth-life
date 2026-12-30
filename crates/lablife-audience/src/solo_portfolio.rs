//! Shared-box 2-mode solo portfolio evaluator over [`super::solo::SoloAudienceResult`].
//!
//! Compares shipping the best single solo mode against the best distinct-archetype 2-mode pair
//! using persona-level envelope uplift (`max` across the two modes for each of the 3 calibrated
//! solo buyer cohorts) minus an explicit configurable rulebook-complexity penalty
//! (`pair_rules_overhead_bgg`, default [`DEFAULT_PAIR_RULES_OVERHEAD_BGG`]).

use super::cqr::round4;
use super::error::{AudienceError, AudienceResult};
use super::solo::{SoloAudienceResult, require_finite, try_evaluate_shared_box_uplift};
use serde::{Deserialize, Serialize};

/// Default explicit BGG complexity penalty charged to a 2-mode shared-box solo ruleset
/// relative to a single killer mode (accounts for extra rulebook/teach/component burden).
pub const DEFAULT_PAIR_RULES_OVERHEAD_BGG: f64 = 0.06;

/// One evaluated solo mode candidate eligible for shared-box portfolio comparison.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloPortfolioEntry {
    pub config_id: String,
    pub archetype: String,
    pub audience: SoloAudienceResult,
}

/// Best distinct-archetype 2-mode shared-box portfolio pairing and incremental uplift over 1 mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBoxPairUplift {
    pub first_config_id: String,
    pub first_archetype: String,
    pub second_config_id: String,
    pub second_archetype: String,
    pub puzzle_tactician_bgg: f64,
    pub brisk_lunchbreak_bgg: f64,
    pub automa_skeptic_bgg: f64,
    pub envelope_solo_bgg: f64,
    pub pair_rules_overhead_bgg: f64,
    pub effective_pair_solo_bgg: f64,
    pub pair_incremental_uplift: f64,
    pub combined_box_bgg: f64,
    pub solo_uplift_delta: f64,
    pub recommended_two_modes: bool,
}

/// Portfolio comparison summary answering whether 2 distinct solo modes beat 1 killer mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedBoxPortfolioSummary {
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub pair_rules_overhead_bgg: f64,
    pub best_single: SoloPortfolioEntry,
    pub best_single_combined_box_bgg: f64,
    pub best_single_uplift_delta: f64,
    pub best_pair: Option<SharedBoxPairUplift>,
    pub candidates_evaluated: usize,
}

fn solo_not_rec_from_bgg(solo_bgg: f64) -> f64 {
    let approval = ((solo_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    ((1.0 - approval) * 90.0).clamp(2.0, 92.0)
}

fn validate_entry(entry: &SoloPortfolioEntry) -> AudienceResult<()> {
    let a = &entry.audience;
    for (name, val) in [
        ("entry.soloBgg", a.solo_bgg),
        ("entry.soloNotRecPct", a.solo_not_rec_pct),
        ("entry.puzzleTacticianBgg", a.puzzle_tactician_bgg),
        ("entry.briskLunchbreakBgg", a.brisk_lunchbreak_bgg),
        ("entry.automaSkepticBgg", a.automa_skeptic_bgg),
    ] {
        require_finite(name, val)?;
    }
    Ok(())
}

/// Evaluates best single solo mode vs. best distinct-archetype 2-mode pair using persona-level
/// envelope uplift minus `pair_rules_overhead_bgg` (use [`DEFAULT_PAIR_RULES_OVERHEAD_BGG`] for
/// the calibrated default of `0.06` BGG).
pub fn try_evaluate_shared_box_portfolio(
    entries: &[SoloPortfolioEntry],
    base_mp_bgg: f64,
    solo_voter_share: f64,
    pair_rules_overhead_bgg: f64,
) -> AudienceResult<SharedBoxPortfolioSummary> {
    if entries.is_empty() {
        return Err(AudienceError::InvalidInput(
            "shared-box portfolio requires at least 1 evaluated solo entry".to_owned(),
        ));
    }
    require_finite("baseMpBgg", base_mp_bgg)?;
    require_finite("soloVoterShare", solo_voter_share)?;
    require_finite("pairRulesOverheadBgg", pair_rules_overhead_bgg)?;
    if !(0.0..=1.0).contains(&solo_voter_share) {
        return Err(AudienceError::InvalidInput(format!(
            "soloVoterShare must be in [0, 1], got {solo_voter_share}"
        )));
    }
    if pair_rules_overhead_bgg < 0.0 {
        return Err(AudienceError::InvalidInput(format!(
            "pairRulesOverheadBgg must be non-negative, got {pair_rules_overhead_bgg}"
        )));
    }
    for e in entries {
        validate_entry(e)?;
    }

    let mut best_single = &entries[0];
    for e in entries.iter().skip(1) {
        let ord = e
            .audience
            .solo_bgg
            .total_cmp(&best_single.audience.solo_bgg);
        if ord.is_gt() || (ord.is_eq() && e.config_id < best_single.config_id) {
            best_single = e;
        }
    }
    let single_uplift =
        try_evaluate_shared_box_uplift(base_mp_bgg, &best_single.audience, solo_voter_share)?;

    let mut best_pair: Option<SharedBoxPairUplift> = None;
    for i in 0..entries.len() {
        for j in (i + 1)..entries.len() {
            let (a, b) = (&entries[i], &entries[j]);
            if a.archetype == b.archetype {
                continue;
            }
            let (first, second) = if a.config_id <= b.config_id {
                (a, b)
            } else {
                (b, a)
            };
            let pt = first
                .audience
                .puzzle_tactician_bgg
                .max(second.audience.puzzle_tactician_bgg);
            let bl = first
                .audience
                .brisk_lunchbreak_bgg
                .max(second.audience.brisk_lunchbreak_bgg);
            let au = first
                .audience
                .automa_skeptic_bgg
                .max(second.audience.automa_skeptic_bgg);
            let envelope_raw = (0.45 * pt + 0.35 * bl + 0.20 * au).clamp(3.0, 9.2);
            let effective_raw = (envelope_raw - pair_rules_overhead_bgg).clamp(3.0, 9.2);
            let effective_pair = round4(effective_raw);
            let proxy_res = SoloAudienceResult {
                mode_id: format!("{}+{}", first.config_id, second.config_id),
                solo_bgg: effective_pair,
                solo_best_pct: 0.0,
                solo_rec_pct: 0.0,
                solo_not_rec_pct: round4(solo_not_rec_from_bgg(effective_raw)),
                puzzle_tactician_bgg: round4(pt),
                brisk_lunchbreak_bgg: round4(bl),
                automa_skeptic_bgg: round4(au),
                bounce_flags: Vec::new(),
            };
            let pair_uplift =
                try_evaluate_shared_box_uplift(base_mp_bgg, &proxy_res, solo_voter_share)?;
            let incremental = round4(effective_raw - best_single.audience.solo_bgg);
            let cand = SharedBoxPairUplift {
                first_config_id: first.config_id.clone(),
                first_archetype: first.archetype.clone(),
                second_config_id: second.config_id.clone(),
                second_archetype: second.archetype.clone(),
                puzzle_tactician_bgg: round4(pt),
                brisk_lunchbreak_bgg: round4(bl),
                automa_skeptic_bgg: round4(au),
                envelope_solo_bgg: round4(envelope_raw),
                pair_rules_overhead_bgg: round4(pair_rules_overhead_bgg),
                effective_pair_solo_bgg: effective_pair,
                pair_incremental_uplift: incremental,
                combined_box_bgg: pair_uplift.combined_box_bgg,
                solo_uplift_delta: pair_uplift.solo_uplift_delta,
                recommended_two_modes: incremental > 0.0 && pair_uplift.recommended_1p_on_box,
            };
            let replace = match &best_pair {
                None => true,
                Some(prev) => {
                    let ord = cand
                        .effective_pair_solo_bgg
                        .total_cmp(&prev.effective_pair_solo_bgg);
                    ord.is_gt()
                        || (ord.is_eq()
                            && (&cand.first_config_id, &cand.second_config_id)
                                < (&prev.first_config_id, &prev.second_config_id))
                }
            };
            if replace {
                best_pair = Some(cand);
            }
        }
    }

    Ok(SharedBoxPortfolioSummary {
        base_mp_bgg: single_uplift.base_mp_bgg,
        solo_voter_share: round4(solo_voter_share),
        pair_rules_overhead_bgg: round4(pair_rules_overhead_bgg),
        best_single: best_single.clone(),
        best_single_combined_box_bgg: single_uplift.combined_box_bgg,
        best_single_uplift_delta: single_uplift.solo_uplift_delta,
        best_pair,
        candidates_evaluated: entries.len(),
    })
}
