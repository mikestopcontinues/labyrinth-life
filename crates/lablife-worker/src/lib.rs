//! Zero-Burn, `wasm32`-ready Cloudflare Workers API core for Playtest (`/api/health`,
//! `/api/decks`, `/api/decks/:seed`, `/api/models`, `/api/models/:id`, `/api/replays`, and
//! Durable Object `GameRoom` state).
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod error;
pub mod replay;
pub mod room;
pub mod router;
pub mod store;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use error::{WorkerError, WorkerResult};
pub use replay::{
    SOLO_REPLAY_ID_PREFIX, ValidatedReplay, ValidatedReplaySummary, validate_replay_bytes,
};
pub use room::{
    DEFAULT_ROOM_TARGET_POINTS, MAX_PLAYER_NAME_LEN, MAX_ROOM_ID_LEN, RoomActionRecord, RoomEvent,
    RoomGameValidator, RoomMeta, RoomMutation, RoomSeat, RoomSnapshot, acting_seat_for_state,
    parse_room_ruleset, validate_room_id, validate_room_target_points,
};
pub use router::{
    IMMUTABLE_CACHE_CONTROL, IfNoneMatch, MAX_REPLAY_BYTES, ModelManifestEntry,
    REVALIDATE_CACHE_CONTROL, WorkerRequest, WorkerResponse, canonical_deck_etag_for_seed,
    canonical_model_manifest, canonical_spec_hash, canonical_spec_hash_for_seed, deck_etag,
    evaluate_if_none_match, handle_request, is_immutable_model_id, list_canonical_models,
    list_canonical_models_json, replay_etag, resolve_canonical_model, resolve_canonical_model_json,
    validate_replay_payload,
};
pub use store::{
    DeckStore, InMemoryStore, ModelAsset, ModelStore, ReplayStore, StoredDeckSummary,
    StoredReplayRecord,
};
