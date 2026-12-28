use super::board_powers::{
    push_brawn_actions, push_creativity_actions, push_deviance_actions, push_know_how_actions,
    push_logic_actions,
};
use super::is_player_sabotage_protected;
use super::placement::{
    PlacementFrontier, get_legal_placements_for_card_with_frontier, has_any_placement_for_hand,
};
use super::powers::can_greed_play;
use super::sanctuary::push_sanctuary_actions;
use super::turn_flow::can_invoke_armageddon;
use crate::graph::{StepOutcome, get_all_board_tiles, get_stealth_shortcuts, step_explorer};
use crate::types::{
    AfterMove, AvatarAbility, DeckExhaustionMode, ExhaustionChoice, Facing, GameAction, GamePhase,
    GameState, GoalSwapSource, LuckMode, PendingPowerContext, Power, PowerChainMode,
    PowerSourceKey, RulesetConfig, STEPS_PER_MOVE, TurnOrderChoice,
};

pub(super) fn can_chain_into_power(
    ruleset: &RulesetConfig,
    pending: &PendingPowerContext,
    next_source: PowerSourceKey,
    next_power: Power,
) -> bool {
    if ruleset.is_power_disabled(next_power) {
        return false;
    }
    if let Some(max_d) = ruleset.max_chain_depth
        && pending.chain_sources.len() >= max_d as usize
    {
        return false;
    }
    match ruleset.power_chain_mode {
        PowerChainMode::NoRepeatSource => !pending.chain_sources.contains(&next_source),
        PowerChainMode::NoRepeatPower => (pending.chain_powers_mask & next_power.bit()) == 0,
        PowerChainMode::MaxDepth => {
            let cap = ruleset.max_chain_depth.unwrap_or(4).min(6) as usize;
            pending.chain_sources.len() < cap
        }
    }
}

pub(super) fn can_use_avatar_ability(state: &GameState) -> bool {
    if state.turn_used_avatar {
        return false;
    }
    let active = &state.players[state.active_player_index as usize];
    if active.avatar_charges == 0 {
        return false;
    }
    let phase_ok = match &state.phase {
        GamePhase::ChooseTurnOrder => true,
        GamePhase::PlayCard { is_greed_bonus, .. } => !*is_greed_bonus,
        GamePhase::Move(mv) => {
            mv.controller_player_id == state.active_player_index
                && mv.target_player_id == state.active_player_index
                && !matches!(mv.after_move, AfterMove::FinishPower { .. })
                && mv.steps_remaining == STEPS_PER_MOVE
        }
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => false,
    };
    if !phase_ok {
        return false;
    }
    match active.avatar_ability {
        AvatarAbility::QuickStep => !state.turn_moved,
        AvatarAbility::FreeReorient => active.explorer.is_some(),
        AvatarAbility::CycleHand => !state.draw_pile.is_empty() || !state.discard_pile.is_empty(),
        AvatarAbility::Ward => true,
    }
}

pub fn power_is_live(state: &GameState, pending: &PendingPowerContext) -> bool {
    let acts = get_legal_power_actions(state, pending, 1);
    !acts.is_empty() && !matches!(acts[0], GameAction::PowerFizzle)
}

pub(super) fn get_legal_power_actions(
    state: &GameState,
    pending: &PendingPowerContext,
    limit: usize,
) -> Vec<GameAction> {
    if state.ruleset.is_power_disabled(pending.power) {
        return vec![GameAction::PowerFizzle];
    }

    let active = &state.players[state.active_player_index as usize];
    let mut actions = Vec::new();

    match pending.power {
        Power::Curiosity => {
            if let Some(ex) = active.explorer {
                actions.push(GameAction::PowerCuriosity {
                    facing: ex.facing.flip(),
                });
                if !state.ruleset.reorient_must_flip && actions.len() < limit {
                    actions.push(GameAction::PowerCuriosity { facing: ex.facing });
                }
            }
        }
        Power::Charm => {
            for other in &state.players {
                if super::twin::is_teammate(state, other.id, active.id)
                    || is_player_sabotage_protected(state, other.id)
                {
                    continue;
                }
                if let Some(ex) = other.explorer {
                    actions.push(GameAction::PowerCharm {
                        target_player_id: other.id,
                        facing: ex.facing.flip(),
                    });
                    if !state.ruleset.reorient_must_flip && actions.len() < limit {
                        actions.push(GameAction::PowerCharm {
                            target_player_id: other.id,
                            facing: ex.facing,
                        });
                    }
                    if actions.len() >= limit {
                        break;
                    }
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
                if super::twin::is_teammate(state, other.id, active.id)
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
                let shortcuts = get_stealth_shortcuts(
                    &state.board,
                    &state.cards,
                    ex.pos,
                    state.ruleset.stealth_allow_revisit_card,
                );
                for sc in shortcuts {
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
        Power::Deviance => push_deviance_actions(state, active, &mut actions, limit),
        Power::Creativity => push_creativity_actions(state, active, &mut actions, limit),
        Power::KnowHow => push_know_how_actions(state, active, &mut actions, limit),
        Power::Luck => match state.ruleset.luck_mode {
            LuckMode::Sanctuary => {
                push_sanctuary_actions(state, active.explorer.is_some(), &mut actions, limit);
            }
            LuckMode::DiscardAndDraw => {
                if !active.hand.is_empty()
                    || !state.draw_pile.is_empty()
                    || !state.discard_pile.is_empty()
                    || !state.sudden_death
                {
                    actions.push(GameAction::PowerLuck);
                }
            }
            LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 | LuckMode::TopDeckPower => {
                let allows_reshuffle = matches!(
                    state.ruleset.deck_exhaustion_mode,
                    DeckExhaustionMode::ReshuffleDiscard
                        | DeckExhaustionMode::ReshuffleThenSuddenDeath
                );
                if !state.draw_pile.is_empty()
                    || (!state.sudden_death && allows_reshuffle && !state.discard_pile.is_empty())
                {
                    actions.push(GameAction::PowerLuck);
                }
            }
        },
        Power::Philosophy => {
            // Philosophy stays strictly hand-to-Goal (never draws from Crossroads3).
            for &cid in &active.hand {
                actions.push(GameAction::PowerPhilosophy {
                    new_goal_card_id: cid,
                });
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Faith => {
            for (_, p, _) in super::faith::legal_faith_choices(state, pending) {
                actions.push(GameAction::PowerFaith { power: p });
                if actions.len() >= limit {
                    break;
                }
            }
        }
        Power::Wit => {
            if let Some(ex) = active.explorer
                && let Some(placed) = state.board.get(&ex.pos.coord)
            {
                let card = state.card(placed.card_id);
                let src = PowerSourceKey::Wit(ex.pos.coord);
                for p in card.powers {
                    if can_chain_into_power(&state.ruleset, pending, src, p)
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
            if can_greed_play(state, pending) {
                actions.push(GameAction::PowerGreed);
            }
        }
        Power::Lust => {
            for &cid in &active.hand {
                let card = state.card(cid);
                let src = PowerSourceKey::Lust(cid);
                for p in card.powers {
                    if can_chain_into_power(&state.ruleset, pending, src, p)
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
            if can_use_avatar_ability(state) {
                actions.push(GameAction::UseAvatarAbility);
            }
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
                state.ruleset.effective_playmat_spec(),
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
            if state.ruleset.mid_stride_play
                && !state.turn_played_card
                && mv.controller_player_id == mv.target_player_id
                && actions.len() < limit
            {
                let active_hand = &state.players[state.active_player_index as usize].hand;
                if !active_hand.is_empty() && has_any_placement_for_hand(state, active_hand) {
                    actions.push(GameAction::PauseMoveToPlay);
                }
            }
            if can_use_avatar_ability(state) && actions.len() < limit {
                actions.push(GameAction::UseAvatarAbility);
            }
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
        GamePhase::SelectSwappedGoal { source, .. } => {
            let cands = match source {
                GoalSwapSource::Crossroads => &state.crossroads_cards,
                GoalSwapSource::Drawn(c) => c,
            };
            cands
                .iter()
                .take(limit)
                .map(|&card_id| GameAction::SelectSwappedGoal { card_id })
                .collect()
        }
        GamePhase::PlayCard { is_greed_bonus, .. } => {
            let active = &state.players[state.active_player_index as usize];
            let mut actions = Vec::new();
            if can_use_avatar_ability(state) && actions.len() < limit {
                actions.push(GameAction::UseAvatarAbility);
            }
            let hand_len = active.hand.len();
            if hand_len == 0 || actions.len() >= limit {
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
            luck_chain,
            ..
        } => {
            let card = state.card(*played_card_id);
            let mut actions = Vec::with_capacity(3);
            if let Some(lc) = luck_chain {
                let src = PowerSourceKey::Luck(*played_card_id);
                let pseudo_parent = PendingPowerContext {
                    power: Power::Luck,
                    source_key: src,
                    chain_sources: lc.chain_sources.clone(),
                    chain_powers_mask: lc.chain_powers_mask,
                    greed_depth: *greed_depth,
                };
                let is_side_hustle = lc
                    .chain_sources
                    .contains(&PowerSourceKey::Played(*played_card_id));
                for p in card.powers {
                    let allowed = if is_side_hustle {
                        !state.ruleset.is_power_disabled(p) && (lc.chain_powers_mask & p.bit()) == 0
                    } else {
                        can_chain_into_power(&state.ruleset, &pseudo_parent, src, p)
                    };
                    if allowed && power_is_live(state, &pseudo_parent.chain_child(src, p)) {
                        actions.push(GameAction::ChoosePower { power: p });
                    }
                }
            } else {
                actions.push(GameAction::ChoosePower {
                    power: card.powers[0],
                });
                actions.push(GameAction::ChoosePower {
                    power: card.powers[1],
                });
            }
            if state.ruleset.optional_power {
                actions.push(GameAction::DeclinePower);
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::ResolvePower { pending, .. } => get_legal_power_actions(state, pending, limit),
        GamePhase::DraftMarket { .. } => super::market::get_legal_market_actions(state, limit),
        GamePhase::TrimHand { .. } => {
            let active = &state.players[state.active_player_index as usize];
            active
                .hand
                .iter()
                .take(limit)
                .map(|&card_id| GameAction::DiscardHandCard { card_id })
                .collect()
        }
        GamePhase::DrawExhausted { .. } => {
            let mut actions = vec![GameAction::ChooseExhaustion {
                mode: ExhaustionChoice::SuddenDeath,
            }];
            if can_invoke_armageddon(state) {
                actions.push(GameAction::ChooseExhaustion {
                    mode: ExhaustionChoice::Armageddon,
                });
            }
            actions.truncate(limit);
            actions
        }
        GamePhase::GameOver { .. } => Vec::new(),
    }
}
