use anyhow::{Result, anyhow};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_core::{DeckGenerationConfig, DeckSpec, RoleCandidate, generate_deck};
use lablife_rules::types::{CardDef, Power, RulesetConfig, TurnOrderMode, resolve_deck_cards};
use std::sync::Arc;

#[derive(Clone)]
pub struct TrainingSample {
    pub state_feat: [f32; STATE_DIM],
    pub action_feats: Vec<[f32; ACTION_DIM]>,
    pub visit_policy: Vec<f32>,
    /// `1.0` for full playout-cap MCTS moves, `0.0` for fast playout-cap moves (value/aux only).
    pub policy_weight: f32,
    pub ego_value_target: [f32; MAX_PLAYERS],
    pub ego_rank_target: [f32; MAX_PLAYERS],
    pub ego_margin_target: [f32; MAX_PLAYERS],
    pub rem_turns_target: f32,
    pub player_count: usize,
}

#[derive(Debug, Clone)]
pub struct SelfPlayConfig {
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub max_steps_per_game: usize,
    pub temp_drop_turn: u32,
    pub canonical_prob: f64,
    pub rule_variant_prob: f64,
    pub league_prob: f64,
    pub use_gumbel: bool,
    pub gumbel_top_k: usize,
}

impl Default for SelfPlayConfig {
    fn default() -> Self {
        Self {
            games_per_round: 200,
            fast_sims: 24,
            full_sims: 200,
            full_prob: 0.35,
            max_steps_per_game: 2500,
            temp_drop_turn: 20,
            canonical_prob: 0.30,
            rule_variant_prob: 0.40,
            league_prob: 0.20,
            use_gumbel: true,
            gumbel_top_k: 16,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameSpec {
    pub seed: String,
    pub player_count: usize,
    pub target_points: i16,
    pub ruleset: RulesetConfig,
    /// Optional explicit subset of powers (`None` = all 16 canonical powers).
    pub power_subset: Option<Vec<Power>>,
}

pub struct SelfPlayStats {
    pub games: usize,
    pub completed: usize,
    pub samples: Vec<TrainingSample>,
    pub full_policy_samples: usize,
    pub avg_turns: f32,
    pub sd_rate: f32,
}

/// Builds a playable deck for any subset of canonical powers via `lablife-core`.
pub fn build_subset_deck(seed: &str, powers: &[Power]) -> Result<Arc<[CardDef]>> {
    let power_ids: Vec<String> = powers.iter().map(|p| p.id().to_string()).collect();
    let mut role_pool = Vec::with_capacity(power_ids.len() * (power_ids.len() - 1) / 2);
    for i in 0..power_ids.len() {
        for j in (i + 1)..power_ids.len() {
            role_pool.push(RoleCandidate {
                id: format!("sp-{i}-{j}"),
                powers: [power_ids[i].clone(), power_ids[j].clone()],
                name: format!("{}/{}", power_ids[i], power_ids[j]),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: seed.to_string(),
        powers: power_ids,
        role_pool,
        config: DeckGenerationConfig::default(),
    })
    .map_err(|e| anyhow!("subset deck generation failed for seed `{seed}`: {e}"))?;
    resolve_deck_cards(&deck).map_err(|e| anyhow!("subset deck power resolution failed: {e}"))
}

pub fn sample_generalist_game_spec(
    round: usize,
    game_idx: usize,
    _canonical_prob: f64,
    _rule_variant_prob: f64,
) -> GameSpec {
    crate::curriculum::sample_v12_game_spec(round, game_idx)
}

/// Canonical target-point schedule `T(N)` shared by both self-play training and `rules_lab/`
/// so every evaluated cell has direct zero-parity-gap training support.
pub fn rules_lab_target_points(
    player_count: usize,
    turn_order: TurnOrderMode,
    mismatch_points: i16,
    dead_end_penalty: i16,
    void_points: i16,
) -> i16 {
    let base: i16 = match player_count {
        2 => 14,
        3 => 13,
        4 => 12,
        5 => 11,
        _ => 9,
    };
    let turn_adj: i16 = match turn_order {
        TurnOrderMode::MoveThenPlay => -2,
        TurnOrderMode::PlayThenMove => 0,
        TurnOrderMode::ChoicePerTurn => 1,
    };
    let haz_adj: i16 = (if mismatch_points == 0 {
        2 // no mismatch tax (physical-only / dead-end-only base)
    } else if void_points < 0 {
        -1 // all-three (-1) or mismatch-void (-1 + 1 = 0)
    } else {
        0 // canonical (0) or mismatch-only (0 + 1 = +1)
    }) + i16::from(dead_end_penalty == 0);
    (base + turn_adj + haz_adj).clamp(7, 18)
}
