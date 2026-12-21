#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod loops;
pub mod pair;
pub mod rng;
pub mod types;

pub use loops::{allowed_tile_loops, card_tile_value, LoopDef};
pub use pair::{
    compute_power_value_delta, compute_power_value_totals, compute_spec_hash, generate_deck,
    normalize_role_display_name,
};
pub use rng::{hash_seed, hash_seed_64, next_rng, shuffle_in_place, shuffle_with_rng};
pub use types::{
    canonical_pair, CardId, DeckCard, DeckGenerationConfig, DeckSpec, EdgeIdx, GeneratedDeck,
    Portal, PowerId, RoleCandidate, TileLoop, TileType,
};
