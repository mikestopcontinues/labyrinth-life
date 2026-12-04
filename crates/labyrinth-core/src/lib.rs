pub mod deck;
pub mod engine;
pub mod graph;
pub mod heuristic;
pub mod hex;
pub mod roles;
pub mod simulate;
pub mod types;

pub use deck::{
    DeckGenerationConfig, compute_power_value_delta, compute_power_value_totals,
    generate_canonical_deck, hash_seed, next_rng, tile_loop_value,
};
pub use engine::{
    DEFAULT_TARGET_POINTS, apply_action, apply_action_mut, create_game, get_acting_player_index,
    get_legal_actions, shares_power_with_goal, validate_invariants,
};
pub use heuristic::{
    AiDifficulty, choose_ai_action, evaluate_move_outlook, measure_safe_runway,
    prune_candidate_actions,
};
pub use roles::CANONICAL_ROLE_NAMES;
pub use simulate::{SimulationReport, run_heuristic_simulation, run_single_game_with_policy, run_simulation_with_policy};
pub use types::*;
