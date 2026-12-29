use super::{
    WireActiveMoveContext, WireCardDef, WireExhaustionResume, WireExplorerState, WireGameEvent,
    WireGameOverReason, WirePendingPowerContext, WirePlacedCard, WirePlayerState,
    WireRulesetConfig, coord_key, format_source_key, parse_source_key, validate_core_state,
    wire_board_to_core, wire_cards_to_slice,
};
use crate::error::{WasmError, WasmResult};
use lablife_core::CardId;
use lablife_rules::types::{
    GameOverReason, GamePhase, GameState, GameTelemetry, GoalSwapSource, HexCoord, LuckChainState,
    PlayerId, PlayerState, Power,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireGamePhase {
    #[serde(rename_all = "camelCase")]
    SetupGoal {
        player_index: PlayerId,
    },
    #[serde(rename_all = "camelCase")]
    SetupPlace {
        player_index: PlayerId,
    },
    #[serde(rename_all = "camelCase")]
    SetupExplorer {
        player_index: PlayerId,
    },
    ChooseTurnOrder,
    #[serde(rename_all = "camelCase")]
    Move {
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    #[serde(rename_all = "camelCase")]
    ChooseVoidGoal {
        player_id: PlayerId,
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    #[serde(rename_all = "camelCase")]
    SelectSwappedGoal {
        player_id: PlayerId,
        candidate_card_ids: Vec<CardId>,
        #[cfg_attr(feature = "ts", ts(type = "\"crossroads\" | \"drawn\""))]
        source_kind: String,
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    #[serde(rename_all = "camelCase")]
    PlayCard {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        luck_chain_sources: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        luck_chain_powers: Option<Vec<Power>>,
    },
    #[serde(rename_all = "camelCase")]
    ResolvePower {
        pending: WirePendingPowerContext,
        is_greed_bonus: bool,
    },
    #[serde(rename_all = "camelCase")]
    DraftMarket {
        resume: WireExhaustionResume,
    },
    #[serde(rename_all = "camelCase")]
    TrimHand {
        max_hand: u8,
        resume: WireExhaustionResume,
    },
    #[serde(rename_all = "camelCase")]
    DrawExhausted {
        decider_player_id: PlayerId,
        resume: WireExhaustionResume,
    },
    #[serde(rename_all = "camelCase")]
    GameOver {
        winner_ids: Vec<PlayerId>,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        reason_kind: Option<WireGameOverReason>,
    },
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireGameState {
    pub seed: String,
    pub rng_state: u32,
    pub ruleset: WireRulesetConfig,
    pub target_points: i16,
    pub cards_by_id: BTreeMap<String, WireCardDef>,
    pub draw_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub board: BTreeMap<String, WirePlacedCard>,
    pub players: Vec<WirePlayerState>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub sudden_death: bool,
    #[serde(default)]
    pub reshuffles: u32,
    #[serde(default)]
    pub turn_moved: bool,
    #[serde(default)]
    pub turn_played_card: bool,
    #[serde(default)]
    pub turn_used_avatar: bool,
    #[serde(default)]
    pub pending_hand_trim: bool,
    #[serde(default)]
    pub bonus_move_steps: u8,
    #[serde(default)]
    pub crossroads_cards: Vec<CardId>,
    #[serde(default)]
    pub market_cards: Vec<CardId>,
    #[serde(default)]
    pub market_blind_streak: u8,
    #[serde(default)]
    pub pending_chapter_pivots: u8,
    #[serde(default)]
    pub is_twin_explorers: bool,
    #[serde(default)]
    pub turn_scored_coords: Vec<(PlayerId, HexCoord)>,
    #[serde(default)]
    pub final_round_triggered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub side_hustle_followup: Option<(CardId, Power, u16)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub paused_move: Option<WireActiveMoveContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub deferred_greed_depth: Option<u8>,
    pub phase: WireGamePhase,
    #[cfg_attr(feature = "ts", ts(as = "Vec<super::WireGameEventTs>"))]
    pub events: Vec<WireGameEvent>,
}

pub fn wire_state_to_core(ws: &WireGameState) -> WasmResult<GameState> {
    let cards = wire_cards_to_slice(&ws.cards_by_id)?;
    let board = wire_board_to_core(&ws.board)?;
    let mut players = Vec::with_capacity(ws.players.len());
    for p in &ws.players {
        players.push(PlayerState {
            id: p.id,
            score: p.score,
            goal_card_id: p.goal_card_id,
            hand: p.hand.clone(),
            explorer: match &p.explorer {
                Some(e) => Some(e.to_core()?),
                None => None,
            },
            last_score_change_turn: p.last_score_change_turn,
            avatar_ability: p.avatar_ability,
            avatar_charges: p.avatar_charges,
            ward_until_turn: p.ward_until_turn,
            sabotage_immune_until_turn: p.sabotage_immune_until_turn,
            perimeter_shield_coord: p.perimeter_shield_coord,
            perimeter_shield_until_turn: p.perimeter_shield_until_turn,
            perimeter_protects_inhabitants: p.perimeter_protects_inhabitants,
            chapters_completed: p.chapters_completed,
        });
    }
    let phase = match &ws.phase {
        WireGamePhase::SetupGoal { player_index } => GamePhase::SetupGoal {
            player_index: *player_index,
        },
        WireGamePhase::SetupPlace { player_index } => GamePhase::SetupPlace {
            player_index: *player_index,
        },
        WireGamePhase::SetupExplorer { player_index } => GamePhase::SetupExplorer {
            player_index: *player_index,
        },
        WireGamePhase::ChooseTurnOrder => GamePhase::ChooseTurnOrder,
        WireGamePhase::Move { mv } => GamePhase::Move(mv.to_core()?),
        WireGamePhase::ChooseVoidGoal { player_id, mv } => GamePhase::ChooseVoidGoal {
            player_id: *player_id,
            mv: mv.to_core()?,
        },
        WireGamePhase::SelectSwappedGoal {
            player_id,
            candidate_card_ids,
            source_kind,
            mv,
        } => {
            let source = match source_kind.as_str() {
                "crossroads" => GoalSwapSource::Crossroads,
                "drawn" => GoalSwapSource::Drawn(candidate_card_ids.clone()),
                other => {
                    return Err(WasmError::Validation(format!(
                        "unknown select-swapped-goal sourceKind: {other}"
                    )));
                }
            };
            GamePhase::SelectSwappedGoal {
                player_id: *player_id,
                source,
                mv: mv.to_core()?,
            }
        }
        WireGamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => GamePhase::PlayCard {
            is_greed_bonus: *is_greed_bonus,
            greed_depth: *greed_depth,
        },
        WireGamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain_sources,
            luck_chain_powers,
        } => {
            let luck_chain = match (luck_chain_sources, luck_chain_powers) {
                (Some(srcs), powers_opt) => {
                    let mut chain_sources = Vec::with_capacity(srcs.len());
                    for s in srcs {
                        chain_sources.push(parse_source_key(s)?);
                    }
                    let mut mask = 0u16;
                    if let Some(ps) = powers_opt {
                        for &p in ps {
                            mask |= p.bit();
                        }
                    }
                    Some(Box::new(LuckChainState {
                        chain_sources,
                        chain_powers_mask: mask,
                    }))
                }
                (None, Some(ps)) if !ps.is_empty() => {
                    return Err(WasmError::Validation(
                        "choose-power luckChainPowers provided without luckChainSources".to_owned(),
                    ));
                }
                (None, _) => None,
            };
            GamePhase::ChoosePower {
                played_card_id: *played_card_id,
                is_greed_bonus: *is_greed_bonus,
                greed_depth: *greed_depth,
                luck_chain,
            }
        }
        WireGamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => GamePhase::ResolvePower {
            pending: pending.to_core()?,
            is_greed_bonus: *is_greed_bonus,
        },
        WireGamePhase::DraftMarket { resume } => GamePhase::DraftMarket {
            resume: resume.to_core()?,
        },
        WireGamePhase::TrimHand { max_hand, resume } => GamePhase::TrimHand {
            max_hand: *max_hand,
            resume: resume.to_core()?,
        },
        WireGamePhase::DrawExhausted {
            decider_player_id,
            resume,
        } => GamePhase::DrawExhausted {
            decider_player_id: *decider_player_id,
            resume: resume.to_core()?,
        },
        WireGamePhase::GameOver {
            winner_ids,
            reason_kind,
            ..
        } => {
            let reason = reason_kind
                .ok_or_else(|| WasmError::Validation("missing game-over reasonKind".to_owned()))?
                .to_core();
            GamePhase::GameOver {
                winner_ids: winner_ids.clone(),
                reason,
            }
        }
    };

    let deck_power_counts = GameState::compute_deck_power_counts(&cards);
    let telemetry = GameTelemetry {
        reshuffles: ws.reshuffles,
        ..GameTelemetry::default()
    };
    let state = GameState {
        rng_state: ws.rng_state,
        ruleset: Arc::new(ws.ruleset.to_core()),
        target_points: ws.target_points,
        cards,
        deck_power_counts,
        draw_pile: ws.draw_pile.clone(),
        discard_pile: ws.discard_pile.clone(),
        board,
        players,
        active_player_index: ws.active_player_index,
        turn: ws.turn,
        sudden_death: ws.sudden_death,
        turn_moved: ws.turn_moved,
        turn_played_card: ws.turn_played_card,
        turn_used_avatar: ws.turn_used_avatar,
        pending_hand_trim: ws.pending_hand_trim,
        bonus_move_steps: ws.bonus_move_steps,
        turn_start_score: 0,
        turn_raw_score_delta: 0,
        turn_scored_positive: false,
        move_start_had_safe_path: false,
        move_start_had_safe_neg_path: false,
        turn_scored_coords: ws.turn_scored_coords.clone(),
        crossroads_cards: ws.crossroads_cards.clone(),
        market_cards: ws.market_cards.clone(),
        market_blind_streak: ws.market_blind_streak,
        pending_chapter_pivots: ws.pending_chapter_pivots,
        is_twin_explorers: ws.is_twin_explorers,
        final_round_triggered: ws.final_round_triggered,
        side_hustle_followup: ws.side_hustle_followup,
        paused_move: ws
            .paused_move
            .as_ref()
            .map(WireActiveMoveContext::to_core)
            .transpose()?,
        deferred_greed_depth: ws.deferred_greed_depth,
        phase,
        telemetry,
    };
    validate_core_state(&state)?;
    Ok(state)
}

pub(super) fn core_phase_to_wire<'a>(
    core: &GameState,
    player_name: impl Fn(usize) -> &'a str,
) -> WireGamePhase {
    match &core.phase {
        GamePhase::SetupGoal { player_index } => WireGamePhase::SetupGoal {
            player_index: *player_index,
        },
        GamePhase::SetupPlace { player_index } => WireGamePhase::SetupPlace {
            player_index: *player_index,
        },
        GamePhase::SetupExplorer { player_index } => WireGamePhase::SetupExplorer {
            player_index: *player_index,
        },
        GamePhase::ChooseTurnOrder => WireGamePhase::ChooseTurnOrder,
        GamePhase::Move(mv) => WireGamePhase::Move {
            mv: WireActiveMoveContext::from_core(*mv),
        },
        GamePhase::ChooseVoidGoal { player_id, mv } => WireGamePhase::ChooseVoidGoal {
            player_id: *player_id,
            mv: WireActiveMoveContext::from_core(*mv),
        },
        GamePhase::SelectSwappedGoal {
            player_id,
            source,
            mv,
        } => {
            let (candidate_card_ids, source_kind) = match source {
                GoalSwapSource::Crossroads => {
                    (core.crossroads_cards.clone(), "crossroads".to_owned())
                }
                GoalSwapSource::Drawn(c) => (c.clone(), "drawn".to_owned()),
            };
            WireGamePhase::SelectSwappedGoal {
                player_id: *player_id,
                candidate_card_ids,
                source_kind,
                mv: WireActiveMoveContext::from_core(*mv),
            }
        }
        GamePhase::PlayCard {
            is_greed_bonus,
            greed_depth,
        } => WireGamePhase::PlayCard {
            is_greed_bonus: *is_greed_bonus,
            greed_depth: *greed_depth,
        },
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain,
        } => {
            let (luck_chain_sources, luck_chain_powers) = if let Some(lc) = luck_chain {
                let srcs = lc
                    .chain_sources
                    .iter()
                    .map(|&k| format_source_key(k))
                    .collect();
                let ps = Power::ALL
                    .iter()
                    .copied()
                    .filter(|p| (lc.chain_powers_mask & p.bit()) != 0)
                    .collect();
                (Some(srcs), Some(ps))
            } else {
                (None, None)
            };
            WireGamePhase::ChoosePower {
                played_card_id: *played_card_id,
                is_greed_bonus: *is_greed_bonus,
                greed_depth: *greed_depth,
                luck_chain_sources,
                luck_chain_powers,
            }
        }
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => WireGamePhase::ResolvePower {
            pending: WirePendingPowerContext::from_core(pending),
            is_greed_bonus: *is_greed_bonus,
        },
        GamePhase::DraftMarket { resume } => WireGamePhase::DraftMarket {
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::TrimHand { max_hand, resume } => WireGamePhase::TrimHand {
            max_hand: *max_hand,
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::DrawExhausted {
            decider_player_id,
            resume,
        } => WireGamePhase::DrawExhausted {
            decider_player_id: *decider_player_id,
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::GameOver { winner_ids, reason } => {
            let reason_str = match reason {
                GameOverReason::TargetReached => {
                    if let Some(&wid) = winner_ids.first() {
                        let name = player_name(wid as usize);
                        let eff_score = lablife_rules::engine::effective_team_score(core, wid);
                        let eff_target = core.effective_target_points();
                        format!("{name} reached {eff_score} points (target {eff_target}).")
                    } else {
                        "Target reached.".to_string()
                    }
                }
                GameOverReason::SuddenDeathEnded => {
                    "Sudden death ended — highest score wins.".to_string()
                }
                GameOverReason::DrawExhausted => {
                    "Draw pile, discard pile, and all hands are empty — game ends in a draw."
                        .to_string()
                }
                GameOverReason::DeadlockTie => {
                    "Sealed-maze deadlock — game ends in a tie!".to_string()
                }
            };
            WireGamePhase::GameOver {
                winner_ids: winner_ids.clone(),
                reason: reason_str,
                reason_kind: Some(WireGameOverReason::from_core(*reason)),
            }
        }
    }
}

pub fn core_state_to_wire(
    core: &GameState,
    seed: String,
    ruleset: WireRulesetConfig,
    player_meta: &[(String, String, String)],
    cards_by_id: BTreeMap<String, WireCardDef>,
    events: Vec<WireGameEvent>,
) -> WireGameState {
    let mut board = BTreeMap::new();
    for (&coord, placed) in &core.board {
        board.insert(coord_key(coord), WirePlacedCard::from_core(placed));
    }

    let players: Vec<WirePlayerState> = core
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (name, control, color) = if let Some((n, ctrl, col)) = player_meta.get(i) {
                if core.is_twin_explorers && player_meta.len() == 2 {
                    (format!("{n} · A"), ctrl.clone(), col.clone())
                } else {
                    (n.clone(), ctrl.clone(), col.clone())
                }
            } else if !player_meta.is_empty() {
                let (n, ctrl, col) = &player_meta[i % player_meta.len()];
                let twin_name = if core.is_twin_explorers {
                    format!("{n} · B")
                } else {
                    n.clone()
                };
                (twin_name, ctrl.clone(), col.clone())
            } else {
                (
                    format!("P{}", i + 1),
                    "human".to_owned(),
                    "#888888".to_owned(),
                )
            };
            WirePlayerState {
                id: p.id,
                name,
                control,
                color,
                score: p.score,
                goal_card_id: p.goal_card_id,
                hand: p.hand.clone(),
                explorer: p.explorer.map(WireExplorerState::from_core),
                last_score_change_turn: p.last_score_change_turn,
                avatar_ability: p.avatar_ability,
                avatar_charges: p.avatar_charges,
                ward_until_turn: p.ward_until_turn,
                sabotage_immune_until_turn: p.sabotage_immune_until_turn,
                perimeter_shield_coord: p.perimeter_shield_coord,
                perimeter_shield_until_turn: p.perimeter_shield_until_turn,
                perimeter_protects_inhabitants: p.perimeter_protects_inhabitants,
                chapters_completed: p.chapters_completed,
            }
        })
        .collect();

    let phase = core_phase_to_wire(core, |idx| players[idx].name.as_str());

    WireGameState {
        seed,
        rng_state: core.rng_state,
        ruleset,
        target_points: core.target_points,
        cards_by_id,
        draw_pile: core.draw_pile.clone(),
        discard_pile: core.discard_pile.clone(),
        board,
        players,
        active_player_index: core.active_player_index,
        turn: core.turn,
        sudden_death: core.sudden_death,
        reshuffles: core.telemetry.reshuffles,
        turn_moved: core.turn_moved,
        turn_played_card: core.turn_played_card,
        turn_used_avatar: core.turn_used_avatar,
        pending_hand_trim: core.pending_hand_trim,
        bonus_move_steps: core.bonus_move_steps,
        crossroads_cards: core.crossroads_cards.clone(),
        market_cards: core.market_cards.clone(),
        market_blind_streak: core.market_blind_streak,
        pending_chapter_pivots: core.pending_chapter_pivots,
        is_twin_explorers: core.is_twin_explorers,
        turn_scored_coords: core.turn_scored_coords.clone(),
        final_round_triggered: core.final_round_triggered,
        side_hustle_followup: core.side_hustle_followup,
        paused_move: core.paused_move.map(WireActiveMoveContext::from_core),
        deferred_greed_depth: core.deferred_greed_depth,
        phase,
        events,
    }
}
