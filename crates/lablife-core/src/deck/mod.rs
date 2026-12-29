pub mod loops;
pub mod pair;
pub mod types;

pub use loops::{LoopDef, allowed_tile_loops, card_tile_value, spin_tile_loop};
pub use pair::{
    DeckPairError, compute_deck_spec_hash, compute_power_value_delta, compute_power_value_totals,
    compute_spec_hash, generate_deck, normalize_role_display_name,
};
pub use types::{
    DeckCard, DeckGenerationConfig, DeckSpec, GeneratedDeck, Portal, RoleCandidate, TileLoop,
    TileType, canonical_pair,
};
