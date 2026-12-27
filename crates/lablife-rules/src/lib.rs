#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod engine;
pub mod graph;
pub mod hex;
#[cfg(test)]
mod proptest_invariants;
pub mod session;
pub mod types;

pub use session::{GameEvent, GameSession, TurnDelta, synthesize_turn_events};

pub use lablife_core::{
    allowed_tile_loops, card_tile_value, generate_deck, hash_seed, next_rng, shuffle_with_rng,
    CardId, DeckCard, DeckGenerationConfig, DeckSpec, EdgeIdx, GeneratedDeck, Portal, PowerId,
    RoleCandidate, TileLoop, TileType,
};
pub use types::{
    default_canonical_deck, resolve_deck_cards, ActiveMoveContext, AfterMove, BoardMap, CardDef,
    CommandMode, ConnectivityMode, DeadlockMode, DeckExhaustionMode, DevianceMode, EngineError,
    ExhaustionChoice, ExhaustionResume, ExplorerState, Facing, GameAction, GameOverReason,
    GamePhase, GameState, GameTelemetry, HazardMoveMode, HexCoord, KnowHowMode, LuckMode,
    OverdriveMode, PendingPowerContext, PlacedCard, PlacementOverflowMode, PlayerId, PlayerState,
    PlaymatRimMode, Power, PowerChainMode, PowerSourceKey, PowerSpec, RulesetConfig,
    SanctuaryMode, StealthScoring, TilePos, VoidBehavior, VoidOnEmptyDeck, STEPS_PER_MOVE,
};
