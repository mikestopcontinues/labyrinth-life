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
    ALLOW_NEGATIVE_SCORES, BoardTopology, CardId, ChaptersMode, CharmMode, CommandMode,
    DEAD_END_PENALTY, DeckCard, DeckGenerationConfig, DeckSpec, DefenseSlot, EdgeIdx, FreshHexMode,
    GeneratedDeck, GoalSwapMode, HazardMoveMode, INITIAL_HAND_SIZE, LuckMode, MATCH_POINTS,
    MISMATCH_POINTS, PhilosophyMode, Portal, PowerId, RULESET_SCHEMA_VERSION, RoleCandidate,
    RulesetError, RulesetSpec, STEPS_PER_MOVE, SanctuaryScope, SideHustleMode, StealthMode,
    TileLoop, TileType, TurnOrderChoice, VOID_PENALTY, allowed_tile_loops, card_tile_value,
    generate_deck, hash_seed, next_rng, shuffle_with_rng,
};
pub use types::{
    ActiveMoveContext, AfterMove, BoardMap, CardDef, EngineError, ExplorerState, Facing,
    GameAction, GameOverReason, GamePhase, GameState, GameTelemetry, GoalPickResume,
    GoalSwapResume, HexCoord, PendingPowerContext, PlacedCard, PlayerId, PlayerState,
    PlaymatRimMode, PlaymatSpec, Power, PowerSourceKey, SanctuaryTarget, SideHustleChainState,
    TilePos, TurnResume, default_canonical_deck, resolve_deck_cards,
};
