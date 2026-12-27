use crate::axes::{
    RulesetAxes, resolve_effective_know_how, resolve_hazard_channels,
    validate_coupled_axis_invariants,
};
use crate::error::{AudienceError, AudienceResult};

fn invalid_axis(axis: &'static str, value: &str) -> AudienceError {
    AudienceError::InvalidAxisValue {
        axis,
        value: value.to_owned(),
    }
}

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

fn compute_wave_cqr_deltas(axes: &RulesetAxes) -> AudienceResult<WaveCqrDeltas> {
    let mut d = WaveCqrDeltas::default();

    validate_coupled_axis_invariants(axes, true)?;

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
        other => return Err(invalid_axis("market_mode", other)),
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
        other => return Err(invalid_axis("chapters_mode", other)),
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
        other => return Err(invalid_axis("side_hustle_mode", other)),
    }

    // 5. Greed Reinvention, Last Lap Finale, Mid-Stride Play
    match axes.greed_reinvention.as_str() {
        "" | "off" => {}
        "on" => {
            d.teach_min += 0.10;
            d.agency += 0.010;
            d.crisp += 0.010;
        }
        other => return Err(invalid_axis("greed_reinvention", other)),
    }

    match axes.last_lap_finale.as_str() {
        "" | "off" => {}
        "on" | "earliest-tie" => {
            d.teach_min += 0.12;
            d.agency += 0.008;
            d.chaos -= 0.012;
        }
        other => return Err(invalid_axis("last_lap_finale", other)),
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
        other => return Err(invalid_axis("mid_stride_play", other)),
    }

    // 6. Creativity BoardOrMarket & Faith TableGoalFallback
    match axes.creativity_mode.as_str() {
        "" | "board-only" => {}
        "board-or-market" => {
            d.teach_min += 0.06;
            d.agency += 0.006;
        }
        other => return Err(invalid_axis("creativity_mode", other)),
    }

    match axes.faith_mode.as_str() {
        "" | "own-goal-only" => {}
        "table-goal-fallback" => {
            d.teach_min += 0.08;
            d.agency += 0.005;
        }
        other => return Err(invalid_axis("faith_mode", other)),
    }

    // 7. 2P Twin Explorers (`in_box_best_2p` lift)
    match axes.two_player_mode.as_str() {
        "" | "standard" => {}
        "twin-explorers-min" | "twin-explorers-sum" => {
            d.is_twin_2p = true;
            d.teach_min += 0.18;
            d.agency += 0.010;
        }
        other => return Err(invalid_axis("two_player_mode", other)),
    }

    Ok(d)
}

/// Validated per-axis CQR v3 projections shared across seat-curve and latent-dimension phases.
pub(super) struct AxisProjections<'a> {
    pub is_choice: bool,
    pub base_sec_4p: f64,
    pub turn_agency: f64,
    pub turn_teach: f64,
    pub turn_crisp: f64,
    pub steps_sec: f64,
    pub steps_spatial: f64,
    pub steps_chaos: f64,
    pub power_agency: f64,
    pub power_teach: f64,
    pub power_fizzle_relief: f64,
    pub fresh_spatial: f64,
    pub fresh_agency: f64,
    pub fresh_teach: f64,
    pub fresh_clutter: f64,
    pub swap_agency: f64,
    pub swap_chaos: f64,
    pub swap_ap_tax: f64,
    pub swap_legib_tax: f64,
    pub swap_teach: f64,
    pub cmd_sharpness: f64,
    pub cmd_active_chaos: f64,
    pub cmd_crowd_factor: f64,
    pub cmd_teach: f64,
    pub luck_filter: f64,
    pub luck_chaos: f64,
    pub luck_teach: f64,
    pub deck_chaos: f64,
    pub deck_teach: f64,
    pub infinite_playmat: bool,
    pub board_spatial: f64,
    pub board_table_bonus: f64,
    pub board_teach: f64,
    pub neg_mismatch: u8,
    pub neg_dead_end: u8,
    pub neg_void: u8,
    pub wave: WaveCqrDeltas,
    pub has_sanctuary: bool,
    pub know_how_mode: &'a str,
    pub hm_blind_void: f64,
    pub hm_soft_wall: f64,
    pub hm_legib_tax: f64,
    pub hm_teach: f64,
}

impl<'a> AxisProjections<'a> {
    pub(super) fn parse(axes: &'a RulesetAxes) -> AudienceResult<Self> {
        let (is_choice, base_sec_4p, turn_agency, turn_teach, turn_crisp) =
            match axes.turn_order.as_str() {
                "choice" => (true, 43.0, 0.02, 0.45, 0.06),
                "play-then-move" => (false, 36.0, 0.005, 0.05, 0.0),
                "move-first" => (false, 35.0, 0.0, 0.0, -0.05),
                other => return Err(invalid_axis("turn_order", other)),
            };
        let (steps_sec, steps_spatial, steps_chaos) = match axes.move_steps.as_str() {
            "" | "5" => (0.0, 0.0, 0.0),
            other => return Err(invalid_axis("move_steps", other)),
        };
        let (power_agency, power_teach, power_fizzle_relief) = match axes.power_use.as_str() {
            "" | "mandatory" => (0.0, 0.0, 0.0),
            "optional" => (0.02, -0.15, 0.015),
            other => return Err(invalid_axis("power_use", other)),
        };
        let (fresh_spatial, fresh_agency, fresh_teach, fresh_clutter) =
            match axes.fresh_hex.as_str() {
                "" | "off" => (0.0, 0.0, 0.0, 0.0),
                "once-per-turn" => (0.018, 0.022, 0.1, 0.0),
                "exclude-turn-start" => (0.008, 0.006, 0.24, 0.028),
                other => return Err(invalid_axis("fresh_hex", other)),
            };
        let (swap_agency, swap_chaos, swap_ap_tax, swap_legib_tax, swap_teach) =
            match axes.void_rule.as_str() {
                "auto-replace" => (0.0, 0.0, 0.0, 0.0, 0.0),
                "optional-swap" => match axes.goal_swap.as_str() {
                    "" | "blind-top" => (0.0, 0.0, 0.0, 0.0, 0.12),
                    "draw2-pick1" => (0.032, -0.022, 0.0, 0.0, 0.22),
                    "crossroads3" => (0.024, -0.016, 0.045, 0.042, 0.38),
                    other => return Err(invalid_axis("goal_swap", other)),
                },
                other => return Err(invalid_axis("void_rule", other)),
            };
        let (cmd_sharpness, cmd_active_chaos, cmd_crowd_factor, cmd_teach) =
            match axes.command.as_str() {
                "canon5" => (0.28, 0.07, 1.28, 0.0),
                "canon3" => (0.25, 0.025, 1.12, 0.0),
                "pos5" => (0.15, 0.02, 1.05, 0.08),
                "pos3" => (0.13, 0.0, 0.96, 0.08),
                "hijack3" => (0.21, 0.012, 1.06, 0.18),
                other => return Err(invalid_axis("command", other)),
            };
        let (luck_filter, luck_chaos, luck_teach) = match axes.luck.as_str() {
            "replace-hand" | "sanctuary" => (0.0, 0.0, 0.0),
            "draw2-keep3" => (0.05, 0.0, 0.0),
            "draw3-keep3" => (0.052, 0.0, 0.0),
            "top-deck-power" => (0.02, 0.025, 0.1),
            other => return Err(invalid_axis("luck", other)),
        };
        let (deck_chaos, deck_teach) = match axes.deck_exhaustion.as_str() {
            "" | "reshuffle" | "reshuffle-sd" => (0.0, 0.0),
            "no-reshuffle-sd" | "sudden-death-only" => (0.025, 0.14),
            "no-reshuffle-draw" => (0.018, 0.12),
            other => return Err(invalid_axis("deck_exhaustion", other)),
        };
        let (infinite_playmat, board_spatial, board_table_bonus, board_teach) =
            match axes.board.as_str() {
                "open" => (false, 0.94, 0.0, 0.0),
                "pm18" => (true, 0.91, 0.03, 0.1),
                "pm9" => (true, 0.93, 0.03, 0.12),
                other => return Err(invalid_axis("board", other)),
            };

        let (neg_mismatch, neg_dead_end, neg_void) = resolve_hazard_channels(&axes.hazards)?;
        let wave = compute_wave_cqr_deltas(axes)?;
        let has_sanctuary = axes.sanctuary_slot != "none";
        let know_how_mode =
            resolve_effective_know_how(&axes.sanctuary_slot, &axes.know_how_override)?;
        let (hm_blind_void, hm_soft_wall, hm_legib_tax, hm_teach) =
            match axes.hazard_move.as_str() {
                "stop" => (0.0, 0.0, 0.0, 0.0),
                "ricochet" => (
                    if neg_void > 0 || axes.void_rule != "auto-replace" {
                        -0.018
                    } else {
                        -0.01
                    },
                    if neg_dead_end == 0 { -0.025 } else { 0.0 },
                    0.008,
                    0.14,
                ),
                "ricochet-walls-stop-void" => (
                    0.0,
                    if neg_dead_end == 0 { -0.025 } else { 0.0 },
                    0.014,
                    0.22,
                ),
                other => return Err(invalid_axis("hazard_move", other)),
            };

        Ok(Self {
            is_choice,
            base_sec_4p,
            turn_agency,
            turn_teach,
            turn_crisp,
            steps_sec,
            steps_spatial,
            steps_chaos,
            power_agency,
            power_teach,
            power_fizzle_relief,
            fresh_spatial,
            fresh_agency,
            fresh_teach,
            fresh_clutter,
            swap_agency,
            swap_chaos,
            swap_ap_tax,
            swap_legib_tax,
            swap_teach,
            cmd_sharpness,
            cmd_active_chaos,
            cmd_crowd_factor,
            cmd_teach,
            luck_filter,
            luck_chaos,
            luck_teach,
            deck_chaos,
            deck_teach,
            infinite_playmat,
            board_spatial,
            board_table_bonus,
            board_teach,
            neg_mismatch,
            neg_dead_end,
            neg_void,
            wave,
            has_sanctuary,
            know_how_mode,
            hm_blind_void,
            hm_soft_wall,
            hm_legib_tax,
            hm_teach,
        })
    }
}
