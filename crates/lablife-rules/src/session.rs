use crate::engine::{apply_action, create_game, get_acting_player_index, get_legal_actions};
use crate::types::{
    CardDef, EngineError, GameAction, GamePhase, GameState, PlayerId, Power, RulesetConfig,
    RulesetError, RulesetSpec,
};
use lablife_core::{GameReplay, Seed};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Canonical human-readable game event synthesized deterministically by `GameSession`.
/// Shared identically across browser WASM, Cloudflare Workers, CLI, and test harnesses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEvent {
    pub seq: u32,
    pub turn: u32,
    pub player_id: PlayerId,
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<Power>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fizzled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_delta: Option<i16>,
}

/// Incremental outcome of applying a single `GameAction` to a `GameSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnDelta {
    pub events: Vec<GameEvent>,
    pub is_game_over: bool,
}

/// Pure Sans-I/O game session owning live `GameState`, deterministic event synthesis, and
/// complete action history for 1-click `GameReplay` export and bug reproduction.
#[derive(Debug, Clone)]
pub struct GameSession {
    seed: Seed,
    player_names: Vec<String>,
    role_names_by_card: HashMap<u16, String>,
    state: GameState,
    action_log: Vec<GameAction>,
    events: Vec<GameEvent>,
    next_seq: u32,
}

impl GameSession {
    pub fn new(
        seed: impl AsRef<str>,
        player_names: Vec<String>,
        target_points: i16,
        ruleset: RulesetConfig,
        prebuilt_deck: Option<Arc<[CardDef]>>,
        role_names_by_card: HashMap<u16, String>,
    ) -> Result<Self, EngineError> {
        let seed =
            Seed::new(seed.as_ref()).map_err(|e| EngineError::InvalidConfig(e.to_string()))?;
        let state = create_game(
            seed.as_str(),
            player_names.len(),
            target_points,
            ruleset,
            prebuilt_deck,
        )?;
        let player_names = if state.is_twin_explorers && player_names.len() == 2 {
            vec![
                format!("{} · A", player_names[0]),
                format!("{} · A", player_names[1]),
                format!("{} · B", player_names[0]),
                format!("{} · B", player_names[1]),
            ]
        } else {
            player_names
        };
        Ok(Self {
            seed,
            player_names,
            role_names_by_card,
            state,
            action_log: Vec::new(),
            events: Vec::new(),
            next_seq: 1,
        })
    }

    /// Reconstructs a `GameSession` deterministically by replaying every recorded action in a `GameReplay`.
    pub fn replay_from(
        replay: &GameReplay<GameAction>,
        player_names: Option<Vec<String>>,
        prebuilt_deck: Option<Arc<[CardDef]>>,
    ) -> Result<Self, EngineError> {
        replay
            .validate()
            .map_err(|e| EngineError::InvalidConfig(e.to_string()))?;
        let names = player_names.unwrap_or_else(|| {
            (0..replay.player_count)
                .map(|i| format!("Player {}", i + 1))
                .collect()
        });
        let mut session = Self::new(
            replay.seed.clone(),
            names,
            replay.target_points,
            replay.ruleset.to_config(),
            prebuilt_deck,
            HashMap::new(),
        )?;
        for &action in &replay.actions {
            session.apply(action)?;
        }
        Ok(session)
    }

    #[inline]
    pub fn seed(&self) -> &Seed {
        &self.seed
    }

    #[inline]
    pub fn state(&self) -> &GameState {
        &self.state
    }

    #[inline]
    pub fn player_names(&self) -> &[String] {
        &self.player_names
    }

    #[inline]
    pub fn events(&self) -> &[GameEvent] {
        &self.events
    }

    #[inline]
    pub fn action_log(&self) -> &[GameAction] {
        &self.action_log
    }

    #[inline]
    pub fn legal_actions(&self, limit: usize) -> Vec<GameAction> {
        get_legal_actions(&self.state, limit)
    }

    #[inline]
    pub fn is_game_over(&self) -> bool {
        matches!(self.state.phase, GamePhase::GameOver { .. })
    }

    /// Exports a compact, schema-versioned `GameReplay` (~1–2 KB) that reproduces this session bit-for-bit.
    pub fn to_replay(&self) -> Result<GameReplay<GameAction>, RulesetError> {
        let spec = RulesetSpec::try_from_config(&self.state.ruleset)?;
        let logical_players = if self.state.is_twin_explorers {
            2
        } else {
            self.state.players.len() as u8
        };
        Ok(GameReplay::new(
            self.seed.clone(),
            logical_players,
            self.state.target_points,
            spec,
            self.action_log.clone(),
        ))
    }

    /// Applies `action`, appends deterministic human-readable events, and records the action in the replay log.
    pub fn apply(&mut self, action: GameAction) -> Result<TurnDelta, EngineError> {
        let next_state = apply_action(&self.state, action)?;
        let delta_events = synthesize_turn_events(
            &self.state,
            &next_state,
            action,
            &self.player_names,
            &self.role_names_by_card,
            &mut self.next_seq,
        );
        self.events.extend(delta_events.iter().cloned());
        self.action_log.push(action);
        self.state = next_state;
        Ok(TurnDelta {
            events: delta_events,
            is_game_over: self.is_game_over(),
        })
    }
}

/// Pure event synthesizer comparing `(prev, next, action)` — shared identically by `GameSession`
/// and stateless wire callers (such as legacy snapshot-based WASM hooks).
pub fn synthesize_turn_events<S: std::hash::BuildHasher>(
    prev_core: &GameState,
    next_core: &GameState,
    action: GameAction,
    player_names: &[String],
    role_names_by_card: &HashMap<u16, String, S>,
    next_seq: &mut u32,
) -> Vec<GameEvent> {
    let mut out = Vec::new();
    let mut push = |player_id: PlayerId,
                    kind: &str,
                    summary: String,
                    power: Option<Power>,
                    fizzled: Option<bool>,
                    points_delta: Option<i16>| {
        out.push(GameEvent {
            seq: *next_seq,
            turn: prev_core.turn,
            player_id,
            kind: kind.to_string(),
            summary,
            power,
            fizzled,
            points_delta,
        });
        *next_seq += 1;
    };

    let actor_id = get_acting_player_index(prev_core).unwrap_or(prev_core.active_player_index);
    let name_of = |pid: PlayerId| -> String {
        player_names
            .get(pid as usize)
            .cloned()
            .unwrap_or_else(|| format!("Player {}", pid + 1))
    };
    let actor_name = name_of(actor_id);

    match action {
        GameAction::SetupGoal { card_id } => {
            let role = role_names_by_card
                .get(&card_id)
                .map_or_default(|r| r.split_whitespace().collect::<Vec<_>>().join(" "));
            push(
                actor_id,
                "setup-goal",
                format!("{actor_name} chose goal \"{role}\"."),
                None,
                None,
                None,
            );
        }
        GameAction::SetupPlace { coord, .. } => {
            push(
                actor_id,
                "setup-place",
                format!(
                    "{actor_name} placed starting card at ({}, {}).",
                    coord.q, coord.r
                ),
                None,
                None,
                None,
            );
        }
        GameAction::SetupExplorer { pos, .. } => {
            push(
                actor_id,
                "setup-explorer",
                format!(
                    "{actor_name} placed explorer on ({},{}).",
                    pos.coord.q, pos.coord.r
                ),
                None,
                None,
                None,
            );
        }
        GameAction::StepMove { .. } => {
            if let GamePhase::Move(mv) = &prev_core.phase {
                let mid = mv.target_player_id;
                let scorer_id = crate::engine::move_scorer_id(prev_core, *mv);
                let mname = name_of(mid);
                let score_delta = next_core.players[scorer_id as usize].score
                    - prev_core.players[scorer_id as usize].score;
                if next_core.telemetry.dead_ends > prev_core.telemetry.dead_ends {
                    let summary = if scorer_id == mid {
                        format!("{mname} hit a dead-end, reoriented ({score_delta} pt).")
                    } else {
                        let sname = name_of(scorer_id);
                        format!("{mname} hit a dead-end, reoriented ({sname} {score_delta} pt).")
                    };
                    push(
                        scorer_id,
                        "dead-end",
                        summary,
                        None,
                        None,
                        Some(score_delta),
                    );
                } else if next_core.telemetry.voids > prev_core.telemetry.voids {
                    push(
                        scorer_id,
                        "void",
                        format!("{mname} entered the void and reoriented."),
                        None,
                        None,
                        (score_delta != 0).then_some(score_delta),
                    );
                } else {
                    let prev_c = prev_core.players[mid as usize]
                        .explorer
                        .map(|e| e.pos.coord);
                    let next_c = next_core.players[mid as usize]
                        .explorer
                        .map(|e| e.pos.coord);
                    if let (Some(pc), Some(nc)) = (prev_c, next_c)
                        && pc != nc
                    {
                        let sign = if score_delta >= 0 { "+" } else { "" };
                        let summary = if scorer_id == mid {
                            format!(
                                "{mname} entered ({},{}): {sign}{score_delta} pts (now {}).",
                                nc.q, nc.r, next_core.players[scorer_id as usize].score
                            )
                        } else {
                            let sname = name_of(scorer_id);
                            format!(
                                "{mname} entered ({},{}): {sname} {sign}{score_delta} pts (now {}).",
                                nc.q, nc.r, next_core.players[scorer_id as usize].score
                            )
                        };
                        push(
                            scorer_id,
                            "enter-card",
                            summary,
                            None,
                            None,
                            Some(score_delta),
                        );
                    }
                }
            }
        }
        GameAction::PlayCard { card_id, coord, .. } => {
            push(
                actor_id,
                "play-card",
                format!(
                    "{actor_name} placed card #{card_id} at ({}, {}).",
                    coord.q, coord.r
                ),
                None,
                None,
                None,
            );
        }
        GameAction::ChooseTurnOrder { order } => {
            push(
                actor_id,
                "turn-order",
                format!("{actor_name} chose {order:?} this turn."),
                None,
                None,
                None,
            );
        }
        GameAction::UseAvatarAbility => {
            let ab = prev_core.players[actor_id as usize].avatar_ability;
            push(
                actor_id,
                "avatar-ability",
                format!("{actor_name} activated avatar ability {ab:?}."),
                None,
                None,
                None,
            );
        }
        GameAction::ChoosePower { .. }
        | GameAction::ChooseExhaustion { .. }
        | GameAction::ChooseVoidGoal { .. }
        | GameAction::SelectSwappedGoal { .. }
        | GameAction::DiscardHandCard { .. } => {}
        GameAction::DraftMarketCard { card_id } => {
            let msg = match card_id {
                Some(cid) => format!("{actor_name} drafted card #{cid} from the Open Market."),
                None => format!("{actor_name} drew blindly from the deck."),
            };
            push(actor_id, "draft-market", msg, None, None, None);
        }
        GameAction::GreedReinventGoal { card_id } => {
            push(
                actor_id,
                "power",
                format!("{actor_name} reinvented their Goal with card #{card_id}."),
                Some(Power::Greed),
                None,
                None,
            );
        }
        GameAction::PauseMoveToPlay => {
            push(
                actor_id,
                "turn-order",
                format!("{actor_name} paused mid-stride to play a card."),
                None,
                None,
                None,
            );
        }
        GameAction::DeclinePower => {
            push(
                actor_id,
                "power",
                format!("{actor_name} declined to use a power."),
                None,
                None,
                None,
            );
        }
        GameAction::PowerFizzle => {
            if let GamePhase::ResolvePower { pending, .. } = &prev_core.phase {
                push(
                    actor_id,
                    "power",
                    format!("{actor_name}'s {:?} fizzled.", pending.power),
                    Some(pending.power),
                    Some(true),
                    None,
                );
            }
        }
        GameAction::PowerCuriosity { .. }
        | GameAction::PowerCharm { .. }
        | GameAction::PowerGusto
        | GameAction::PowerCommand { .. }
        | GameAction::PowerStealth { .. }
        | GameAction::PowerLogic { .. }
        | GameAction::PowerBrawn { .. }
        | GameAction::PowerDeviance { .. }
        | GameAction::PowerCreativity { .. }
        | GameAction::PowerCreativityMarket { .. }
        | GameAction::PowerKnowHow { .. }
        | GameAction::PowerSanctuary { .. }
        | GameAction::PowerLuck
        | GameAction::PowerPhilosophy { .. }
        | GameAction::PowerFaith { .. }
        | GameAction::PowerWit { .. }
        | GameAction::PowerGreed
        | GameAction::PowerLust { .. } => {
            if let GamePhase::ResolvePower { pending, .. } = &prev_core.phase {
                let score_delta = next_core.players[actor_id as usize].score
                    - prev_core.players[actor_id as usize].score;
                let pts = (pending.power == Power::Stealth).then_some(score_delta);
                push(
                    actor_id,
                    "power",
                    format!("{actor_name} used {:?}.", pending.power),
                    Some(pending.power),
                    None,
                    pts,
                );
            }
        }
    }

    if next_core.telemetry.reshuffles > prev_core.telemetry.reshuffles {
        push(
            prev_core.active_player_index,
            "reshuffle",
            "Draw pile empty — reshuffled discard pile into draw pile.".to_string(),
            None,
            None,
            None,
        );
    }
    if next_core.telemetry.armageddons > prev_core.telemetry.armageddons {
        push(
            actor_id,
            "armageddon",
            "Armageddon! Uninhabited cards and discards reshuffled into draw pile.".to_string(),
            None,
            None,
            None,
        );
    }
    if next_core.sudden_death && !prev_core.sudden_death {
        push(
            actor_id,
            "sudden-death",
            "Sudden Death invoked — no more draws!".to_string(),
            None,
            None,
            None,
        );
    }
    if matches!(next_core.phase, GamePhase::DrawExhausted { .. })
        && !matches!(prev_core.phase, GamePhase::DrawExhausted { .. })
    {
        push(
            actor_id,
            "draw-exhausted",
            "Draw pile exhausted — leader must choose Sudden Death or Armageddon.".to_string(),
            None,
            None,
            None,
        );
    }
    if let GamePhase::GameOver { winner_ids, reason } = &next_core.phase
        && !matches!(prev_core.phase, GamePhase::GameOver { .. })
    {
        match reason {
            crate::types::GameOverReason::DeadlockTie => {
                push(
                    prev_core.active_player_index,
                    "deadlock-tie",
                    "Sealed-maze deadlock — game ends in a tie!".to_string(),
                    None,
                    None,
                    None,
                );
            }
            crate::types::GameOverReason::DrawExhausted => {
                push(
                    prev_core.active_player_index,
                    "draw-exhausted-draw",
                    "Draw pile, discard pile, and all hands are empty — game ends in a draw."
                        .to_string(),
                    None,
                    None,
                    None,
                );
            }
            crate::types::GameOverReason::TargetReached
            | crate::types::GameOverReason::SuddenDeathEnded => {
                let names: Vec<String> = winner_ids.iter().map(|&id| name_of(id)).collect();
                push(
                    winner_ids.first().copied().unwrap_or(actor_id),
                    "game-over",
                    format!("Game over — winner(s): {}.", names.join(", ")),
                    None,
                    None,
                    None,
                );
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_session_records_events_and_replays_deterministically() {
        let mut session = GameSession::new(
            "session-replay-smoke",
            vec!["Alice".to_string(), "Bob".to_string()],
            7,
            RulesetConfig::canonical(),
            None,
            HashMap::new(),
        )
        .expect("create session");

        for _ in 0..24 {
            if session.is_game_over() {
                break;
            }
            let legal = session.legal_actions(64);
            assert_ne!(legal, []);
            let _delta = session.apply(legal[0]).expect("apply legal action");
        }

        assert_ne!(session.events(), []);
        let replay = session.to_replay().expect("export replay");
        let replayed = GameSession::replay_from(
            &replay,
            Some(vec!["Alice".to_string(), "Bob".to_string()]),
            None,
        )
        .expect("replay session");

        assert_eq!(replayed.state().turn, session.state().turn);
        assert_eq!(replayed.state().phase, session.state().phase);
        assert_eq!(replayed.state().board, session.state().board);
        assert_eq!(replayed.events(), session.events());
    }
}
