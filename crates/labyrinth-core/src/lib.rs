pub mod deck;
pub mod engine;
pub mod graph;
pub mod heuristic;
pub mod hex;
pub mod types;

pub use deck::{DeckGenerationConfig, generate_canonical_deck, hash_seed, next_rng};
pub use engine::{
    DEFAULT_TARGET_POINTS, apply_action, apply_action_mut, create_game, get_acting_player_index,
    get_legal_actions, shares_power_with_goal, validate_invariants,
};
pub use heuristic::{AiDifficulty, choose_ai_action, evaluate_move_outlook, measure_safe_runway, prune_candidate_actions};
pub use types::*;
