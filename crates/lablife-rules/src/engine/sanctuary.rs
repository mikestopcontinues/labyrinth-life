use super::powers::finish_after_power;
use crate::types::{EngineError, GameAction, GameState, SanctuaryMode};

pub(super) fn push_sanctuary_actions(
    state: &GameState,
    has_explorer: bool,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    if actions.len() >= limit {
        return;
    }
    match state.ruleset.sanctuary_mode {
        SanctuaryMode::SelfOrPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: false,
            });
            if has_explorer && actions.len() < limit {
                actions.push(GameAction::PowerSanctuary {
                    protect_perimeter: true,
                });
            }
        }
        SanctuaryMode::SelfOnly => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: false,
            });
        }
        SanctuaryMode::PerimeterOnly | SanctuaryMode::PerimeterAndInhabitants => {
            if has_explorer {
                actions.push(GameAction::PowerSanctuary {
                    protect_perimeter: true,
                });
            }
        }
        SanctuaryMode::SelfAndPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_perimeter: has_explorer,
            });
        }
    }
}

pub(super) fn apply_sanctuary_action(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PowerSanctuary { protect_perimeter } = action else {
        return Err(EngineError::InvalidAction("expected PowerSanctuary"));
    };
    let n = state.players.len() as u32;
    let until = state.turn + n;
    match state.ruleset.sanctuary_mode {
        SanctuaryMode::SelfOrPerimeter => {
            if protect_perimeter {
                let Some(ex) = state.players[a_idx].explorer else {
                    return Err(EngineError::IllegalTarget(
                        "no explorer for perimeter sanctuary",
                    ));
                };
                state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
                state.players[a_idx].perimeter_shield_until_turn = until;
                state.players[a_idx].perimeter_protects_inhabitants = false;
                state.telemetry.sanctuary_perimeter_uses += 1;
            } else {
                state.players[a_idx].sabotage_immune_until_turn = until;
                state.telemetry.sanctuary_self_uses += 1;
            }
        }
        SanctuaryMode::SelfOnly => {
            if protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "SelfOnly sanctuary cannot protect perimeter",
                ));
            }
            state.players[a_idx].sabotage_immune_until_turn = until;
            state.telemetry.sanctuary_self_uses += 1;
        }
        SanctuaryMode::PerimeterOnly => {
            if !protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "PerimeterOnly sanctuary must protect perimeter",
                ));
            }
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget(
                    "no explorer for perimeter sanctuary",
                ));
            };
            state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
            state.players[a_idx].perimeter_shield_until_turn = until;
            state.players[a_idx].perimeter_protects_inhabitants = false;
            state.telemetry.sanctuary_perimeter_uses += 1;
        }
        SanctuaryMode::SelfAndPerimeter => {
            let has_explorer = state.players[a_idx].explorer.is_some();
            if protect_perimeter != has_explorer {
                return Err(EngineError::InvalidAction(
                    "SelfAndPerimeter protect_perimeter must match explorer presence",
                ));
            }
            state.players[a_idx].sabotage_immune_until_turn = until;
            state.telemetry.sanctuary_self_uses += 1;
            if let Some(ex) = state.players[a_idx].explorer {
                state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
                state.players[a_idx].perimeter_shield_until_turn = until;
                state.players[a_idx].perimeter_protects_inhabitants = false;
                state.telemetry.sanctuary_perimeter_uses += 1;
            }
        }
        SanctuaryMode::PerimeterAndInhabitants => {
            if !protect_perimeter {
                return Err(EngineError::InvalidAction(
                    "PerimeterAndInhabitants sanctuary must protect perimeter",
                ));
            }
            let Some(ex) = state.players[a_idx].explorer else {
                return Err(EngineError::IllegalTarget(
                    "no explorer for perimeter sanctuary",
                ));
            };
            state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
            state.players[a_idx].perimeter_shield_until_turn = until;
            state.players[a_idx].perimeter_protects_inhabitants = true;
            state.telemetry.sanctuary_perimeter_uses += 1;
        }
    }
    finish_after_power(state, is_greed_bonus);
    Ok(())
}
