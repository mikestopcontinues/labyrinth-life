use crate::axes::RulesetAxes;
use crate::error::{AudienceError, AudienceResult};

/// Calibrated CQR v3 Wave-A & Wave-B mechanics adjustments (verified with LL Rules Sims).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct WaveCqrDeltas {
    pub sec_4p: f64,
    pub teach_min: f64,
    pub agency: f64,
    pub chaos: f64,
    pub ap_tax: f64,
    pub legib_tax: f64,
    pub crisp: f64,
    pub has_open_drafting: bool,
    pub is_twin_2p: bool,
}

pub(super) fn compute_wave_cqr_deltas(axes: &RulesetAxes) -> AudienceResult<WaveCqrDeltas> {
    let mut d = WaveCqrDeltas::default();

    // Validate sanctuary_mode & coupled coherence invariants so direct CQR calls fail loud.
    let valid_sm = matches!(
        axes.sanctuary_mode.as_str(),
        "" | "none" | "perim-only" | "perim-inhab" | "self-and-perim" | "self-only" | "self-or-perim"
    );
    if !valid_sm {
        return Err(AudienceError::InvalidAxisValue {
            axis: "sanctuary_mode",
            value: axes.sanctuary_mode.clone(),
        });
    }
    if (axes.sanctuary_slot == "luck") != (axes.luck == "sanctuary") {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "luck={} requires matching sanctuary_slot=luck (got {})",
            axes.luck, axes.sanctuary_slot
        )));
    }
    if axes.sanctuary_slot == "know-how" && !axes.know_how_override.is_empty() {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "sanctuary_slot=know-how cannot set know_how_override={}",
            axes.know_how_override
        )));
    }
    if axes.sanctuary_slot == "none"
        && !axes.sanctuary_mode.is_empty()
        && axes.sanctuary_mode != "none"
    {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "sanctuary_slot=none requires sanctuary_mode=none, got {}",
            axes.sanctuary_mode
        )));
    }
    if matches!(axes.sanctuary_slot.as_str(), "know-how" | "deviance" | "luck")
        && (axes.sanctuary_mode.is_empty() || axes.sanctuary_mode == "none")
    {
        return Err(AudienceError::InvalidAxisCombination(format!(
            "sanctuary_slot={} requires a non-none sanctuary_mode",
            axes.sanctuary_slot
        )));
    }

    // 1. Wave-B OpenMarket (`m:Open Drafting`, +0.0426 BGG)
    match axes.market_mode.as_str() {
        "" | "blind-deck" => {}
        "open2" | "open-2" => {
            d.has_open_drafting = true;
            d.teach_min += 0.16;
            d.sec_4p += 1.5;
            d.agency += 0.022;
            d.chaos -= 0.018;
            d.ap_tax += 0.008;
            d.legib_tax += 0.006;
        }
        "open3" | "open-3" => {
            d.has_open_drafting = true;
            d.teach_min += 0.18;
            d.sec_4p += 2.6;
            d.agency += 0.028;
            d.chaos -= 0.024;
            d.ap_tax += 0.016;
            d.legib_tax += 0.010;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "market_mode",
                value: other.to_owned(),
            });
        }
    }
    if d.has_open_drafting && axes.goal_swap == "crossroads3" {
        return Err(AudienceError::InvalidAxisCombination(
            "OpenMarket (open2/open3) cannot be combined with goal_swap=crossroads3".to_owned(),
        ));
    }
    if !d.has_open_drafting && axes.creativity_mode == "board-or-market" {
        return Err(AudienceError::InvalidAxisCombination(
            "creativity_mode=board-or-market requires an active OpenMarket".to_owned(),
        ));
    }

    // 2. Luck=Sanctuary removes TrimHand clicks (-1.2s/turn at 4P)
    if axes.sanctuary_slot == "luck" {
        d.sec_4p -= 1.2;
    }

    // 3. Proportional Chapters (zero new tags)
    let is_draw2_goal = axes.goal_swap == "draw2-pick1";
    match axes.chapters_mode.as_str() {
        "" | "off" => {}
        "midlife-50" | "late-twist-66" => {
            d.teach_min += 0.20;
            d.agency += 0.016;
            d.chaos += if is_draw2_goal { -0.010 } else { 0.008 };
            d.legib_tax += 0.006;
        }
        "three-act-33-66" => {
            d.teach_min += 0.28;
            d.sec_4p += 0.8;
            d.agency += 0.020;
            d.chaos += if is_draw2_goal { -0.012 } else { 0.010 };
            d.legib_tax += 0.014;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "chapters_mode",
                value: other.to_owned(),
            });
        }
    }

    // 4. Single-Power Side Hustle (zero new tags)
    match axes.side_hustle_mode.as_str() {
        "" | "off" => {}
        "luck-only" | "know-how-only" => {
            d.teach_min += 0.16;
            d.sec_4p += 0.8;
            d.agency += 0.012;
            d.crisp += 0.025;
            d.legib_tax += 0.010;
        }
        "greed-only" => {
            d.teach_min += 0.16;
            d.sec_4p += 0.8;
            d.agency += 0.012;
            d.crisp += 0.025;
            d.legib_tax += 0.010;
            d.chaos += 0.008;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "side_hustle_mode",
                value: other.to_owned(),
            });
        }
    }

    // 5. Greed Reinvention, Last Lap Finale, Mid-Stride Play
    match axes.greed_reinvention.as_str() {
        "" | "off" => {}
        "on" => {
            d.teach_min += 0.10;
            d.agency += 0.010;
            d.crisp += 0.010;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "greed_reinvention",
                value: other.to_owned(),
            });
        }
    }

    match axes.last_lap_finale.as_str() {
        "" | "off" => {}
        "on" | "earliest-tie" => {
            d.teach_min += 0.12;
            d.agency += 0.008;
            d.chaos -= 0.012;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "last_lap_finale",
                value: other.to_owned(),
            });
        }
    }

    match axes.mid_stride_play.as_str() {
        "" | "off" => {}
        "on" => {
            d.teach_min += 0.22;
            d.sec_4p += 2.2;
            d.agency += 0.024;
            d.ap_tax += 0.018;
            d.crisp += 0.022;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "mid_stride_play",
                value: other.to_owned(),
            });
        }
    }

    // 6. Creativity BoardOrMarket & Faith TableGoalFallback
    match axes.creativity_mode.as_str() {
        "" | "board-only" => {}
        "board-or-market" => {
            d.teach_min += 0.06;
            d.agency += 0.006;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "creativity_mode",
                value: other.to_owned(),
            });
        }
    }

    match axes.faith_mode.as_str() {
        "" | "own-goal-only" => {}
        "table-goal-fallback" => {
            d.teach_min += 0.08;
            d.agency += 0.005;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "faith_mode",
                value: other.to_owned(),
            });
        }
    }

    // 7. 2P Twin Explorers (`in_box_best_2p` lift)
    match axes.two_player_mode.as_str() {
        "" | "standard" => {}
        "twin-explorers-min" | "twin-explorers-sum" => {
            d.is_twin_2p = true;
            d.teach_min += 0.18;
            d.agency += 0.010;
        }
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "two_player_mode",
                value: other.to_owned(),
            });
        }
    }

    Ok(d)
}
