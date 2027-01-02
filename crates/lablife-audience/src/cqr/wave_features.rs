use crate::axes::{RulesetAxes, validate_coupled_axis_invariants};
use crate::error::{AudienceError, AudienceResult};

fn invalid_axis(axis: &'static str, value: &str) -> AudienceError {
    AudienceError::InvalidAxisValue {
        axis,
        value: value.to_owned(),
    }
}

/// Calibrated CQR v3 Wave adjustments under the 14-axis `v13` ruleset (`proj-v8-rules-v13`).
/// New `v13` option axes (`stealth_mode`, `charm_mode`, `philosophy_mode`, `sanctuary_mode`
/// scopes, `goal_swap=draw1-pick-hand|keep-goal-hand`, `sanctuary_slot=philosophy`) stay strictly neutral on
/// fixed telemetry so empirical AI play drives separation.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct WaveCqrDeltas {
    pub sec_4p: f64,
    pub teach_min: f64,
    pub agency: f64,
    pub chaos: f64,
    pub legib_tax: f64,
    pub crisp: f64,
}

fn compute_wave_cqr_deltas(axes: &RulesetAxes) -> AudienceResult<WaveCqrDeltas> {
    let mut d = WaveCqrDeltas::default();

    validate_coupled_axis_invariants(axes, true)?;

    // Validate new v13 option axes strictly while leaving fixed-telemetry deltas neutral.
    match axes.stealth_mode.as_str() {
        "" | "white-only" | "white-or-same-card" | "same-card-only" | "local-teleport" => {}
        other => return Err(invalid_axis("stealth_mode", other)),
    }
    match axes.charm_mode.as_str() {
        "" | "flip-only" | "peek-and-swap" | "flip-and-peek" => {}
        other => return Err(invalid_axis("charm_mode", other)),
    }

    // Luck=Sanctuary removes TrimHand clicks (-1.2s/turn at 4P).
    if axes.sanctuary_slot == "luck" {
        d.sec_4p -= 1.2;
    }

    // Proportional Chapters (zero new tags).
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

    // Single-Power Side Hustle (zero new tags).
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

    // Greed Reinvention.
    match axes.greed_reinvention.as_str() {
        "" | "off" | "false" => {}
        "on" | "true" => {
            d.teach_min += 0.10;
            d.agency += 0.010;
            d.crisp += 0.010;
        }
        other => return Err(invalid_axis("greed_reinvention", other)),
    }

    Ok(d)
}

/// Validated per-axis CQR v3 projections under baked `v13` constants:
/// `turn_order=choice`, `hazards=physical-only`, `void_rule=optional-swap`,
/// `know_how_override=remove-only`, `deck_exhaustion=reshuffle`, `power_use=optional`,
/// `market_mode=blind-deck`, `last_lap_finale=off`, `mid_stride_play=off`,
/// `creativity_mode=board-only`, `faith_mode=own-goal-only`, `two_player_mode=standard`.
pub(super) struct AxisProjections {
    pub base_sec_4p: f64,
    pub turn_agency: f64,
    pub turn_teach: f64,
    pub turn_crisp: f64,
    pub power_agency: f64,
    pub power_teach: f64,
    pub power_fizzle_relief: f64,
    pub fresh_spatial: f64,
    pub fresh_agency: f64,
    pub fresh_teach: f64,
    pub swap_agency: f64,
    pub swap_chaos: f64,
    pub swap_teach: f64,
    pub cmd_sharpness: f64,
    pub cmd_active_chaos: f64,
    pub cmd_crowd_factor: f64,
    pub cmd_teach: f64,
    pub board_spatial: f64,
    pub board_teach: f64,
    pub wave: WaveCqrDeltas,
    pub has_sanctuary: bool,
    pub know_how_is_active: bool,
    pub hm_legib_tax: f64,
    pub hm_teach: f64,
}

impl AxisProjections {
    pub(super) fn parse(axes: &RulesetAxes) -> AudienceResult<Self> {
        let wave = compute_wave_cqr_deltas(axes)?;

        let (fresh_spatial, fresh_agency, fresh_teach) = match axes.fresh_hex.as_str() {
            "" | "off" => (0.0, 0.0, 0.0),
            "once-per-turn" => (0.018, 0.022, 0.1),
            other => return Err(invalid_axis("fresh_hex", other)),
        };
        // void_rule=optional-swap is baked in; draw1-pick-hand and keep-goal-hand stay neutral vs blind-top.
        let (swap_agency, swap_chaos, swap_teach) = match axes.goal_swap.as_str() {
            "" | "blind-top" | "draw1-pick-hand" | "keep-goal-hand" => (0.0, 0.0, 0.12),
            "draw2-pick1" => (0.032, -0.022, 0.22),
            other => return Err(invalid_axis("goal_swap", other)),
        };
        let (cmd_sharpness, cmd_active_chaos, cmd_crowd_factor, cmd_teach) =
            match axes.command.as_str() {
                "canon5" => (0.28, 0.07, 1.28, 0.0),
                "canon3" => (0.25, 0.025, 1.12, 0.0),
                "hijack3" => (0.21, 0.012, 1.06, 0.18),
                other => return Err(invalid_axis("command", other)),
            };
        let (board_spatial, board_teach) = match axes.board.as_str() {
            "open" => (0.94, 0.0),
            "pm18" => (0.91, 0.1),
            other => return Err(invalid_axis("board", other)),
        };
        let (hm_legib_tax, hm_teach) = match axes.hazard_move.as_str() {
            "stop" => (0.0, 0.0),
            "ricochet" => (0.008, 0.14),
            other => return Err(invalid_axis("hazard_move", other)),
        };

        let has_sanctuary = axes.sanctuary_slot != "none";
        let know_how_is_active = axes.sanctuary_slot != "know-how";

        Ok(Self {
            // Baked v13 constants: turn_order=choice, power_use=optional.
            base_sec_4p: 43.0,
            turn_agency: 0.02,
            turn_teach: 0.45,
            turn_crisp: 0.06,
            power_agency: 0.02,
            power_teach: -0.15,
            power_fizzle_relief: 0.015,
            fresh_spatial,
            fresh_agency,
            fresh_teach,
            swap_agency,
            swap_chaos,
            swap_teach,
            cmd_sharpness,
            cmd_active_chaos,
            cmd_crowd_factor,
            cmd_teach,
            board_spatial,
            board_teach,
            wave,
            has_sanctuary,
            know_how_is_active,
            hm_legib_tax,
            hm_teach,
        })
    }
}
