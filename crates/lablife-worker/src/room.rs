//! Pure Sans-I/O Durable Object `GameRoom` state scaffold for future WebSocket multiplayer
//! playtesting rooms (Phase 5+).

use crate::error::{WorkerError, WorkerResult};
use lablife_core::Seed;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    Join { player_name: String },
    Leave { seat_index: u8 },
    SubmitAction { seat_index: u8, action: Value },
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
    pub fn new(room_id: impl Into<String>, seed_raw: &str, max_players: u8) -> WorkerResult<Self> {
        if !(2..=6).contains(&max_players) {
            return Err(WorkerError::BadRequest(
                "max_players must be in 2..=6".to_owned(),
            ));
        }
        let seed = Seed::new(seed_raw).map_err(|e| WorkerError::BadRequest(e.to_string()))?;
        Ok(Self {
            room_id: room_id.into(),
            seed,
            max_players,
            seats: Vec::new(),
            actions: Vec::new(),
        })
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
                    return Err(WorkerError::BadRequest("room is full".to_owned()));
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
