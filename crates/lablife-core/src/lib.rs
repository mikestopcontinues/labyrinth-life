#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

//! Zero-I/O canonical domain specification crate shared across the entire Labyrinth Life
//! workspace (rules engine, AI, WASM, codegen, CLI, and future web workers):
//! - Branded IDs, hex coordinates, and explorer primitives (`id`)
//! - Single canonical PRNGs & FNV-1a hashers (`rng`)
//! - Generic value-balanced deck builder (`deck`, absorbed from `lablife-core`)
//! - Canonical 16-power catalog & `CardDef` (`power`)
//! - Nested algebraic `RulesetSpec` + flat runtime `RulesetConfig` (`ruleset`)
//! - Closed `AxisId`, `AxisCatalog`, and deterministic `AxisAssignment` (`axes`)
//! - First-class schema-versioned `GameReplay` (`replay`)
//! - Canonical OKLCH/hex/icon `ThemeCatalog` & `tokens.css` emitter (`theme`)
//! - Analytical `Card_N` geometry & static SVG path emitter (`card_geometry`)
//! - Typed `ModelManifest` schema & JSON/TOML loaders for `data/models/manifest.toml` (`manifest`)

pub mod axes;
pub mod card_geometry;
pub mod deck;
pub mod id;
pub mod manifest;
pub mod power;
pub mod replay;
pub mod rng;
pub mod ruleset;
pub mod theme;

pub use axes::{
    apply_axis_value, canonical_axis_catalog, AxisAssignment, AxisCatalog, AxisGroup,
    AxisGroupMeta, AxisId, AxisOptionSpec, AxisSpec,
};
pub use card_geometry::{
    build_static_card_geometry, compute_card_n_layout_metrics, CardNLayoutMetrics, CardPoint,
    StaticCardGeometry, CARD_DEFAULT_INNER_RADIUS, CARD_DEFAULT_OUTER_RADIUS, CARD_INNER_R,
    CARD_OUTER_R,
};
pub use deck::{
    allowed_tile_loops, canonical_pair, card_tile_value, compute_power_value_delta,
    compute_power_value_totals, compute_spec_hash, generate_deck, normalize_role_display_name,
    spin_tile_loop, DeckCard, DeckGenerationConfig, DeckSpec, GeneratedDeck, LoopDef, Portal,
    RoleCandidate, TileLoop, TileType,
};
pub use id::{
    CardId, ConfigKey, EdgeIdx, EncoderHash, ExplorerState, Facing, HexCoord, ModelId, PlayerId,
    PowerId, Seed, SpecHash, TilePos, INFINITE_PLAYMAT_RADIUS, MAX_SEED_LEN,
};
pub use manifest::{ManifestError, ModelEntry, ModelManifest, ModelPillar, ModelStatus};
pub use power::{default_canonical_deck, resolve_deck_cards, CardDef, Power, PowerSpec};
pub use replay::{
    canonicalize_replay_bytes, canonicalize_replay_json, CanonicalizedReplay, GameReplay,
    ReplayError, ReplayValidationError, MAX_REPLAY_BYTES, MAX_REPLAY_TARGET_POINTS,
    MIN_REPLAY_TARGET_POINTS,
};
pub use rng::{
    fnv1a_32, fnv1a_64_bytes, fnv1a_64_mix, hash_seed, hash_seed_64, next_rng, shuffle_in_place,
    shuffle_with_rng, Mulberry32, SplitMix64, FNV1A_64_OFFSET, FNV1A_64_PRIME,
};
pub use ruleset::{
    AvatarAbility, AvatarRules, BoardModifyScope, BoardTopology, ChaptersMode, CommandMode,
    ConnectivityMode, CreativityMode, DeadlockMode, DeckExhaustionMode, DeckRules, DefenseSlot,
    DevianceMode, FaithMode, FreshHexMode, GoalSwapMode, HazardMoveMode, HazardRules,
    KnowHowAction, KnowHowMode, LuckMode, LuckRule, MarketMode, OverdriveMode,
    PlacementOverflowMode, PlaymatRimMode, PlaymatSpec, PowerChainMode, PowerRules, RulesetConfig,
    RulesetError, RulesetSpec, SanctuaryMode, ScoringRules, SideHustleMode, StealthScoring,
    TurnOrderChoice, TurnOrderMode, TurnRules, TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck,
    WireRulesetConfig, RULESET_SCHEMA_VERSION, STEPS_PER_MOVE,
};
pub use theme::{
    canonical_theme_catalog, corridors_for_key, generate_tokens_css, power_theme_meta,
    PowerThemeMeta, PowerTone, ThemeCatalog, CANONICAL_CORRIDOR_HEX, CANONICAL_CORRIDOR_OKLCH,
    CANONICAL_INK_HEX, CANONICAL_SEAT_COLORS, EIGHT_SHOWCASE_PAIRS, HUE_PAIRED_ORDER,
};
