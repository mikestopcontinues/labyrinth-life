use crate::agents::{
    choose_action_with_policy, choose_action_with_q_policy, SoloAgentConfig, SoloAgentTier,
};
use crate::encoder::encode_solo_rule_features;
use crate::fast_net::{SoloFastNet, SoloFastWorkspace, SoloRuleCache};
use crate::gumbel::{run_solo_gumbel_mcts_with_cache, SoloGumbelConfig};
use lablife_rules::types::CardDef;
use lablife_solo::config::{SoloArchetypeConfig, SoloConfig};
use lablife_solo::engine::{apply_action_mut, create_solo_game};
use lablife_solo::types::{ArchetypeState, SoloAction, SoloPhase, SoloState, SplitMix64};
use std::sync::Arc;

const JSD_SAMPLE_TURNS: [u32; 4] = [2, 6, 10, 14];

/// Deterministic seed-order reduction of per-seed `(jsd_sum, sample_count)` pairs into mean JSD.
#[inline]
pub fn reduce_jsd_samples(per_seed: &[(f32, u32)]) -> f32 {
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;
    for &(s, n) in per_seed {
        jsd_sum += s;
        samples += n;
    }
    if samples > 0 {
        jsd_sum / samples as f32
    } else {
        0.0
    }
}

/// Cleans up mid-game counterfactual state when `s_cf.config` disables erosion or a face-up
/// Persona card (`#no-taste`, `#no-mentor`, `#no-obsession`, `#no-stalker`), preserving strict
/// 120-card conservation by returning the removed Persona card to `unseen_reserve`.
fn sanitize_counterfactual_state(s_cf: &mut SoloState, ablated: &SoloConfig) {
    if ablated.common.erosion == lablife_solo::config::ErosionRule::None {
        s_cf.primary_triggered_hex = None;
        s_cf.pending_collapse_coords.clear();
        if let ArchetypeState::OtherYou(oy) = &mut s_cf.mode {
            oy.partner_triggered_hex = None;
        }
    }
    if !ablated.archetype.has_persona() {
        let removed = match &mut s_cf.mode {
            ArchetypeState::PatronTour(pt) => pt.taste_persona.take(),
            ArchetypeState::OtherYou(oy) => oy.mentor_persona.take(),
            ArchetypeState::UsurpersWake(uw) => uw.usurper_persona.take(),
            ArchetypeState::ShadowHunt(sh) => sh.stalker_persona.take(),
        };
        if let Some(cid) = removed {
            let mut v = s_cf.unseen_reserve.to_vec();
            v.push(cid);
            s_cf.unseen_reserve = Arc::from(v);
        }
    }
}

/// Single-seed paired CRN counterfactual `PlayCard` policy JSD using `SoloFastNet` + Gumbel-16
/// MCTS on mid-game Turns `2, 6, 10, 14`, returning `(jsd_sum, sample_count)` for exact
/// deterministic reduction across parallel or sequential seed loops.
#[allow(clippy::too_many_arguments)]
pub fn measure_paired_crn_policy_jsd_seed_with_net(
    base: &SoloConfig,
    ablated: &Arc<SoloConfig>,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    base_rule_cache: &SoloRuleCache,
    abl_rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    search_cfg: SoloGumbelConfig,
    seed_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32), String> {
    let advance_cfg = SoloGumbelConfig::eval_az(24);
    let seed = format!("{seed_prefix}:{seed_idx}");
    let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
    let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(seed_idx) * 131));
    let mut sampled_play_turn = 0u32;
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for step in 0..320u32 {
        if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
            break;
        }
        let want_play = JSD_SAMPLE_TURNS.contains(&s_base.turn)
            && matches!(s_base.phase, SoloPhase::PlayCard { .. })
            && sampled_play_turn != s_base.turn;

        if want_play {
            sampled_play_turn = s_base.turn;
            let mut s_cf = s_base.clone();
            s_cf.config = ablated.clone();
            sanitize_counterfactual_state(&mut s_cf, ablated);
            let crn_seed = 0x1337_u64
                .wrapping_add(u64::from(seed_idx) * 97)
                .wrapping_add(u64::from(step) * 31);
            let mut paired_cfg = search_cfg;
            paired_cfg.crn_base_seed = Some(crn_seed);
            let mut rng_b = SplitMix64::new(crn_seed);
            let mut rng_a = SplitMix64::new(crn_seed);
            let out_b = run_solo_gumbel_mcts_with_cache(
                &s_base,
                net,
                base_rule_cache,
                ws,
                paired_cfg,
                &mut rng_b,
            );
            let out_a = run_solo_gumbel_mcts_with_cache(
                &s_cf,
                net,
                abl_rule_cache,
                ws,
                paired_cfg,
                &mut rng_a,
            );
            if !out_b.is_forced || !out_a.is_forced {
                jsd_sum += compute_policy_jsd(&out_b.improved_policy, &out_a.improved_policy);
                samples += 1;
            }
            apply_action_mut(&mut s_base, out_b.action)?;
        } else {
            let out = run_solo_gumbel_mcts_with_cache(
                &s_base,
                net,
                base_rule_cache,
                ws,
                advance_cfg,
                &mut advance_rng,
            );
            apply_action_mut(&mut s_base, out.action)?;
        }
    }
    Ok((jsd_sum, samples))
}

/// Paired CRN counterfactual `PlayCard` policy JSD using `SoloFastNet` + Gumbel-16 MCTS across
/// competent `AZ(24)` trajectories on mid-game Turns `2, 6, 10, 14` with per-sim paired CRN seeds!
pub fn measure_paired_crn_policy_jsd_with_net(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let base_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(base));
    let abl_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(ablated));
    let mut ws = SoloFastWorkspace::new();
    let ablated_arc = Arc::new(ablated.clone());
    let mut per_seed = Vec::with_capacity(num_seeds as usize);
    for i in 0..num_seeds {
        per_seed.push(measure_paired_crn_policy_jsd_seed_with_net(
            base,
            &ablated_arc,
            cards,
            net,
            &base_rule_cache,
            &abl_rule_cache,
            &mut ws,
            search_cfg,
            i,
            seed_prefix,
        )?);
    }
    Ok(reduce_jsd_samples(&per_seed))
}

/// Swaps the active face-up Persona card (`usurper_persona` / top `rival_claimed` for
/// `LivingObsession`, `stalker_persona` for `ShadowHunt`, `taste_persona` for `PatronTour`, or
/// `mentor_persona` for `TheOtherYou`) in place with a power-disjoint card from `unseen_reserve`,
/// preserving exact CRN reserve indices.
fn swap_persona_in_place(s_cf: &mut SoloState) -> bool {
    let mut res_vec: Vec<lablife_rules::types::CardId> =
        s_cf.unseen_reserve.iter().copied().collect();

    // Special case: `LivingObsession` uses top of `rival_claimed` once Rival has stolen >= 1 card!
    if let (
        SoloArchetypeConfig::UsurpersWake {
            obsession: lablife_solo::config::UsurperObsession::LivingObsession,
            ..
        },
        ArchetypeState::UsurpersWake(uw),
    ) = (&s_cf.config.archetype, &mut s_cf.mode)
        && let Some(&cur) = uw.rival_claimed.last()
    {
        let cur_mask = s_cf.cards[(cur as usize) - 1].power_mask();
        if let Some(pos) = res_vec
            .iter()
            .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & cur_mask) == 0)
            && let Some(last) = uw.rival_claimed.last_mut()
        {
            let alt = res_vec[pos];
            let old = *last;
            *last = alt;
            res_vec[pos] = old;
            s_cf.unseen_reserve = Arc::from(res_vec);
            return true;
        }
        return false;
    }

    // Unified path for ALL 4 Persona archetypes (`Usurper`, `Stalker`, `Patron Taste`, `Orbit Mentor`)!
    let Some((cur, avoid_mask)) = s_cf.active_persona_and_avoid_mask() else {
        return false;
    };
    let cur_mask = s_cf.cards[(cur as usize) - 1].power_mask();
    let pos_opt = res_vec
        .iter()
        .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & (cur_mask | avoid_mask)) == 0)
        .or_else(|| {
            res_vec
                .iter()
                .position(|&c| (s_cf.cards[(c as usize) - 1].power_mask() & cur_mask) == 0)
        });
    let Some(pos) = pos_opt else {
        return false;
    };
    let alt = res_vec[pos];
    if let Some(old) = s_cf.set_active_persona(alt) {
        res_vec[pos] = old;
        s_cf.unseen_reserve = Arc::from(res_vec);
        return true;
    }
    false
}

/// Single-seed neural `SoloFastNet` + Gumbel-16 paired CRN Persona sensitivity
/// (`identity_policy_jsd`), returning `(jsd_sum, sample_count)`.
#[allow(clippy::too_many_arguments)]
pub fn measure_identity_policy_jsd_seed_with_net(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    rule_cache: &SoloRuleCache,
    ws: &mut SoloFastWorkspace,
    search_cfg: SoloGumbelConfig,
    seed_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32), String> {
    let advance_cfg = SoloGumbelConfig::eval_az(24);
    let seed = format!("{seed_prefix}:{seed_idx}");
    let mut s_base = create_solo_game(&seed, cfg.clone(), cards.clone())?;
    let mut advance_rng = SplitMix64::new(0x9E37_u64.wrapping_add(u64::from(seed_idx) * 137));
    let mut sampled_play_turn = 0u32;
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for step in 0..320u32 {
        if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
            break;
        }
        let want_play = JSD_SAMPLE_TURNS.contains(&s_base.turn)
            && matches!(s_base.phase, SoloPhase::PlayCard { .. })
            && sampled_play_turn != s_base.turn;

        if want_play {
            sampled_play_turn = s_base.turn;
            let mut s_cf = s_base.clone();
            if swap_persona_in_place(&mut s_cf) {
                let crn_seed = 0x4242_u64
                    .wrapping_add(u64::from(seed_idx) * 101)
                    .wrapping_add(u64::from(step) * 29);
                let mut paired_cfg = search_cfg;
                paired_cfg.crn_base_seed = Some(crn_seed);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let out_b = run_solo_gumbel_mcts_with_cache(
                    &s_base,
                    net,
                    rule_cache,
                    ws,
                    paired_cfg,
                    &mut rng_b,
                );
                let out_a = run_solo_gumbel_mcts_with_cache(
                    &s_cf,
                    net,
                    rule_cache,
                    ws,
                    paired_cfg,
                    &mut rng_a,
                );
                if !out_b.is_forced || !out_a.is_forced {
                    jsd_sum += compute_policy_jsd(&out_b.improved_policy, &out_a.improved_policy);
                    samples += 1;
                }
                apply_action_mut(&mut s_base, out_b.action)?;
                continue;
            }
        }
        let out = run_solo_gumbel_mcts_with_cache(
            &s_base,
            net,
            rule_cache,
            ws,
            advance_cfg,
            &mut advance_rng,
        );
        apply_action_mut(&mut s_base, out.action)?;
    }
    Ok((jsd_sum, samples))
}

/// Neural `SoloFastNet` + Gumbel-16 paired CRN Persona sensitivity (`identity_policy_jsd`).
pub fn measure_identity_policy_jsd_with_net(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(cfg));
    let mut ws = SoloFastWorkspace::new();
    let mut per_seed = Vec::with_capacity(num_seeds as usize);
    for i in 0..num_seeds {
        per_seed.push(measure_identity_policy_jsd_seed_with_net(
            cfg,
            cards,
            net,
            &rule_cache,
            &mut ws,
            search_cfg,
            i,
            seed_prefix,
        )?);
    }
    Ok(reduce_jsd_samples(&per_seed))
}

/// Jensen-Shannon divergence between two action distributions (in `[0, ln 2]`).
pub fn compute_policy_jsd(p: &[(SoloAction, f32)], q: &[(SoloAction, f32)]) -> f32 {
    let mut keys: Vec<SoloAction> = Vec::with_capacity(p.len() + q.len());
    for &(a, _) in p {
        if !keys.contains(&a) {
            keys.push(a);
        }
    }
    for &(a, _) in q {
        if !keys.contains(&a) {
            keys.push(a);
        }
    }
    let prob = |list: &[(SoloAction, f32)], act: SoloAction| -> f32 {
        list.iter().find(|(a, _)| *a == act).map_or(0.0, |x| x.1)
    };
    let mut jsd = 0.0f32;
    for a in keys {
        let pa = prob(p, a);
        let qa = prob(q, a);
        let m = f32::midpoint(pa, qa);
        if pa > 1e-8 && m > 1e-8 {
            jsd += 0.5 * pa * (pa / m).ln();
        }
        if qa > 1e-8 && m > 1e-8 {
            jsd += 0.5 * qa * (qa / m).ln();
        }
    }
    jsd.max(0.0)
}

/// Single-seed paired CRN counterfactual `PlayCard` policy JSD using heuristic ISMCTS,
/// returning `(jsd_sum, sample_count)` for exact deterministic reduction.
pub fn measure_paired_crn_policy_jsd_seed(
    base: &SoloConfig,
    ablated: &Arc<SoloConfig>,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    seed_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32), String> {
    let adv_agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let seed = format!("{seed_prefix}:{seed_idx}");
    let mut s_base = create_solo_game(&seed, base.clone(), cards.clone())?;
    let mut advance_rng = SplitMix64::new(0x5A17_u64.wrapping_add(u64::from(seed_idx) * 131));
    let mut sampled_play_turn = 0u32;
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for step in 0..320u32 {
        if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
            break;
        }
        let want_play = JSD_SAMPLE_TURNS.contains(&s_base.turn)
            && matches!(s_base.phase, SoloPhase::PlayCard { .. })
            && sampled_play_turn != s_base.turn;

        if want_play {
            sampled_play_turn = s_base.turn;
            let mut s_cf = s_base.clone();
            s_cf.config = ablated.clone();
            sanitize_counterfactual_state(&mut s_cf, ablated);
            let crn_seed = 0x1337_u64
                .wrapping_add(u64::from(seed_idx) * 97)
                .wrapping_add(u64::from(step) * 31);
            let paired_agent = agent.with_crn_seed(crn_seed);
            let mut rng_b = SplitMix64::new(crn_seed);
            let mut rng_a = SplitMix64::new(crn_seed);
            let dec_b = choose_action_with_q_policy(&s_base, paired_agent, &mut rng_b);
            let dec_a = choose_action_with_q_policy(&s_cf, paired_agent, &mut rng_a);
            if !dec_b.is_forced || !dec_a.is_forced {
                jsd_sum += compute_policy_jsd(&dec_b.policy, &dec_a.policy);
                samples += 1;
            }
            apply_action_mut(&mut s_base, dec_b.action)?;
        } else {
            let dec = choose_action_with_policy(&s_base, adv_agent, &mut advance_rng);
            apply_action_mut(&mut s_base, dec.action)?;
        }
    }
    Ok((jsd_sum, samples))
}

/// Measures paired CRN counterfactual `PlayCard` policy divergence (`JSD`) between `base` and
/// `ablated` configs across `num_seeds` competent `Ismcts32` trajectories on Turns `2, 6, 10, 14`,
/// using widened `Ismcts128` (`choose_action_with_q_policy`) + per-sim paired CRN sub-seeds so
/// RNG streams NEVER desync even when rollout lengths differ!
pub fn measure_paired_crn_policy_jsd(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let ablated_arc = Arc::new(ablated.clone());
    let mut per_seed = Vec::with_capacity(num_seeds as usize);
    for i in 0..num_seeds {
        per_seed.push(measure_paired_crn_policy_jsd_seed(
            base,
            &ablated_arc,
            cards,
            agent,
            i,
            seed_prefix,
        )?);
    }
    Ok(reduce_jsd_samples(&per_seed))
}

/// Single-seed heuristic ISMCTS paired CRN Persona sensitivity (`identity_policy_jsd`),
/// returning `(jsd_sum, sample_count)`.
pub fn measure_identity_policy_jsd_seed(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    seed_idx: u32,
    seed_prefix: &str,
) -> Result<(f32, u32), String> {
    let adv_agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let seed = format!("{seed_prefix}:{seed_idx}");
    let mut s_base = create_solo_game(&seed, cfg.clone(), cards.clone())?;
    let mut advance_rng = SplitMix64::new(0x9E37_u64.wrapping_add(u64::from(seed_idx) * 137));
    let mut sampled_play_turn = 0u32;
    let mut jsd_sum = 0.0f32;
    let mut samples = 0u32;

    for step in 0..320u32 {
        if matches!(s_base.phase, SoloPhase::GameOver { .. }) || s_base.turn > 14 {
            break;
        }
        let want_play = JSD_SAMPLE_TURNS.contains(&s_base.turn)
            && matches!(s_base.phase, SoloPhase::PlayCard { .. })
            && sampled_play_turn != s_base.turn;

        if want_play {
            sampled_play_turn = s_base.turn;
            let mut s_cf = s_base.clone();
            if swap_persona_in_place(&mut s_cf) {
                let crn_seed = 0x4242_u64
                    .wrapping_add(u64::from(seed_idx) * 101)
                    .wrapping_add(u64::from(step) * 29);
                let paired_agent = agent.with_crn_seed(crn_seed);
                let mut rng_b = SplitMix64::new(crn_seed);
                let mut rng_a = SplitMix64::new(crn_seed);
                let dec_b = choose_action_with_q_policy(&s_base, paired_agent, &mut rng_b);
                let dec_a = choose_action_with_q_policy(&s_cf, paired_agent, &mut rng_a);
                if !dec_b.is_forced || !dec_a.is_forced {
                    jsd_sum += compute_policy_jsd(&dec_b.policy, &dec_a.policy);
                    samples += 1;
                }
                apply_action_mut(&mut s_base, dec_b.action)?;
                continue;
            }
        }
        let dec = choose_action_with_policy(&s_base, adv_agent, &mut advance_rng);
        apply_action_mut(&mut s_base, dec.action)?;
    }
    Ok((jsd_sum, samples))
}

/// Measures whether changing the face-up Persona card (`usurper_persona` or `stalker_persona`)
/// to a power-disjoint card from `unseen_reserve` causally changes `PlayCard` policy (`JSD`)
/// on identical mid-game board states using paired per-sim CRN seeds!
pub fn measure_identity_policy_jsd(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let mut per_seed = Vec::with_capacity(num_seeds as usize);
    for i in 0..num_seeds {
        per_seed.push(measure_identity_policy_jsd_seed(
            cfg,
            cards,
            agent,
            i,
            seed_prefix,
        )?);
    }
    Ok(reduce_jsd_samples(&per_seed))
}
