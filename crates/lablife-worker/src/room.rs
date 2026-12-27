//! Pure Sans-I/O Durable Object `GameRoom` state persisted in SQLite storage and replicated
//! over hibernatable `WebSockets`.

use crate::error::{WorkerError, WorkerResult};
use lablife_core::Seed;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum accepted room identifier length.
pub const MAX_ROOM_ID_LEN: usize = 64;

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

/// Pure deterministic room state persisted by a Cloudflare Durable Object (`GameRoom`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRoomState {
    pub room_id: String,
    pub seed: Seed,
    pub max_players: u8,
    pub seats: Vec<RoomSeat>,
    pub actions: Vec<(u8, Value)>,
}

impl GameRoomState {
    pub fn new(room_id: &str, seed_raw: &str, max_players: u8) -> WorkerResult<Self> {
        let valid_room_id = validate_room_id(room_id)?;
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::BadRequest(
                "max_players must be in 2..=6".to_owned(),
            ));
        }
        let seed = Seed::new(seed_raw).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
        Ok(Self {
            room_id: valid_room_id.to_owned(),
            seed,
            max_players,
            seats: Vec::new(),
            actions: Vec::new(),
        })
    }

    pub fn from_json(raw: &str) -> WorkerResult<Self> {
        serde_json::from_str(raw)
            .map_err(|e| WorkerError::Storage(format!("corrupt persisted room state: {e}")))
    }

    pub fn to_json(&self) -> WorkerResult<String> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn apply(&mut self, event: RoomEvent) -> WorkerResult<RoomSnapshot> {
        match event {
            RoomEvent::Join { player_name } => {
                let trimmed = player_name.trim();
                if trimmed.is_empty() {
                    return Err(WorkerError::BadRequest(
                        "player_name must not be empty".to_owned(),
                    ));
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
            }
            RoomEvent::Leave { seat_index } => {
                let seat = self
                    .seats
                    .iter_mut()
                    .find(|s| s.seat_index == seat_index)
                    .ok_or_else(|| WorkerError::NotFound(format!("seat {seat_index} not found")))?;
                seat.connected = false;
            }
            RoomEvent::Reconnect { seat_index } => {
                let seat = self
                    .seats
                    .iter_mut()
                    .find(|s| s.seat_index == seat_index)
                    .ok_or_else(|| WorkerError::NotFound(format!("seat {seat_index} not found")))?;
                seat.connected = true;
            }
            RoomEvent::SubmitAction { seat_index, action } => {
                if !self.seats.iter().any(|s| s.seat_index == seat_index) {
                    return Err(WorkerError::NotFound(format!("seat {seat_index} not found")));
                }
                self.actions.push((seat_index, action));
            }
        }
        Ok(self.snapshot())
    }

    #[must_use]
    pub fn snapshot(&self) -> RoomSnapshot {
        RoomSnapshot {
            room_id: self.room_id.clone(),
            seed: self.seed.as_str().to_owned(),
            max_players: self.max_players,
            seats: self.seats.clone(),
            action_seq: self.actions.len() as u64,
        }
    }
}
