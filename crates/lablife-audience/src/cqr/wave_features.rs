use crate::axes::RulesetAxes;
use crate::error::{AudienceError, AudienceResult};
use crate::overhead::CognitiveOverhead;
use crate::overhead_labyrinth::labyrinth_cognitive_overhead_from_axes;

fn invalid_axis(axis: &'static str, value: &str) -> AudienceError {
    AudienceError::InvalidAxisValue {
        axis,
        value: value.to_owned(),
    }
}

/// Validated per-axis CQR v3 projections under baked `v13` constants (`proj-v9-rules-v13`):
/// `turn_order=choice`, `hazards=physical-only`, `void_rule=optional-swap`,
/// `know_how_override=remove-only`, `deck_exhaustion=reshuffle`, `power_use=optional`,
/// `market_mode=blind-deck`, `last_lap_finale=off`, `mid_stride_play=off`,
/// `creativity_mode=board-only`, `faith_mode=own-goal-only`, `two_player_mode=standard`.
///
/// All teachability, upkeep, working-memory, clause-overlap, component-burden, and per-turn
/// timing adjustments live exclusively in `overhead` (shared identically with Coalition).
/// Synthetic double-counted `agency`/`crisp`/`spatial` bonuses for `chapters`, `side_hustle`,
/// `greed_reinvention`, `goal_swap=draw2-pick1`, and `fresh_hex=once-per-turn` are removed so
/// empirical AI telemetry drives separation honestly without double-counting.
pub(super) struct AxisProjections {
    pub base_sec_4p: f64,
    pub turn_agency: f64,
    pub turn_crisp: f64,
    pub power_agency: f64,
    pub power_fizzle_relief: f64,
    pub cmd_sharpness: f64,
    pub cmd_active_chaos: f64,
    pub cmd_crowd_factor: f64,
    pub board_spatial: f64,
    pub has_sanctuary: bool,
    pub know_how_is_active: bool,
    pub overhead: CognitiveOverhead,
}

impl AxisProjections {
    pub(super) fn parse(axes: &RulesetAxes) -> AudienceResult<Self> {
        let overhead = labyrinth_cognitive_overhead_from_axes(axes)?;

        let (cmd_sharpness, cmd_active_chaos, cmd_crowd_factor) = match axes.command.as_str() {
            "canon5" => (0.28, 0.07, 1.28),
            "canon3" => (0.25, 0.025, 1.12),
            "hijack3" => (0.21, 0.012, 1.06),
            other => return Err(invalid_axis("command", other)),
        };

        let has_sanctuary = axes.sanctuary_slot != "none";
        let know_how_is_active = axes.sanctuary_slot != "know-how";

        Ok(Self {
            // Baked v13 constants: turn_order=choice, power_use=optional.
            base_sec_4p: 43.0,
            turn_agency: 0.02,
            turn_crisp: 0.06,
            power_agency: 0.02,
            power_fizzle_relief: 0.015,
            cmd_sharpness,
            cmd_active_chaos,
            cmd_crowd_factor,
            // Neutral 0.94 across open & pm18; pm18 mat footprint lives solely in `overhead`.
            board_spatial: 0.94,
            has_sanctuary,
            know_how_is_active,
            overhead,
        })
    }
}
