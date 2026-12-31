use crate::calibration_gate::base_v13_open_ruleset;
use crate::gpu_eval::GpuEvalServer;
use crate::rules_lab::az_mcts_cfg;
use anyhow::{Context, Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{MctsSession, run_mcts_with_session_async};
use lablife_core::{DeckGenerationConfig, hash_seed};
use lablife_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use lablife_rules::types::{
    BoardTopology, CardDef, ChaptersMode, CharmMode, DefenseSlot, GameAction, GamePhase,
    GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, Power, RulesetSpec, SanctuaryScope,
    SideHustleMode, StealthMode, default_canonical_deck,
};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveBDiagRow {
    pub id: String,
    pub player_count: usize,
    pub target_points: i16,
    pub games: usize,
    pub avg_turns: f32,
    pub decisions_per_turn: f32,
    pub turn_policy_entropy: f32,
    pub sanctuary_self_per_game: f32,
    pub sanctuary_perim_per_game: f32,
    pub sanctuary_card_per_game: f32,
    pub charm_peeks_per_game: f32,
    pub charm_swaps_per_game: f32,
    pub void_swaps_per_game: f32,
    pub chapter_pivots_per_game: f32,
    pub post_pivot_match_std: f32,
    pub side_hustle_triggers_per_game: f32,
    pub leader_sabotage_share: f32,
    pub kingmaker_flip_rate: f32,
    pub power_pick_rates: [f32; 16],
    pub power_fizzle_rates: [f32; 16],
}

fn build_v13_diag_variants() -> Vec<(&'static str, usize, i16, RulesetSpec)> {
    let base = base_v13_open_ruleset();
    let card_only = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::CardOnly,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..base
    };
    let self_or_card = RulesetSpec {
        defense: DefenseSlot::KnowHow {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::DiscardBlindTop,
        },
        ..base
    };
    let self_and_card = RulesetSpec {
        defense: DefenseSlot::Luck {
            sanctuary: SanctuaryScope::SelfAndCard,
            philosophy: PhilosophyMode::DiscardDraw2Pick1,
        },
        ..base
    };
    let phil_sanc = RulesetSpec {
        defense: DefenseSlot::Philosophy {
            sanctuary: SanctuaryScope::SelfOrCard,
            luck: LuckMode::Draw2Keep3,
        },
        chapters: ChaptersMode::Midlife50,
        side_hustle: SideHustleMode::GreedOnly,
        ..base
    };
    let phil_hand_goal = RulesetSpec {
        defense: DefenseSlot::None {
            luck: LuckMode::Draw3Keep3,
            philosophy: PhilosophyMode::KeepGoalHand,
        },
        goal_swap: GoalSwapMode::Draw1PickHand,
        ..base
    };
    let charm_peek_swap = RulesetSpec {
        charm: CharmMode::PeekAndSwap,
        stealth: StealthMode::SameCardOnly,
        ..base
    };
    let local_tp = RulesetSpec {
        charm: CharmMode::FlipAndPeek,
        stealth: StealthMode::LocalTeleport,
        hazard_move: HazardMoveMode::Ricochet,
        ..base
    };
    let pm18_stack = RulesetSpec {
        board: BoardTopology::Playmat18,
        defense: DefenseSlot::Luck {
            sanctuary: SanctuaryScope::SelfOrCard,
            philosophy: PhilosophyMode::DiscardDraw1Hand,
        },
        goal_swap: GoalSwapMode::Draw1PickHand,
        charm: CharmMode::PeekAndSwap,
        stealth: StealthMode::LocalTeleport,
        chapters: ChaptersMode::ThreeAct3366,
        side_hustle: SideHustleMode::LuckOnly,
        ..base
    };

    vec![
        ("Open-Base-v13", 3, 20, base),
        ("Sanc-CardOnly", 3, 20, card_only),
        ("Sanc-SelfOrCard", 3, 20, self_or_card),
        ("Sanc-SelfAndCard+Luck", 3, 20, self_and_card),
        ("Sanc-Philosophy+Ch50", 3, 20, phil_sanc),
        ("VoidHand+PhilKeepGoal", 3, 20, phil_hand_goal),
        ("CharmPeekSwap+SameCard", 3, 20, charm_peek_swap),
        ("LocalTeleport+FlipPeek", 3, 20, local_tp),
        ("PM18-v13-Stack", 3, 20, pm18_stack),
        ("2P-v13-Standard", 2, 24, base),
    ]
}

/// Runs paired-CRN GPU diagnostics across active `v13` mechanics (`CardSanctuary`,
/// `Philosophy` sanctuary/variants, `GoalSwap::Draw1PickHand`, `Charm::{PeekAndSwap, FlipAndPeek}`,
/// `Stealth::LocalTeleport`, and `Playmat18`).
pub fn run_wave_b_diagnostics(
    net: &FastNet,
    games_per_variant: usize,
    out_path: &Path,
) -> Result<()> {
    let variants = build_v13_diag_variants();
    let server = GpuEvalServer::spawn(net)?;
    let mut rows = Vec::with_capacity(variants.len());

    println!(
        "=== v13 Mechanics Diagnostic Screen ({} variants x {} games) ===",
        variants.len(),
        games_per_variant
    );

    for (vid, p, target, rs) in &variants {
        let decks: Vec<Arc<[CardDef]>> = (0..games_per_variant)
            .map(|g| {
                let seed = format!("crn-{p}p-g{g}");
                default_canonical_deck(&seed, DeckGenerationConfig::default())
                    .map(|(deck, _)| deck)
                    .map_err(|e| anyhow!("generate canonical CRN deck `{seed}`: {e}"))
            })
            .collect::<Result<_>>()?;

        let diag_jobs: Vec<usize> = (0..games_per_variant).collect();
        let results_res = server.run_jobs_batched(&diag_jobs, 8, 16, |&g, eval| {
            let rs_c = *rs;
            let deck = Arc::clone(&decks[g]);
            let p_c = *p;
            let t_c = *target;
            async move {
                let seed = format!("crn-{p_c}p-g{g}");
                let mut state = create_game(&seed, p_c, t_c, rs_c, Some(deck))
                    .map_err(|e| anyhow!("create v13 diag game `{seed}`: {e}"))?;
                let seat_n = state.players.len();
                let mut rng = hash_seed(&format!("diag:{seed}:g{g}"));
                let mut sessions: Vec<MctsSession> =
                    (0..seat_n).map(|_| MctsSession::new()).collect();
                let mcfg = az_mcts_cfg(32, 1, 0.05);

                let mut decisions = 0u32;
                let mut cum_entropy = 0.0f32;
                let mut kingmaker_act = false;
                let mut prev_leader_before_km: Option<usize> = None;

                for _ in 0..3000usize {
                    if matches!(state.phase, GamePhase::GameOver { .. }) {
                        break;
                    }
                    let actor = get_acting_player_index(&state)
                        .ok_or_else(|| anyhow!("missing acting player in v13 diag"))?
                        as usize;
                    let sr = run_mcts_with_session_async(
                        &state,
                        &eval,
                        &mcfg,
                        &mut rng,
                        Some(&mut sessions[actor]),
                    )
                    .await;
                    if sr.visit_policy.len() >= 2 {
                        decisions += 1;
                        let h: f32 = sr
                            .visit_policy
                            .iter()
                            .filter(|&&pr| pr > 1e-6)
                            .map(|&pr| -pr * pr.ln())
                            .sum();
                        cum_entropy += h;
                    }
                    let actor_v = sr.root_value[0];
                    let max_sc = state.players.iter().map(|pl| pl.score).max().unwrap_or(0);
                    let is_sab_action = matches!(
                        sr.chosen_action,
                        GameAction::PowerCommand { .. }
                            | GameAction::PowerCharm { .. }
                            | GameAction::PowerLogic { .. }
                            | GameAction::PowerBrawn { .. }
                            | GameAction::PowerDeviance { .. }
                            | GameAction::PowerKnowHow { .. }
                    );
                    if max_sc + 3 >= state.effective_target_points()
                        && actor_v < 0.05
                        && is_sab_action
                    {
                        let leader_opt = (0..p_c).max_by_key(|&i| state.players[i].score);
                        if let Some(ld) = leader_opt
                            && actor != ld
                        {
                            kingmaker_act = true;
                            prev_leader_before_km = Some(ld);
                        }
                    }

                    let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
                    apply_action_mut(&mut state, sr.chosen_action)
                        .map_err(|e| anyhow!("v13 diag action illegal: {e}"))?;
                    sessions[actor].advance_after_action_meta(prev_meta, sr.chosen_action, &state);
                    for (si, s) in sessions.iter_mut().enumerate() {
                        if si != actor {
                            s.clear();
                        }
                    }
                }

                let km_flipped = if kingmaker_act
                    && let Some(prev_ld) = prev_leader_before_km
                    && let GamePhase::GameOver { ref winner_ids, .. } = state.phase
                {
                    !winner_ids.is_empty() && !winner_ids.contains(&(prev_ld as u8))
                } else {
                    false
                };

                Ok((
                    state.turn,
                    decisions,
                    cum_entropy,
                    km_flipped,
                    state.telemetry,
                ))
            }
        })?;
        let results: Vec<_> = results_res.into_iter().collect::<Result<_>>()?;

        let ng = results.len().max(1) as f32;
        let mut turns_sum = 0u64;
        let mut pturns_sum = 0u64;
        let mut dec_sum = 0u64;
        let mut ent_sum = 0.0f64;
        let mut km_flips = 0u32;
        let mut sanc_self = 0u64;
        let mut sanc_perim = 0u64;
        let mut sanc_card = 0u64;
        let mut charm_peeks = 0u64;
        let mut charm_swaps = 0u64;
        let mut void_swaps = 0u64;
        let mut ch_piv = 0u64;
        let mut ch_msum = 0u64;
        let mut ch_msq = 0u64;
        let mut sh_trig = 0u64;
        let mut l_sab = 0u64;
        let mut nl_sab = 0u64;
        let mut p_off = [0u64; 16];
        let mut p_ch = [0u64; 16];
        let mut p_use = [0u64; 16];
        let mut p_fiz = [0u64; 16];

        for (turn, dec, ent, kmf, tel) in &results {
            turns_sum += u64::from(*turn);
            pturns_sum += u64::from(tel.total_player_turns.max(1));
            dec_sum += u64::from(*dec);
            ent_sum += f64::from(*ent);
            if *kmf {
                km_flips += 1;
            }
            sanc_self += u64::from(tel.sanctuary_self_uses);
            sanc_perim += u64::from(tel.sanctuary_perimeter_uses);
            sanc_card += u64::from(tel.sanctuary_card_uses);
            charm_peeks += u64::from(tel.charm_peeks);
            charm_swaps += u64::from(tel.charm_swaps);
            void_swaps += u64::from(tel.void_goal_swaps);
            ch_piv += u64::from(tel.chapter_pivots);
            ch_msum += u64::from(tel.chapter_pivot_match_sum);
            ch_msq += u64::from(tel.chapter_pivot_match_sq_sum);
            sh_trig += u64::from(tel.side_hustle_triggers);
            l_sab += u64::from(tel.leader_sabotage_uses);
            nl_sab += u64::from(tel.non_leader_sabotage_uses);
            for i in 0..16 {
                p_off[i] += u64::from(tel.power_offered[i]);
                p_ch[i] += u64::from(tel.power_chosen[i]);
                p_use[i] += u64::from(tel.power_usage[i]);
                p_fiz[i] += u64::from(tel.power_fizzles[i]);
            }
        }

        let mut pick_rates = [0.0f32; 16];
        let mut fizzle_rates = [0.0f32; 16];
        for i in 0..16 {
            if p_off[i] > 0 {
                pick_rates[i] = (p_ch[i] as f32) / (p_off[i] as f32);
            }
            let att = p_use[i] + p_fiz[i];
            if att > 0 {
                fizzle_rates[i] = (p_fiz[i] as f32) / (att as f32);
            }
        }
        let sab_tot = l_sab + nl_sab;
        let l_sab_share = if sab_tot > 0 {
            (l_sab as f32) / (sab_tot as f32)
        } else {
            0.0
        };
        let post_piv_std = if ch_piv > 0 {
            let mean = (ch_msum as f64) / (ch_piv as f64);
            let var = ((ch_msq as f64) / (ch_piv as f64) - mean * mean).max(0.0);
            var.sqrt() as f32
        } else {
            0.0
        };
        let row = WaveBDiagRow {
            id: (*vid).to_string(),
            player_count: *p,
            target_points: *target,
            games: results.len(),
            avg_turns: (turns_sum as f32) / ng,
            decisions_per_turn: (dec_sum as f32) / (pturns_sum.max(1) as f32),
            turn_policy_entropy: (ent_sum as f32) / (pturns_sum.max(1) as f32),
            sanctuary_self_per_game: (sanc_self as f32) / ng,
            sanctuary_perim_per_game: (sanc_perim as f32) / ng,
            sanctuary_card_per_game: (sanc_card as f32) / ng,
            charm_peeks_per_game: (charm_peeks as f32) / ng,
            charm_swaps_per_game: (charm_swaps as f32) / ng,
            void_swaps_per_game: (void_swaps as f32) / ng,
            chapter_pivots_per_game: (ch_piv as f32) / ng,
            post_pivot_match_std: post_piv_std,
            side_hustle_triggers_per_game: (sh_trig as f32) / ng,
            leader_sabotage_share: l_sab_share,
            kingmaker_flip_rate: (km_flips as f32) / ng,
            power_pick_rates: pick_rates,
            power_fizzle_rates: fizzle_rates,
        };
        println!(
            "  {:24} | T={:4.1} | H/t={:.2} d/t={:.2} | Sanc S/P/C={:.1}/{:.1}/{:.1} | Charm Pk/Sw={:.1}/{:.1} | PhilPick={:4.1}% StPick={:4.1}% | LdrSab={:4.0}% KM={:4.1}%",
            row.id,
            row.avg_turns,
            row.turn_policy_entropy,
            row.decisions_per_turn,
            row.sanctuary_self_per_game,
            row.sanctuary_perim_per_game,
            row.sanctuary_card_per_game,
            row.charm_peeks_per_game,
            row.charm_swaps_per_game,
            row.power_pick_rates[Power::Philosophy.index()] * 100.0,
            row.power_pick_rates[Power::Stealth.index()] * 100.0,
            row.leader_sabotage_share * 100.0,
            row.kingmaker_flip_rate * 100.0,
        );
        rows.push(row);
    }

    lablife_store::io::atomic_write_json(out_path, &rows, true)
        .with_context(|| format!("write v13 diag json {}", out_path.display()))?;
    println!("Wrote v13 mechanics diagnostics -> {}", out_path.display());
    Ok(())
}
