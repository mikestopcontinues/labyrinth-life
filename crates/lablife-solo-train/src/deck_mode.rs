//! Shared solo deck-generation strategy (`canonical` vs. `per-seed`) and parallel paired-CRN
//! policy JSD / deal-card helpers used by both `bayes-explore` and `confirm`.

use crate::rng_seed::{SoloRngPurpose, derive_solo_action_seed};
use anyhow::Result;
use clap::ValueEnum;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    MAX_SOLO_TRUNK_BATCH, SoloAgentConfig, SoloAgentTier, SoloEvalSummary, SoloFastNet,
    SoloFastWorkspace, SoloGameResult, SoloGumbelConfig, encode_solo_rule_features,
    measure_paired_crn_policy_jsd_seed, measure_paired_crn_policy_jsd_seed_with_net,
    play_solo_game, play_solo_games_with_net_batched, reduce_jsd_samples, summarize_results,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Deck generation strategy for solo evaluation and confirmation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoloDeckMode {
    /// Fixed `solo-canonical-v1` deck matching research waves for controlled replication.
    Canonical,
    /// Per-seed deck matching Playtest's `presets.rs` distribution for transfer verification.
    PerSeed,
}

impl SoloDeckMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Canonical => "canonical",
            Self::PerSeed => "per-seed",
        }
    }
}

/// Pre-builds the shared `solo-canonical-v1` deck for `Canonical` mode, or returns `None` for
/// `PerSeed` mode so every deal generates its own deck deterministically from `deal_seed`.
pub fn build_canonical_cards(deck_mode: SoloDeckMode) -> Result<Option<Arc<[CardDef]>>> {
    match deck_mode {
        SoloDeckMode::Canonical => Ok(Some(
            default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
                .map_err(|e| anyhow::anyhow!("canonical deck error: {e}"))?
                .0,
        )),
        SoloDeckMode::PerSeed => Ok(None),
    }
}

/// Resolves the exact deck for `deal_seed`, cloning the shared canonical deck when present or
/// generating the Playtest-matching per-seed deck otherwise.
pub fn cards_for_deal(
    canonical_cards: Option<&Arc<[CardDef]>>,
    deal_seed: &str,
) -> Result<Arc<[CardDef]>> {
    if let Some(c) = canonical_cards {
        Ok(Arc::clone(c))
    } else {
        Ok(
            default_canonical_deck(deal_seed, DeckGenerationConfig::default())
                .map_err(|e| anyhow::anyhow!("per-seed deck `{deal_seed}`: {e}"))?
                .0,
        )
    }
}

/// Evaluates heuristic solo games across seed indices `start_idx..end_idx` in parallel for
/// either canonical or per-seed decks, preserving exact seed order for paired variance math.
pub fn eval_tier_range_for_deck_mode(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    tier: SoloAgentTier,
    start_idx: u32,
    end_idx: u32,
    seed_prefix: &str,
) -> Result<(SoloEvalSummary, Vec<SoloGameResult>)> {
    if start_idx >= end_idx {
        anyhow::bail!(
            "empty heuristic eval seed range {start_idx}..{end_idx} on {}",
            cfg.label
        );
    }
    let agent = SoloAgentConfig::for_tier(tier);
    let results: Result<Vec<_>, _> = (start_idx..end_idx)
        .into_par_iter()
        .map(|i| {
            let deal_seed = format!("{seed_prefix}:{i}");
            let cards = cards_for_deal(canonical_cards, &deal_seed)?;
            let act_seed =
                derive_solo_action_seed(seed_prefix, i, SoloRngPurpose::GameAction, tier.as_str());
            play_solo_game(&deal_seed, cfg.clone(), cards, agent, act_seed)
                .map_err(|e| anyhow::anyhow!("eval error on {}: {e}", cfg.label))
        })
        .collect();
    let results = results?;
    let summary = summarize_results(cfg, tier, &results);
    Ok((summary, results))
}

/// Evaluates `n_games` heuristic solo games in parallel for either canonical or per-seed decks,
/// preserving exact seed index order `0..n_games` for paired variance calculations.
pub fn eval_tier_raw_for_deck_mode(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    tier: SoloAgentTier,
    n_games: u32,
    seed_prefix: &str,
) -> Result<(SoloEvalSummary, Vec<SoloGameResult>)> {
    eval_tier_range_for_deck_mode(cfg, canonical_cards, tier, 0, n_games, seed_prefix)
}

/// Evaluates neural `SoloFastNet` solo games across seed indices `start_idx..end_idx` in
/// parallel for canonical (trunk-batched) or per-seed decks, preserving exact seed order.
#[allow(clippy::too_many_arguments)]
pub fn eval_net_tier_range_for_deck_mode(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: &SoloFastNet,
    tier: SoloAgentTier,
    search_cfg: SoloGumbelConfig,
    start_idx: u32,
    end_idx: u32,
    seed_prefix: &str,
) -> Result<(SoloEvalSummary, Vec<SoloGameResult>)> {
    if start_idx >= end_idx {
        anyhow::bail!(
            "empty neural eval seed range {start_idx}..{end_idx} on {}",
            cfg.label
        );
    }
    let n_games = end_idx - start_idx;
    let results = if let Some(cards) = canonical_cards {
        let jobs: Vec<(String, u64)> = (start_idx..end_idx)
            .map(|i| {
                let seed = format!("{seed_prefix}:{i}");
                let act_seed = derive_solo_action_seed(
                    seed_prefix,
                    i,
                    SoloRngPurpose::NeuralEval,
                    tier.as_str(),
                );
                (seed, act_seed)
            })
            .collect();
        let chunk_sz = (n_games as usize)
            .div_ceil(rayon::current_num_threads().max(1))
            .clamp(1, MAX_SOLO_TRUNK_BATCH);
        let nested: Result<Vec<Vec<_>>, _> = jobs
            .chunks(chunk_sz)
            .collect::<Vec<_>>()
            .into_par_iter()
            .map(|chunk| play_solo_games_with_net_batched(chunk, cfg, cards, net, search_cfg))
            .collect();
        nested
            .map_err(|e| anyhow::anyhow!("nn eval error on {}: {e}", cfg.label))?
            .into_iter()
            .flatten()
            .collect()
    } else {
        let nested: Result<Vec<_>, _> = (start_idx..end_idx)
            .into_par_iter()
            .map(|i| {
                let deal_seed = format!("{seed_prefix}:{i}");
                let cards = cards_for_deal(None, &deal_seed)?;
                let act_seed = derive_solo_action_seed(
                    seed_prefix,
                    i,
                    SoloRngPurpose::NeuralEval,
                    tier.as_str(),
                );
                play_solo_games_with_net_batched(
                    &[(deal_seed, act_seed)],
                    cfg,
                    &cards,
                    net,
                    search_cfg,
                )
                .map_err(|e| anyhow::anyhow!("nn per-seed eval error on {}: {e}", cfg.label))?
                .into_iter()
                .next()
                .ok_or_else(|| anyhow::anyhow!("empty nn per-seed result on {}", cfg.label))
            })
            .collect();
        nested?
    };
    let summary = summarize_results(cfg, tier, &results);
    Ok((summary, results))
}

/// Evaluates `n_games` neural `SoloFastNet` solo games in parallel for canonical (trunk-batched)
/// or per-seed decks, preserving exact seed index order `0..n_games`.
pub fn eval_net_tier_raw_for_deck_mode(
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: &SoloFastNet,
    tier: SoloAgentTier,
    search_cfg: SoloGumbelConfig,
    n_games: u32,
    seed_prefix: &str,
) -> Result<(SoloEvalSummary, Vec<SoloGameResult>)> {
    eval_net_tier_range_for_deck_mode(
        cfg,
        canonical_cards,
        net,
        tier,
        search_cfg,
        0,
        n_games,
        seed_prefix,
    )
}

/// Measures parallel paired-CRN heuristic `PlayCard` policy JSD over `start_idx..end_idx`,
/// returning `(jsd_sum, sample_count)` for deterministic merging across ranges.
pub fn measure_paired_crn_jsd_range_for_deck_mode(
    base: &SoloConfig,
    ablated: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    start_idx: u32,
    end_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32)> {
    if start_idx >= end_idx {
        return Ok((0.0, 0));
    }
    let ablated_arc = Arc::new(ablated.clone());
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let per_seed: Result<Vec<(f32, u32)>, _> = (start_idx..end_idx)
        .into_par_iter()
        .map(|i| {
            let deal_seed = format!("{seed_prefix}:{i}");
            let cards = cards_for_deal(canonical_cards, &deal_seed)?;
            measure_paired_crn_policy_jsd_seed(base, &ablated_arc, &cards, agent, i, seed_prefix)
                .map_err(|e| anyhow::anyhow!("paired JSD seed {i}: {e}"))
        })
        .collect();
    let samples = per_seed?;
    let mut sum = 0.0f32;
    let mut count = 0u32;
    for (s, n) in samples {
        sum += s;
        count += n;
    }
    Ok((sum, count))
}

/// Measures parallel paired-CRN heuristic `PlayCard` policy JSD using either a shared canonical
/// deck or per-seed decks matching `deal_seed = "{seed_prefix}:{i}"`.
pub fn measure_paired_crn_jsd_for_deck_mode(
    base: &SoloConfig,
    ablated: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    jsd_seeds: u32,
    seed_prefix: &str,
) -> Result<f32> {
    let (sum, count) = measure_paired_crn_jsd_range_for_deck_mode(
        base,
        ablated,
        canonical_cards,
        0,
        jsd_seeds,
        seed_prefix,
    )?;
    Ok(reduce_jsd_samples(&[(sum, count)]))
}

/// Measures parallel paired-CRN neural `PlayCard` policy JSD over `start_idx..end_idx`,
/// returning `(jsd_sum, sample_count)` for deterministic merging across ranges.
#[allow(clippy::too_many_arguments)]
pub fn measure_paired_crn_jsd_range_with_net_for_deck_mode(
    base: &SoloConfig,
    ablated: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    start_idx: u32,
    end_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32)> {
    if start_idx >= end_idx {
        return Ok((0.0, 0));
    }
    let base_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(base));
    let abl_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(ablated));
    let ablated_arc = Arc::new(ablated.clone());
    let per_seed: Result<Vec<(f32, u32)>, _> = (start_idx..end_idx)
        .into_par_iter()
        .map_init(SoloFastWorkspace::new, |ws, i| {
            let deal_seed = format!("{seed_prefix}:{i}");
            let cards = cards_for_deal(canonical_cards, &deal_seed)?;
            measure_paired_crn_policy_jsd_seed_with_net(
                base,
                &ablated_arc,
                &cards,
                net,
                &base_rule_cache,
                &abl_rule_cache,
                ws,
                search_cfg,
                i,
                seed_prefix,
            )
            .map_err(|e| anyhow::anyhow!("nn paired JSD seed {i}: {e}"))
        })
        .collect();
    let samples = per_seed?;
    let mut sum = 0.0f32;
    let mut count = 0u32;
    for (s, n) in samples {
        sum += s;
        count += n;
    }
    Ok((sum, count))
}

/// Measures parallel paired-CRN neural `PlayCard` policy JSD using either a shared canonical deck
/// or per-seed decks matching `deal_seed = "{seed_prefix}:{i}"`.
pub fn measure_paired_crn_jsd_with_net_for_deck_mode(
    base: &SoloConfig,
    ablated: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    jsd_seeds: u32,
    seed_prefix: &str,
) -> Result<f32> {
    let (sum, count) = measure_paired_crn_jsd_range_with_net_for_deck_mode(
        base,
        ablated,
        canonical_cards,
        net,
        search_cfg,
        0,
        jsd_seeds,
        seed_prefix,
    )?;
    Ok(reduce_jsd_samples(&[(sum, count)]))
}
