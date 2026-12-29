#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

mod board_map;
pub mod engine;
pub mod graph;
pub mod hex;
#[cfg(test)]
mod proptest_invariants;
pub mod session;
mod state_copy;
pub mod types;

pub use session::{GameEvent, GameSession, TurnDelta, synthesize_turn_events};

pub use lablife_core::{
    CardId, DeckCard, DeckGenerationConfig, DeckSpec, EdgeIdx, GeneratedDeck, Portal, PowerId,
    RoleCandidate, TileLoop, TileType, allowed_tile_loops, card_tile_value, generate_deck,
    hash_seed, next_rng, shuffle_with_rng,
};
pub use types::{
    ActiveMoveContext, AfterMove, BoardMap, CardDef, ChaptersMode, CommandMode, ConnectivityMode,
    CreativityMode, DeadlockMode, DeckExhaustionMode, DevianceMode, EngineError, ExhaustionChoice,
    ExhaustionResume, ExplorerState, Facing, FaithMode, FreshHexMode, GameAction, GameOverReason,
    GamePhase, GameState, GameTelemetry, GoalSwapMode, HazardMoveMode, HexCoord, KnowHowMode,
    LuckMode, MarketMode, OverdriveMode, PendingPowerContext, PlacedCard, PlacementOverflowMode,
    PlayerId, PlayerState, PlaymatRimMode, Power, PowerChainMode, PowerSourceKey, PowerSpec,
    RulesetConfig, STEPS_PER_MOVE, SanctuaryMode, SideHustleMode, StealthScoring, TilePos,
    TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck, default_canonical_deck, resolve_deck_cards,
};
