//! Zero-Burn, `wasm32`-ready Cloudflare Workers API core for Playtest (`/api/health`,
//! `/api/decks`, `/api/decks/:seed`, `/api/models`, `/api/models/:id`, `/api/replays`, and
//! Durable Object `GameRoom` state).
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod error;
pub mod room;
pub mod router;
pub mod store;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use error::{WorkerError, WorkerResult};
pub use room::{GameRoomState, RoomEvent, RoomSeat, RoomSnapshot, validate_room_id};
pub use router::{
    MAX_REPLAY_BYTES, ModelManifestEntry, WorkerRequest, WorkerResponse, canonical_model_manifest,
    handle_request, list_canonical_models, resolve_canonical_model, validate_replay_payload,
};
pub use store::{
    DeckStore, InMemoryStore, ModelAsset, ModelStore, ReplayStore, StoredDeckSummary,
    StoredReplayRecord,
};
