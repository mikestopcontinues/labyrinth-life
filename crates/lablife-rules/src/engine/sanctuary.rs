use super::powers::finish_after_power;
use crate::types::{EngineError, GameAction, GameState, SanctuaryScope, SanctuaryTarget};

pub(super) fn push_sanctuary_actions(
    state: &GameState,
    has_explorer: bool,
    actions: &mut Vec<GameAction>,
    limit: usize,
) {
    let Some(scope) = state.ruleset.sanctuary_scope() else {
        return;
    };
    if actions.len() >= limit {
        return;
    }
    match scope {
        SanctuaryScope::SelfOrPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_self: true,
                target: SanctuaryTarget::None,
            });
            if has_explorer && actions.len() < limit {
                actions.push(GameAction::PowerSanctuary {
                    protect_self: false,
                    target: SanctuaryTarget::Perimeter,
                });
            }
        }
        SanctuaryScope::SelfAndPerimeter => {
            actions.push(GameAction::PowerSanctuary {
                protect_self: true,
                target: if has_explorer {
                    SanctuaryTarget::Perimeter
                } else {
                    SanctuaryTarget::None
                },
            });
        }
        SanctuaryScope::CardOnly => {
            for placed in state.board.values() {
                if !super::is_card_id_shielded(state, placed.card_id) {
                    actions.push(GameAction::PowerSanctuary {
                        protect_self: false,
                        target: SanctuaryTarget::Card(placed.card_id),
                    });
                    if actions.len() >= limit {
                        return;
                    }
                }
            }
        }
        SanctuaryScope::SelfOrCard => {
            actions.push(GameAction::PowerSanctuary {
                protect_self: true,
                target: SanctuaryTarget::None,
            });
            if actions.len() >= limit {
                return;
            }
            for placed in state.board.values() {
                if !super::is_card_id_shielded(state, placed.card_id) {
                    actions.push(GameAction::PowerSanctuary {
                        protect_self: false,
                        target: SanctuaryTarget::Card(placed.card_id),
                    });
                    if actions.len() >= limit {
                        return;
                    }
                }
            }
        }
        SanctuaryScope::SelfAndCard => {
            let mut pushed_any = false;
            for placed in state.board.values() {
                if !super::is_card_id_shielded(state, placed.card_id) {
                    pushed_any = true;
                    actions.push(GameAction::PowerSanctuary {
                        protect_self: true,
                        target: SanctuaryTarget::Card(placed.card_id),
                    });
                    if actions.len() >= limit {
                        return;
                    }
                }
            }
            if !pushed_any {
                actions.push(GameAction::PowerSanctuary {
                    protect_self: true,
                    target: SanctuaryTarget::None,
                });
            }
        }
    }
}

pub(super) fn apply_sanctuary_action(
    state: &mut GameState,
    a_idx: usize,
    is_greed_bonus: bool,
    action: GameAction,
) -> Result<(), EngineError> {
    let GameAction::PowerSanctuary {
        protect_self,
        target,
    } = action
    else {
        return Err(EngineError::InvalidAction("expected PowerSanctuary"));
    };
    let Some(scope) = state.ruleset.sanctuary_scope() else {
        return Err(EngineError::IllegalTarget("sanctuary is not active"));
    };
    let n = state.players.len() as u32;
    let until = state.turn + n;
    let has_explorer = state.players[a_idx].explorer.is_some();

    let apply_card = |state: &mut GameState, cid| -> Result<(), EngineError> {
        let on_board = state.board.values().any(|p| p.card_id == cid);
        if !on_board {
            return Err(EngineError::IllegalTarget("sanctuary card not on board"));
        }
        if super::is_card_id_shielded(state, cid) {
            return Err(EngineError::IllegalTarget(
                "sanctuary card already shielded",
            ));
        }
        state.players[a_idx].shielded_card_id = Some(cid);
        state.players[a_idx].card_shield_until_turn = until;
        state.telemetry.sanctuary_card_uses += 1;
        Ok(())
    };
    let apply_perim = |state: &mut GameState| -> Result<(), EngineError> {
        let Some(ex) = state.players[a_idx].explorer else {
            return Err(EngineError::IllegalTarget(
                "no explorer for perimeter sanctuary",
            ));
        };
        state.players[a_idx].perimeter_shield_coord = Some(ex.pos.coord);
        state.players[a_idx].perimeter_shield_until_turn = until;
        state.telemetry.sanctuary_perimeter_uses += 1;
        Ok(())
    };
    let apply_self = |state: &mut GameState| {
        state.players[a_idx].sabotage_immune_until_turn = until;
        state.telemetry.sanctuary_self_uses += 1;
    };

    let bad = || {
        Err(EngineError::InvalidAction(
            "sanctuary target does not match active sanctuary scope",
        ))
    };
    match scope {
        SanctuaryScope::SelfOrPerimeter => match (protect_self, target) {
            (true, SanctuaryTarget::None) => apply_self(state),
            (false, SanctuaryTarget::Perimeter) => apply_perim(state)?,
            (
                true | false,
                SanctuaryTarget::None | SanctuaryTarget::Perimeter | SanctuaryTarget::Card(_),
            ) => {
                return bad();
            }
        },
        SanctuaryScope::SelfAndPerimeter => match (protect_self, target) {
            (true, SanctuaryTarget::Perimeter) if has_explorer => {
                apply_self(state);
                apply_perim(state)?;
            }
            (true, SanctuaryTarget::None) if !has_explorer => apply_self(state),
            (
                true | false,
                SanctuaryTarget::None | SanctuaryTarget::Perimeter | SanctuaryTarget::Card(_),
            ) => {
                return bad();
            }
        },
        SanctuaryScope::CardOnly => match (protect_self, target) {
            (false, SanctuaryTarget::Card(cid)) => apply_card(state, cid)?,
            (
                true | false,
                SanctuaryTarget::None | SanctuaryTarget::Perimeter | SanctuaryTarget::Card(_),
            ) => {
                return bad();
            }
        },
        SanctuaryScope::SelfOrCard => match (protect_self, target) {
            (true, SanctuaryTarget::None) => apply_self(state),
            (false, SanctuaryTarget::Card(cid)) => apply_card(state, cid)?,
            (
                true | false,
                SanctuaryTarget::None | SanctuaryTarget::Perimeter | SanctuaryTarget::Card(_),
            ) => {
                return bad();
            }
        },
        SanctuaryScope::SelfAndCard => match (protect_self, target) {
            (true, SanctuaryTarget::Card(cid)) => {
                apply_self(state);
                apply_card(state, cid)?;
            }
            (true, SanctuaryTarget::None)
                if state
                    .board
                    .values()
                    .all(|p| super::is_card_id_shielded(state, p.card_id)) =>
            {
                apply_self(state);
            }
            (
                true | false,
                SanctuaryTarget::None | SanctuaryTarget::Perimeter | SanctuaryTarget::Card(_),
            ) => {
                return bad();
            }
        },
    }
    finish_after_power(state, is_greed_bonus);
    Ok(())
}
