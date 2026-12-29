//! Pure Sans-I/O Durable Object `GameRoom` metadata, rules authority (`lablife-rules`),
//! and append-only action transition logic.
//!
//! Room metadata (`room_meta`) is stored in a single small row ($O(1)$ read/write), while game
//! actions are appended one row per turn to `room_actions`. Every `SubmitAction` is validated
//! against `lablife-rules` (valid `GameAction`, seat connected, active turn order, legal move).

use crate::error::{WorkerError, WorkerResult};
use lablife_core::{
    MAX_REPLAY_TARGET_POINTS, MIN_REPLAY_TARGET_POINTS, RulesetConfig, RulesetSpec, Seed,
    parse_ruleset_value,
};
use lablife_rules::engine::{
    DEFAULT_TARGET_POINTS, apply_action, apply_action_mut, create_game, get_acting_player_index,
    get_legal_actions, team_id,
};
use lablife_rules::types::{EngineError, GameAction, GamePhase, GameState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum accepted room identifier length.
pub const MAX_ROOM_ID_LEN: usize = 64;
/// Maximum accepted player display name length (in Unicode scalar values).
pub const MAX_PLAYER_NAME_LEN: usize = 64;
/// Default room target score when omitted on room creation.
pub const DEFAULT_ROOM_TARGET_POINTS: i16 = DEFAULT_TARGET_POINTS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSeat {
    pub seat_index: u8,
    pub player_name: String,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSnapshot {
    pub room_id: String,
    pub seed: String,
    pub max_players: u8,
    pub target_points: i16,
    pub ruleset: RulesetSpec,
    pub seats: Vec<RoomSeat>,
    pub action_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomActionRecord {
    pub seq: u64,
    pub seat_index: u8,
    pub action_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RoomMutation {
    #[serde(rename_all = "camelCase")]
    SeatsUpdated {
        seats_json: String,
        snapshot: RoomSnapshot,
    },
    #[serde(rename_all = "camelCase")]
    ActionAppended {
        action: RoomActionRecord,
        snapshot: RoomSnapshot,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum RoomEvent {
    #[serde(rename_all = "camelCase")]
    Join { player_name: String },
    #[serde(rename_all = "camelCase")]
    Leave { seat_index: u8 },
    #[serde(rename_all = "camelCase")]
    Reconnect { seat_index: u8 },
    #[serde(rename_all = "camelCase")]
    SubmitAction { seat_index: u8, action: Value },
}

/// Validates a room identifier used to route to a deterministic Durable Object (`getByName`).
pub fn validate_room_id(room_id: &str) -> WorkerResult<&str> {
    let trimmed = room_id.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ROOM_ID_LEN {
        return Err(WorkerError::BadRequest(format!(
            "room_id must be 1..={MAX_ROOM_ID_LEN} ASCII characters"
        )));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(WorkerError::BadRequest(
            "room_id may only contain ASCII letters, digits, '-' and '_'".to_owned(),
        ));
    }
    Ok(trimmed)
}

/// Validates that `target_points` falls within the canonical game target bounds (`3..=200`).
pub fn validate_room_target_points(target_points: i16) -> WorkerResult<i16> {
    if !(MIN_REPLAY_TARGET_POINTS..=MAX_REPLAY_TARGET_POINTS).contains(&target_points) {
        return Err(WorkerError::BadRequest(format!(
            "target_points must be in {MIN_REPLAY_TARGET_POINTS}..={MAX_REPLAY_TARGET_POINTS}"
        )));
    }
    Ok(target_points)
}

/// Parses an optional JSON ruleset (accepting canonical nested `RulesetSpec` or Playtest flat
/// `WireRulesetConfig`), defaulting to the canonical ruleset when omitted.
pub fn parse_room_ruleset(raw: Option<Value>) -> WorkerResult<RulesetSpec> {
    match raw {
        Some(value) => parse_ruleset_value(value).map_err(Into::into),
        None => RulesetSpec::try_from_config(&RulesetConfig::canonical())
            .map_err(|e| WorkerError::BadRequest(e.to_string())),
    }
}

/// Returns the logical human seat (`0..max_players`) currently authorized to act in `state`,
/// mapping 4-explorer 2P Twin Explorers teams back to seats `0` and `1`.
#[must_use]
pub fn acting_seat_for_state(state: &GameState) -> Option<u8> {
    let actor = get_acting_player_index(state)?;
    Some(team_id(state, actor))
}

fn map_engine_error(err: EngineError) -> WorkerError {
    match err {
        EngineError::GameOver => WorkerError::Conflict("game is already over".to_owned()),
        EngineError::InvalidConfig(msg) => WorkerError::BadRequest(msg),
        EngineError::InvalidPhase(msg)
        | EngineError::InvalidAction(msg)
        | EngineError::IllegalPlacement(msg)
        | EngineError::IllegalTarget(msg) => {
            WorkerError::BadRequest(format!("illegal action: {msg}"))
        }
    }
}

/// Constant-size room metadata persisted in the single-row `room_meta` SQLite table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMeta {
    pub room_id: String,
    pub seed: Seed,
    pub max_players: u8,
    pub target_points: i16,
    pub ruleset: RulesetSpec,
    pub seats: Vec<RoomSeat>,
    pub action_seq: u64,
}

impl RoomMeta {
    pub fn new(room_id: &str, seed_raw: &str, max_players: u8) -> WorkerResult<Self> {
        let ruleset = parse_room_ruleset(None)?;
        Self::new_with_rules(
            room_id,
            seed_raw,
            max_players,
            DEFAULT_ROOM_TARGET_POINTS,
            ruleset,
        )
    }

    pub fn new_with_rules(
        room_id: &str,
        seed_raw: &str,
        max_players: u8,
        target_points: i16,
        ruleset: RulesetSpec,
    ) -> WorkerResult<Self> {
        let valid_room_id = validate_room_id(room_id)?;
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::BadRequest(
                "max_players must be in 2..=6".to_owned(),
            ));
        }
        let target_points = validate_room_target_points(target_points)?;
        let seed =
            Seed::new(seed_raw.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
        // Prove `(seed, max_players, target_points, ruleset)` builds a valid `lablife-rules` game.
        let _initial = create_game(
            seed.as_str(),
            usize::from(max_players),
            target_points,
            ruleset.to_config(),
            None,
        )
        .map_err(map_engine_error)?;
        Ok(Self {
            room_id: valid_room_id.to_owned(),
            seed,
            max_players,
            target_points,
            ruleset,
            seats: Vec::new(),
            action_seq: 0,
        })
    }

    pub fn from_row(
        room_id: &str,
        seed_raw: &str,
        max_players: u8,
        target_points: i16,
        ruleset_json: &str,
        seats_json: &str,
        action_seq: u64,
    ) -> WorkerResult<Self> {
        let valid_room_id = validate_room_id(room_id)?;
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::Storage(format!(
                "corrupt persisted max_players: {max_players}"
            )));
        }
        if !(MIN_REPLAY_TARGET_POINTS..=MAX_REPLAY_TARGET_POINTS).contains(&target_points) {
            return Err(WorkerError::Storage(format!(
                "corrupt persisted target_points: {target_points}"
            )));
        }
        let seed = Seed::new(seed_raw)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room seed: {e}")))?;
        let ruleset: RulesetSpec = serde_json::from_str(ruleset_json)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room ruleset: {e}")))?;
        let seats: Vec<RoomSeat> = serde_json::from_str(seats_json)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room seats: {e}")))?;
        Ok(Self {
            room_id: valid_room_id.to_owned(),
            seed,
            max_players,
            target_points,
            ruleset,
            seats,
            action_seq,
        })
    }

    pub fn ruleset_json(&self) -> WorkerResult<String> {
        Ok(serde_json::to_string(&self.ruleset)?)
    }

    pub fn seats_json(&self) -> WorkerResult<String> {
        Ok(serde_json::to_string(&self.seats)?)
    }

    /// Reconstructs the authoritative `GameState` from this room's seed, ruleset, and committed
    /// action history.
    pub fn build_game_state(&self, committed_actions: &[GameAction]) -> WorkerResult<GameState> {
        let mut state = create_game(
            self.seed.as_str(),
            usize::from(self.max_players),
            self.target_points,
            self.ruleset.to_config(),
            None,
        )
        .map_err(|e| WorkerError::Storage(format!("failed to hydrate room game state: {e}")))?;
        for (idx, &action) in committed_actions.iter().enumerate() {
            apply_action_mut(&mut state, action).map_err(|e| {
                WorkerError::Storage(format!(
                    "corrupt persisted action history at seq {}: {e}",
                    idx + 1
                ))
            })?;
        }
        Ok(state)
    }

    /// Applies one non-gameplay seat lifecycle event (`Join`, `Leave`, `Reconnect`) in $O(1)$.
    /// Rejects `SubmitAction`, which MUST pass through `lablife-rules` validation.
    pub fn apply_seat_event(&mut self, event: RoomEvent) -> WorkerResult<RoomMutation> {
        match event {
            RoomEvent::Join { player_name } => {
                let trimmed = player_name.trim();
                if trimmed.is_empty() {
                    return Err(WorkerError::BadRequest(
                        "player_name must not be empty".to_owned(),
                    ));
                }
                if trimmed.chars().count() > MAX_PLAYER_NAME_LEN {
                    return Err(WorkerError::BadRequest(format!(
                        "player_name must be at most {MAX_PLAYER_NAME_LEN} characters"
                    )));
                }
                if self.seats.iter().any(|s| s.player_name.trim() == trimmed) {
                    return Err(WorkerError::Conflict(format!(
                        "player '{trimmed}' has already joined this room"
                    )));
                }
                if self.seats.len() >= usize::from(self.max_players) {
                    return Err(WorkerError::Conflict("room is full".to_owned()));
                }
                let seat_index = u8::try_from(self.seats.len())
                    .map_err(|_| WorkerError::BadRequest("seat overflow".to_owned()))?;
                self.seats.push(RoomSeat {
                    seat_index,
                    player_name: trimmed.to_owned(),
                    connected: true,
                });
                Ok(RoomMutation::SeatsUpdated {
                    seats_json: self.seats_json()?,
                    snapshot: self.snapshot(),
                })
            }
            RoomEvent::Leave { seat_index } => {
                let seat = self
                    .seats
                    .iter_mut()
                    .find(|s| s.seat_index == seat_index)
                    .ok_or_else(|| WorkerError::NotFound(format!("seat {seat_index} not found")))?;
                seat.connected = false;
                Ok(RoomMutation::SeatsUpdated {
                    seats_json: self.seats_json()?,
                    snapshot: self.snapshot(),
                })
            }
            RoomEvent::Reconnect { seat_index } => {
                let seat = self
                    .seats
                    .iter_mut()
                    .find(|s| s.seat_index == seat_index)
                    .ok_or_else(|| WorkerError::NotFound(format!("seat {seat_index} not found")))?;
                seat.connected = true;
                Ok(RoomMutation::SeatsUpdated {
                    seats_json: self.seats_json()?,
                    snapshot: self.snapshot(),
                })
            }
            RoomEvent::SubmitAction { .. } => Err(WorkerError::BadRequest(
                "submit-action requires authoritative rules validation".to_owned(),
            )),
        }
    }

    /// Validates a `SubmitAction` against seat presence, connected status, turn order, and
    /// `lablife-rules` legality without mutating `state`, returning `(next_state, mutation)`.
    pub fn validate_submit_action(
        &mut self,
        state: &GameState,
        seat_index: u8,
        action: Value,
    ) -> WorkerResult<(GameState, RoomMutation)> {
        let seat = self
            .seats
            .iter()
            .find(|s| s.seat_index == seat_index)
            .ok_or_else(|| WorkerError::NotFound(format!("seat {seat_index} not found")))?;
        if !seat.connected {
            return Err(WorkerError::Conflict(format!(
                "seat {seat_index} is disconnected; reconnect before submitting actions"
            )));
        }

        let parsed: GameAction = serde_json::from_value(action)
            .map_err(|e| WorkerError::BadRequest(format!("invalid game action: {e}")))?;

        if matches!(state.phase, GamePhase::GameOver { .. }) {
            return Err(WorkerError::Conflict("game is already over".to_owned()));
        }
        let expected_seat = acting_seat_for_state(state)
            .ok_or_else(|| WorkerError::Conflict("game is already over".to_owned()))?;
        if expected_seat != seat_index {
            return Err(WorkerError::Conflict(format!(
                "not seat {seat_index}'s turn (expected seat {expected_seat})"
            )));
        }

        let next_state = apply_action(state, parsed).map_err(map_engine_error)?;
        let next_seq = self
            .action_seq
            .checked_add(1)
            .ok_or_else(|| WorkerError::Conflict("action sequence overflow".to_owned()))?;
        let action_json = serde_json::to_string(&parsed)?;
        self.action_seq = next_seq;
        let mutation = RoomMutation::ActionAppended {
            action: RoomActionRecord {
                seq: next_seq,
                seat_index,
                action_json,
            },
            snapshot: self.snapshot(),
        };
        Ok((next_state, mutation))
    }

    /// Applies any `RoomEvent` (seat lifecycle or rules-validated `SubmitAction`) against `state`.
    pub fn apply_with_state(
        &mut self,
        event: RoomEvent,
        state: &mut GameState,
    ) -> WorkerResult<RoomMutation> {
        match event {
            RoomEvent::SubmitAction { seat_index, action } => {
                let (next_state, mutation) =
                    self.validate_submit_action(state, seat_index, action)?;
                *state = next_state;
                Ok(mutation)
            }
            event @ (RoomEvent::Join { .. }
            | RoomEvent::Leave { .. }
            | RoomEvent::Reconnect { .. }) => self.apply_seat_event(event),
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> RoomSnapshot {
        RoomSnapshot {
            room_id: self.room_id.clone(),
            seed: self.seed.as_str().to_owned(),
            max_players: self.max_players,
            target_points: self.target_points,
            ruleset: self.ruleset.clone(),
            seats: self.seats.clone(),
            action_seq: self.action_seq,
        }
    }
}

/// Stateful incremental rules validator cached inside a live Durable Object isolate, hydrated
/// lazily from `(seed, max_players, target_points, ruleset, room_actions)` and committed only
/// after SQLite `transactionSync` succeeds.
#[derive(Debug, Clone)]
pub struct RoomGameValidator {
    state: GameState,
    action_seq: u64,
    staged: Option<(GameState, u64)>,
}

impl RoomGameValidator {
    pub fn new(
        seed_raw: &str,
        max_players: u8,
        target_points: i16,
        ruleset: &RulesetSpec,
        committed_actions: &[GameAction],
    ) -> WorkerResult<Self> {
        let mut state = create_game(
            seed_raw.trim(),
            usize::from(max_players),
            target_points,
            ruleset.to_config(),
            None,
        )
        .map_err(map_engine_error)?;
        for (idx, &action) in committed_actions.iter().enumerate() {
            apply_action_mut(&mut state, action).map_err(|e| {
                WorkerError::Storage(format!(
                    "corrupt persisted action history at seq {}: {e}",
                    idx + 1
                ))
            })?;
        }
        let action_seq = u64::try_from(committed_actions.len())
            .map_err(|_| WorkerError::Storage("action history length overflow".to_owned()))?;
        Ok(Self {
            state,
            action_seq,
            staged: None,
        })
    }

    #[must_use]
    pub const fn action_seq(&self) -> u64 {
        self.action_seq
    }

    #[must_use]
    pub fn acting_seat(&self) -> Option<u8> {
        acting_seat_for_state(&self.state)
    }

    #[must_use]
    pub fn legal_actions(&self, limit: usize) -> Vec<GameAction> {
        get_legal_actions(&self.state, limit)
    }

    /// Validates `SubmitAction` without committing in-memory state until `commit_staged()` is called.
    pub fn stage_submit_action(
        &mut self,
        meta: &mut RoomMeta,
        seat_index: u8,
        action: Value,
    ) -> WorkerResult<RoomMutation> {
        self.staged = None;
        if meta.action_seq != self.action_seq {
            return Err(WorkerError::Storage(format!(
                "validator sequence mismatch: validator={} vs room_meta={}",
                self.action_seq, meta.action_seq
            )));
        }
        let (next_state, mutation) =
            meta.validate_submit_action(&self.state, seat_index, action)?;
        self.staged = Some((next_state, meta.action_seq));
        Ok(mutation)
    }

    pub fn commit_staged(&mut self) {
        if let Some((next_state, next_seq)) = self.staged.take() {
            self.state = next_state;
            self.action_seq = next_seq;
        }
    }

    pub fn discard_staged(&mut self) {
        self.staged = None;
    }
}
