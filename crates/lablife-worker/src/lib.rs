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
pub use room::{
    RoomActionRecord, RoomEvent, RoomMeta, RoomMutation, RoomSeat, RoomSnapshot, validate_room_id,
};
pub use router::{
    IMMUTABLE_CACHE_CONTROL, IfNoneMatch, MAX_REPLAY_BYTES, ModelManifestEntry, WorkerRequest,
    WorkerResponse, canonical_model_manifest, canonical_spec_hash, canonical_spec_hash_for_seed,
    deck_etag, evaluate_if_none_match, handle_request, list_canonical_models,
    list_canonical_models_json, replay_etag, resolve_canonical_model, resolve_canonical_model_json,
    validate_replay_payload,
};
pub use store::{
    DeckStore, InMemoryStore, ModelAsset, ModelStore, ReplayStore, StoredDeckSummary,
    StoredReplayRecord,
};
