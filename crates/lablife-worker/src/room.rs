//! Pure Sans-I/O Durable Object `GameRoom` metadata and append-only action transition logic.
//!
//! Room metadata (`room_meta`) is stored in a single small row ($O(1)$ read/write), while game
//! actions are appended one row per turn to `room_actions` without re-reading or re-serializing
//! prior turns.

use crate::error::{WorkerError, WorkerResult};
use lablife_core::Seed;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum accepted room identifier length.
pub const MAX_ROOM_ID_LEN: usize = 64;
/// Maximum accepted player display name length (in Unicode scalar values).
pub const MAX_PLAYER_NAME_LEN: usize = 64;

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

/// Constant-size room metadata persisted in the single-row `room_meta` SQLite table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMeta {
    pub room_id: String,
    pub seed: Seed,
    pub max_players: u8,
    pub seats: Vec<RoomSeat>,
    pub action_seq: u64,
}

impl RoomMeta {
    pub fn new(room_id: &str, seed_raw: &str, max_players: u8) -> WorkerResult<Self> {
        let valid_room_id = validate_room_id(room_id)?;
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::BadRequest(
                "max_players must be in 2..=6".to_owned(),
            ));
        }
        let seed =
            Seed::new(seed_raw.trim()).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
        Ok(Self {
            room_id: valid_room_id.to_owned(),
            seed,
            max_players,
            seats: Vec::new(),
            action_seq: 0,
        })
    }

    pub fn from_row(
        room_id: &str,
        seed_raw: &str,
        max_players: u8,
        seats_json: &str,
        action_seq: u64,
    ) -> WorkerResult<Self> {
        let valid_room_id = validate_room_id(room_id)?;
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::Storage(format!(
                "corrupt persisted max_players: {max_players}"
            )));
        }
        let seed = Seed::new(seed_raw)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room seed: {e}")))?;
        let seats: Vec<RoomSeat> = serde_json::from_str(seats_json)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room seats: {e}")))?;
        Ok(Self {
            room_id: valid_room_id.to_owned(),
            seed,
            max_players,
            seats,
            action_seq,
        })
    }

    pub fn seats_json(&self) -> WorkerResult<String> {
        Ok(serde_json::to_string(&self.seats)?)
    }

    /// Applies one `RoomEvent` in $O(1)$ without loading or re-serializing historical actions.
    pub fn apply(&mut self, event: RoomEvent) -> WorkerResult<RoomMutation> {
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
            RoomEvent::SubmitAction { seat_index, action } => {
                if !self.seats.iter().any(|s| s.seat_index == seat_index) {
                    return Err(WorkerError::NotFound(format!(
                        "seat {seat_index} not found"
                    )));
                }
                let next_seq = self
                    .action_seq
                    .checked_add(1)
                    .ok_or_else(|| WorkerError::Conflict("action sequence overflow".to_owned()))?;
                let action_json = serde_json::to_string(&action)?;
                self.action_seq = next_seq;
                Ok(RoomMutation::ActionAppended {
                    action: RoomActionRecord {
                        seq: next_seq,
                        seat_index,
                        action_json,
                    },
                    snapshot: self.snapshot(),
                })
            }
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> RoomSnapshot {
        RoomSnapshot {
            room_id: self.room_id.clone(),
            seed: self.seed.as_str().to_owned(),
            max_players: self.max_players,
            seats: self.seats.clone(),
            action_seq: self.action_seq,
        }
    }
}
