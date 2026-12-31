use super::board_powers::{
    push_brawn_actions, push_creativity_actions, push_deviance_actions, push_know_how_actions,
    push_logic_actions,
};
use super::is_player_sabotage_protected;
use super::placement::{PlacementFrontier, get_legal_placements_for_card_with_frontier};
use super::powers::{can_greed_play, can_luck_replace_hand};
use super::sanctuary::push_sanctuary_actions;
use crate::graph::{StepOutcome, get_all_board_tiles, get_stealth_destinations, step_explorer};
use crate::types::{
    CharmMode, DefenseSlot, Facing, GameAction, GamePhase, GameState, LuckMode,
    PendingPowerContext, PhilosophyMode, Power, PowerSourceKey, TurnOrderChoice,
};

#[inline]
pub(super) fn can_chain_into_power(pending: &PendingPowerContext, next_power: Power) -> bool {
    (pending.chain_powers_mask & next_power.bit()) == 0
}

#[must_use]
pub fn power_is_live(state: &GameState, pending: &PendingPowerContext) -> bool {
    let acts = get_legal_power_actions(state, pending, 1);
    !acts.is_empty() && !matches!(acts[0], GameAction::PowerFizzle)
}

pub(super) fn get_legal_power_actions(
    state: &GameState,
    pending: &PendingPowerContext,
    limit: usize,
) -> Vec<GameAction> {
    let active = &state.players[state.active_player_index as usize];
    let mut actions = Vec::new();

    match pending.power {
        Power::Curiosity => {
            if let Some(ex) = active.explorer {
                actions.push(GameAction::PowerCuriosity {
                    facing: ex.facing.flip(),
                });
            }
        }
        Power::Charm => {
            for other in &state.players {
                if other.id == active.id || is_player_sabotage_protected(state, other.id) {
                    continue;
                }
                match state.ruleset.charm {
                    CharmMode::FlipOnly | CharmMode::FlipAndPeek => {
                        if let Some(ex) = other.explorer {
                            actions.push(GameAction::PowerCharm {
                                target_player_id: other.id,
                                facing: Some(ex.facing.flip()),
                            });
                        }
                    }
                    CharmMode::PeekAndSwap => {
                        if !other.hand.is_empty() {
                            actions.push(GameAction::PowerCharm {
                                target_player_id: other.id,
                                facing: None,
                            });
                        }
                    }
                }
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Gusto => {
            if active.explorer.is_some() {
                actions.push(GameAction::PowerGusto);
            }
        }
        Power::Command => {
            for other in &state.players {
                if other.id == active.id
                    || other.explorer.is_none()
                    || is_player_sabotage_protected(state, other.id)
                {
                    continue;
                }
                actions.push(GameAction::PowerCommand {
                    target_player_id: other.id,
                });
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Stealth => {
            if let Some(ex) = active.explorer {
                let dests = get_stealth_destinations(
                    &state.board,
                    &state.cards,
                    ex.pos,
                    state.ruleset.stealth,
                    state.effective_playmat_spec(),
                );
                for sc in dests {
                    actions.push(GameAction::PowerStealth {
                        dest: sc.dest,
                        facing: Facing::In,
                    });
                    if actions.len() >= limit {
                        break;
                    }
                    actions.push(GameAction::PowerStealth {
                        dest: sc.dest,
                        facing: Facing::Out,
                    });
                    if actions.len() >= limit {
                        break;
                    }
                }
            }
        }
        Power::Logic => push_logic_actions(state, &mut actions, limit),
        Power::Brawn => push_brawn_actions(state, &mut actions, limit),
        Power::Deviance => push_deviance_actions(state, &mut actions, limit),
        Power::Creativity => push_creativity_actions(state, active, &mut actions, limit),
        Power::KnowHow => push_know_how_actions(state, active, &mut actions, limit),
        Power::Luck => match state.ruleset.defense {
            DefenseSlot::Luck { .. } => {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            }
            DefenseSlot::None { luck, .. }
            | DefenseSlot::KnowHow { luck, .. }
            | DefenseSlot::Philosophy { luck, .. } => match luck {
                LuckMode::ReplaceHand => {
                    if can_luck_replace_hand(state, !active.hand.is_empty()) {
                        actions.push(GameAction::PowerLuck);
                    }
                }
                LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
                    if !state.draw_pile.is_empty() || !state.discard_pile.is_empty() {
                        actions.push(GameAction::PowerLuck);
                    }
                }
            },
        },
        Power::Philosophy => match state.ruleset.defense {
            DefenseSlot::Philosophy { .. } => {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            }
            DefenseSlot::None { philosophy, .. }
            | DefenseSlot::KnowHow { philosophy, .. }
            | DefenseSlot::Luck { philosophy, .. } => {
                let live = match philosophy {
                    PhilosophyMode::DiscardBlindTop | PhilosophyMode::DiscardDraw2Pick1 => {
                        !state.draw_pile.is_empty() || !state.discard_pile.is_empty()
                    }
                    PhilosophyMode::DiscardDraw1Hand => {
                        !state.draw_pile.is_empty()
                            || !state.discard_pile.is_empty()
                            || active.goal_card_id.is_some()
                    }
                    PhilosophyMode::KeepGoalHand => !active.hand.is_empty(),
                };
                if live {
                    actions.push(GameAction::PowerPhilosophy);
                }
            }
        },
        Power::Faith => {
            if let Some(goal_id) = active.goal_card_id {
                let src = PowerSourceKey::Faith(goal_id);
                for p in state.card(goal_id).powers {
                    if can_chain_into_power(pending, p)
                        && power_is_live(state, &pending.chain_child(src, p))
                    {
                        actions.push(GameAction::PowerFaith { power: p });
                        if actions.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Power::Wit => {
            if let Some(ex) = active.explorer
                && let Some(placed) = state.board.get(&ex.pos.coord)
            {
                let src = PowerSourceKey::Wit(ex.pos.coord);
                for p in state.card(placed.card_id).powers {
                    if can_chain_into_power(pending, p)
                        && power_is_live(state, &pending.chain_child(src, p))
                    {
                        actions.push(GameAction::PowerWit { power: p });
                        if actions.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Power::Greed => {
            if can_greed_play(state) {
                actions.push(GameAction::PowerGreed);
            }
        }
        Power::Lust => {
            for &cid in &active.hand {
                let src = PowerSourceKey::Lust(cid);
                for p in state.card(cid).powers {
                    if can_chain_into_power(pending, p)
                        && power_is_live(state, &pending.chain_child(src, p))
                    {
                        actions.push(GameAction::PowerLust {
                            hand_card_id: cid,
                            power: p,
                        });
                        if actions.len() >= limit {
                            break;
                        }
                    }
                }
                if actions.len() >= limit {
                    break;
                }
            }
        }
    }

    if actions.is_empty() {
        vec![GameAction::PowerFizzle]
    } else {
        actions
    }
}

#[must_use]
pub fn get_legal_actions(state: &GameState, limit: usize) -> Vec<GameAction> {
    match &state.phase {
        GamePhase::SetupGoal { player_index } => state.players[*player_index as usize]
            .hand
            .iter()
            .take(limit)
            .map(|&card_id| GameAction::SetupGoal { card_id })
            .collect(),
        GamePhase::SetupPlace { player_index } => {
            let player = &state.players[*player_index as usize];
            let mut actions = Vec::new();
            let hand_len = player.hand.len();
            if hand_len == 0 || limit == 0 {
                return actions;
            }
            let frontier = PlacementFrontier::compute(state);
            for (idx, &card_id) in player.hand.iter().enumerate() {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                let rem_cards = (hand_len - idx).max(1);
                let card_quota = if limit == usize::MAX {
                    usize::MAX
                } else {
                    rem.div_ceil(rem_cards)
                };
                for slot in get_legal_placements_for_card_with_frontier(
                    state, &frontier, card_id, card_quota,
                ) {
                    actions.push(GameAction::SetupPlace {
                        card_id,
                        coord: slot.coord,
                        rotation: slot.rotation,
                    });
                }
            }
            actions
        }
        GamePhase::SetupExplorer { .. } => {
            let tiles = get_all_board_tiles(&state.board, &state.cards);
            let mut actions = Vec::with_capacity((tiles.len() * 2).min(limit));
            for pos in tiles {
                if actions.len() >= limit {
                    break;
                }
                actions.push(GameAction::SetupExplorer {
                    pos,
                    facing: Facing::In,
                });
                if actions.len() >= limit {
                    break;
                }
                actions.push(GameAction::SetupExplorer {
                    pos,
                    facing: Facing::Out,
                });
            }
            actions
        }
        GamePhase::ChooseTurnOrder => {
            let mut actions = vec![
                GameAction::ChooseTurnOrder {
                    order: TurnOrderChoice::MoveFirst,
                },
                GameAction::ChooseTurnOrder {
                    order: TurnOrderChoice::PlayFirst,
                },
            ];
            actions.truncate(limit);
            actions
        }
        GamePhase::Move(mv) => {
            let Some(ex) = state.players[mv.target_player_id as usize].explorer else {
                return Vec::new();
            };
            let mut actions = match step_explorer(
                &state.board,
                &state.cards,
                ex,
                state.effective_playmat_spec(),
            ) {
                StepOutcome::Choice { options } => vec![
                    GameAction::StepMove {
                        branch: Some(options[0].branch),
                    },
                    GameAction::StepMove {
                        branch: Some(options[1].branch),
                    },
                ],
                StepOutcome::Move { .. } | StepOutcome::DeadEnd | StepOutcome::Void => {
                    vec![GameAction::StepMove { branch: None }]
                }
            };
            actions.truncate(limit);
            actions
        }
        GamePhase::ChooseVoidGoal { .. } => {
            let mut actions = vec![
                GameAction::ChooseVoidGoal { swap_goal: false },
                GameAction::ChooseVoidGoal { swap_goal: true },
            ];
            actions.truncate(limit);
            actions
        }
        GamePhase::SelectSwappedGoal { candidates, .. } => candidates
            .iter()
            .take(limit)
            .map(|&card_id| GameAction::SelectSwappedGoal { card_id })
            .collect(),
        GamePhase::PickGoalFromHand {
            player_id,
            disallow_card_id,
            ..
        } => state.players[*player_id as usize]
            .hand
            .iter()
            .copied()
            .filter(|&cid| Some(cid) != *disallow_card_id)
            .take(limit)
            .map(|card_id| GameAction::PickGoalFromHand { card_id })
            .collect(),
        GamePhase::PlayCard { is_greed_bonus, .. } => {
            let active = &state.players[state.active_player_index as usize];
            let mut actions = Vec::new();
            let hand_len = active.hand.len();
            if hand_len == 0 || limit == 0 {
                return actions;
            }
            if *is_greed_bonus && state.ruleset.greed_reinvention {
                for &card_id in &active.hand {
                    if actions.len() < limit {
                        actions.push(GameAction::GreedReinventGoal { card_id });
                    }
                }
            }
            let frontier = PlacementFrontier::compute(state);
            for (idx, &card_id) in active.hand.iter().enumerate() {
                let rem = limit.saturating_sub(actions.len());
                if rem == 0 {
                    break;
                }
                let rem_cards = (hand_len - idx).max(1);
                let card_quota = if limit == usize::MAX {
                    usize::MAX
                } else {
                    rem.div_ceil(rem_cards)
                };
                for slot in get_legal_placements_for_card_with_frontier(
                    state, &frontier, card_id, card_quota,
                ) {
                    actions.push(GameAction::PlayCard {
                        card_id,
                        coord: slot.coord,
                        rotation: slot.rotation,
                    });
                }
            }
            actions
        }
        GamePhase::ChoosePower {
            played_card_id,
            greed_depth,
            side_hustle_chain,
            ..
        } => {
            let card = state.card(*played_card_id);
            let mut actions = Vec::with_capacity(3);
            if let Some(sh) = side_hustle_chain {
                let src = PowerSourceKey::Played(*played_card_id);
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: src,
                    chain_sources: sh.chain_sources.clone(),
                    chain_powers_mask: sh.chain_powers_mask,
                    greed_depth: *greed_depth,
                };
                for p in card.powers {
                    if can_chain_into_power(&pseudo_parent, p)
                        && power_is_live(state, &pseudo_parent.chain_child(src, p))
                    {
                        actions.push(GameAction::ChoosePower { power: p });
                    }
                }
            } else {
                for p in card.powers {
                    actions.push(GameAction::ChoosePower { power: p });
                }
            }
            actions.push(GameAction::DeclinePower);
            actions.truncate(limit);
            actions
        }
        GamePhase::ResolvePower { pending, .. } => get_legal_power_actions(state, pending, limit),
        GamePhase::CharmSwap {
            target_player_id, ..
        } => {
            let mut actions = vec![GameAction::CharmSwapCards {
                own_card_id: None,
                target_card_id: None,
            }];
            let active = &state.players[state.active_player_index as usize];
            let target = &state.players[*target_player_id as usize];
            'pairs: for &own_cid in &active.hand {
                for &tgt_cid in &target.hand {
                    if actions.len() >= limit {
                        break 'pairs;
                    }
                    actions.push(GameAction::CharmSwapCards {
                        own_card_id: Some(own_cid),
                        target_card_id: Some(tgt_cid),
                    });
                }
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::TrimHand { .. } => state.players[state.active_player_index as usize]
            .hand
            .iter()
            .take(limit)
            .map(|&card_id| GameAction::DiscardHandCard { card_id })
            .collect(),
        GamePhase::GameOver { .. } => Vec::new(),
    }
}
