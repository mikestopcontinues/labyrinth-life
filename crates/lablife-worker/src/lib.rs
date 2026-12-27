//! Zero-Burn, `wasm32`-ready Cloudflare Workers API core for Playtest (`/api/health`,
//! `/api/decks`, `/api/decks/:seed`, `/api/models/:id`, `/api/replays`, and Durable Object
//! `GameRoom` state).
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod error;
pub mod room;
pub mod router;
pub mod store;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use error::{WorkerError, WorkerResult};
pub use room::{GameRoomState, RoomEvent, RoomSnapshot};
pub use router::{WorkerRequest, WorkerResponse, handle_request};
pub use store::{
    DeckStore, InMemoryStore, ModelAsset, ModelStore, ReplayStore, StoredDeckSummary,
    StoredReplayRecord,
};
