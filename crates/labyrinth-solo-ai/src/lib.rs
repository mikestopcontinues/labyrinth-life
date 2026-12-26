#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod agents;
pub mod encoder;
pub mod eval;
pub mod fast_net;
pub mod gumbel;

pub use agents::{
    choose_action_with_policy, choose_action_with_q_policy, choose_action_with_q_policy_sims,
    evaluate_state_lexicographic, is_progress_value, SoloActionDecision, SoloAgentConfig,
    SoloAgentTier,
};
pub use encoder::{
    encode_solo_action_features, encode_solo_input, encode_solo_input_with_rule_feat,
    encode_solo_rule_features, encode_solo_state_and_actions, encode_solo_state_and_actions_into,
    encode_solo_state_features, ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM, STATE_DIM,
};
pub use eval::{
    compute_policy_jsd, compute_solo_score, measure_identity_policy_jsd,
    measure_identity_policy_jsd_with_net, measure_paired_crn_policy_jsd,
    measure_paired_crn_policy_jsd_with_net, play_solo_game, play_solo_game_with_net,
    summarize_results, SoloAblationSignal, SoloEvalSummary, SoloGameResult, SoloScoreBreakdown,
};
pub use fast_net::{
    f16_to_f32, f32_to_f16, SoloFastLayerNorm, SoloFastLinear, SoloFastNet, SoloFastResBlock,
    SoloFastWorkspace, SoloNetEval, SoloRuleCache, SOLO_ACTION_HIDDEN_DIM, SOLO_ATTN_HEADS,
    SOLO_ATTN_HEAD_DIM, SOLO_HIDDEN_DIM, SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM,
};
pub use gumbel::{
    active_obs_hash, advance_forced_solo_child, advance_forced_solo_child_mut, gumbel_sigma,
    mcts_value_from_heads, run_solo_gumbel_mcts, run_solo_gumbel_mcts_with_cache,
    terminal_mcts_value, SoloGumbelConfig, SoloSearchOutcome,
};

#[cfg(test)]
mod tests {
    use super::*;
    use labyrinth_deck::DeckGenerationConfig;
    use labyrinth_rules::types::default_canonical_deck;
    use labyrinth_solo::config::SoloConfig;

    #[test]
    fn ismcts32_plays_all_7_archetypes_without_errors() {
        let (cards, _) =
            default_canonical_deck("solo-ai-smoke", DeckGenerationConfig::default())
                .expect("deck");
        let mut spotlight_cfg = SoloConfig::usurpers_wake_baseline();
        spotlight_cfg.label = "w3-smoke/spotlight".into();
        spotlight_cfg.common.charm_command =
            labyrinth_solo::config::CharmCommandTreatment::VerbatimPawn;
        if let labyrinth_solo::config::SoloArchetypeConfig::UsurpersWake {
            obsession,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut spotlight_cfg.archetype
        {
            *obsession = labyrinth_solo::config::UsurperObsession::FixedRedirectDenyStun;
            *rival_board_mode = labyrinth_solo::config::RivalBoardMode::HexArrowSeek;
            *auditor_spotlight = true;
            *win_race_target = Some(10);
            *rival_race_target = Some(8);
        }
        let configs = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::devils_arithmetic_baseline(),
            SoloConfig::no_honor_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::ferryman_baseline(),
            SoloConfig::ouroboros_baseline(),
            SoloConfig::patron_tour_baseline(),
            spotlight_cfg,
        ];
        for cfg in configs {
            let res = play_solo_game(
                "smoke-0",
                cfg.clone(),
                cards.clone(),
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32),
                12345,
            )
            .expect("ismcts32 game");
            assert!(res.turns >= 1, "{} had 0 turns", cfg.label);
        }
    }

    #[test]
    fn encoder_dimensions_and_observability_invariant() {
        let (cards, _) =
            default_canonical_deck("solo-enc-smoke", DeckGenerationConfig::default())
                .expect("deck");
        let cfg = SoloConfig::no_honor_baseline();
        let mut s1 = labyrinth_solo::create_solo_game("enc-0", cfg.clone(), cards.clone())
            .expect("state 1");
        let mut s2 = s1.clone();
        // Permuting unseen middle draw_pile MUST produce identical state encoding!
        let mid_end = s2.draw_pile.len() - s2.known_bottom_deck_count;
        if mid_end > s2.known_top_deck_count + 1 {
            s2.draw_pile.swap(s2.known_top_deck_count, mid_end - 1);
        }
        let e1 = encode_solo_state_features(&s1);
        let e2 = encode_solo_state_features(&s2);
        assert_eq!(e1, e2, "encoder leaked hidden draw_pile order!");
        assert_eq!(encode_solo_rule_features(&cfg).len(), RULE_DIM);
        // Verify upgraded local 7-hex neighborhood [208..348] and 5-step lookahead [348..384] are populated!
        assert!(
            e1[208..348].iter().any(|&v| v.abs() > 0.0),
            "local 7-hex neighborhood features must be populated"
        );
        assert!(
            e1[348..364].iter().any(|&v| v.abs() > 0.0),
            "5-step lookahead features must be populated"
        );
        let legal = labyrinth_solo::get_legal_actions(&s1, 4);
        let a_feat = encode_solo_action_features(&s1, legal[0]);
        assert_eq!(a_feat.len(), ACTION_DIM);
        assert!(
            a_feat[80..112].iter().any(|&v| v.abs() > 0.0),
            "BoardOverlay2 action outlook features must be populated"
        );
        let _ = &mut s1;
    }

    #[test]
    fn encoder_distinguishes_creativity_rotations_stealth_edges_and_partner_moves() {
        use labyrinth_rules::types::{Facing, HexCoord, Portal, TilePos};
        use labyrinth_solo::types::{AfterSoloMove, MoveKind, SoloAction, SoloActor, SoloPhase};

        let (cards, _) =
            default_canonical_deck("solo-enc-col", DeckGenerationConfig::default()).expect("deck");
        let cfg = SoloConfig::other_you_baseline();
        let mut state = labyrinth_solo::create_solo_game("col-0", cfg, cards).expect("state");

        // 1. PowerCreativity rotations must NOT collide!
        let hc = state.hand[0];
        let f0 = encode_solo_action_features(
            &state,
            SoloAction::PowerCreativity {
                hand_card_id: hc,
                target: HexCoord::ORIGIN,
                rotation: 0,
            },
        );
        let f1 = encode_solo_action_features(
            &state,
            SoloAction::PowerCreativity {
                hand_card_id: hc,
                target: HexCoord::ORIGIN,
                rotation: 3,
            },
        );
        assert_ne!(f0, f1, "PowerCreativity distinct rotations collided");

        // 2. PowerStealth distinct edges on same hex must NOT collide!
        let st0 = encode_solo_action_features(
            &state,
            SoloAction::PowerStealth {
                dest: TilePos {
                    coord: HexCoord::ORIGIN,
                    world_edge: 0,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            },
        );
        let st1 = encode_solo_action_features(
            &state,
            SoloAction::PowerStealth {
                dest: TilePos {
                    coord: HexCoord::ORIGIN,
                    world_edge: 3,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            },
        );
        assert_ne!(st0, st1, "PowerStealth distinct edges collided");

        // 3. SoloPhase::Move must distinguish Primary vs Partner actor in both state and action encodings!
        state.phase = SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: MoveKind::Normal,
            after: AfterSoloMove::EndTurn,
            start_coord: state.explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
        let s_primary = encode_solo_state_features(&state);
        let a_primary = encode_solo_action_features(&state, SoloAction::StepMove { branch: None });

        state.phase = SoloPhase::Move {
            actor: SoloActor::Partner,
            steps_remaining: 5,
            kind: MoveKind::Normal,
            after: AfterSoloMove::EndTurn,
            start_coord: state.explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
        let s_partner = encode_solo_state_features(&state);
        let a_partner = encode_solo_action_features(&state, SoloAction::StepMove { branch: None });
        assert_ne!(s_primary, s_partner, "Move phase state must distinguish Primary vs Partner");
        assert_ne!(a_primary, a_partner, "StepMove action must distinguish Primary vs Partner");
    }

    #[test]
    fn rule_encoder_separates_wave1_submodes_and_no_honor_casing_state_value() {
        use labyrinth_solo::config::{CasingBonus, RivalSanctuaryMode, SoloArchetypeConfig};
        use labyrinth_solo::types::{ArchetypeState, SoloPhase};

        // 1. Usurper's Wake Embargo vs Freeze MUST emit distinct rule vectors!
        let uw_base = SoloConfig::usurpers_wake_baseline();
        let mut uw_freeze = uw_base.clone();
        if let SoloArchetypeConfig::UsurpersWake {
            rival_sanctuary, ..
        } = &mut uw_freeze.archetype
        {
            *rival_sanctuary = RivalSanctuaryMode::Freeze;
        }
        assert_ne!(
            encode_solo_rule_features(&uw_base),
            encode_solo_rule_features(&uw_freeze),
            "Usurper's Wake Embargo vs Freeze collided in rule_feat"
        );

        // 2. NoHonor Reveal2Pick1 vs PeekTop2Reorder MUST emit distinct rule vectors!
        let nh_base = SoloConfig::no_honor_baseline();
        let mut nh_peek = nh_base.clone();
        if let SoloArchetypeConfig::NoHonorAmongThieves { casing_bonus, .. } = &mut nh_peek.archetype
        {
            *casing_bonus = CasingBonus::PeekTop2Reorder;
        }
        assert_ne!(
            encode_solo_rule_features(&nh_base),
            encode_solo_rule_features(&nh_peek),
            "NoHonor Reveal2Pick1 vs PeekTop2Reorder collided in rule_feat"
        );

        // 3. NoHonor ChooseCasingTheft MUST expose [Bust, Bust] vs [Safe, Safe] in state_feat[172..174]!
        let (cards, _) =
            default_canonical_deck("solo-casing-val", DeckGenerationConfig::default()).expect("deck");
        let mut st = labyrinth_solo::create_solo_game("nh-val-0", nh_base, cards).expect("state");
        let haul_card = st.draw_pile[0];
        let haul_mask = st.card(haul_card).power_mask();
        let bust_c = st
            .draw_pile
            .iter()
            .copied()
            .skip(1)
            .find(|&c| (st.card(c).power_mask() & haul_mask) != 0)
            .expect("bust card");
        let safe_c = st
            .draw_pile
            .iter()
            .copied()
            .skip(1)
            .find(|&c| (st.card(c).power_mask() & haul_mask) == 0)
            .expect("safe card");
        if let ArchetypeState::NoHonor(nh) = &mut st.mode {
            nh.haul.push(haul_card);
        }
        st.phase = SoloPhase::ChooseCasingTheft {
            options: [bust_c, bust_c],
        };
        let f_bb = encode_solo_state_features(&st);
        assert_eq!(f_bb[172], 1.0);
        assert_eq!(f_bb[173], 1.0);

        st.phase = SoloPhase::ChooseCasingTheft {
            options: [safe_c, safe_c],
        };
        let f_ss = encode_solo_state_features(&st);
        assert_eq!(f_ss[172], 0.0);
        assert_eq!(f_ss[173], 0.0);
    }

    #[test]
    fn solo_fast_net_slz1_roundtrip_swa_and_gumbel_mcts_smoke() {
        let (cards, _) =
            default_canonical_deck("solo-slz1-smoke", DeckGenerationConfig::default()).expect("deck");
        let net1 = SoloFastNet::deterministic_random(42);
        let net2 = SoloFastNet::deterministic_random(43);
        let swa = SoloFastNet::average(&[&net1, &net2]).expect("swa average");
        let bytes = swa.to_bytes();
        assert!(
            bytes.len() > 1_000_000 && bytes.len() < 2_500_000,
            "unexpected SLZ2 size: {} bytes",
            bytes.len()
        );
        let loaded = SoloFastNet::from_bytes(&bytes).expect("SLZ2 decode");

        // Verify f16 round-trip tolerance across all 6 Wave-1 archetypes!
        let wave1 = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::devils_arithmetic_baseline(),
            SoloConfig::no_honor_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::ferryman_baseline(),
        ];
        for cfg in &wave1 {
            let st = labyrinth_solo::create_solo_game("slz-rt", cfg.clone(), cards.clone())
                .expect("state");
            let legal = labyrinth_solo::get_legal_actions(&st, 16);
            let (inp, acts) = encode_solo_state_and_actions(&st, &legal);
            let e1 = swa.evaluate_with_logits(&inp, &acts);
            let e2 = loaded.evaluate_with_logits(&inp, &acts);
            assert!(e1.val_z.is_finite() && e2.val_z.is_finite());
            assert!((e1.val_z - e2.val_z).abs() < 5e-3, "val_z f16 drift: {} vs {}", e1.val_z, e2.val_z);
            assert!(
                (e1.val_pwin - e2.val_pwin).abs() < 3e-3,
                "val_pwin f16 drift: {} vs {}",
                e1.val_pwin,
                e2.val_pwin
            );
            for (p1, p2) in e1.priors.iter().zip(&e2.priors) {
                assert!((p1 - p2).abs() < 1e-2, "prior f16 drift: {p1} vs {p2}");
            }
        }

        // Verify Observation-Keyed Gumbel-16 plays full games cleanly on neural net!
        let res = play_solo_game_with_net(
            "gumbel-smoke-0",
            SoloConfig::usurpers_wake_baseline(),
            cards,
            &loaded,
            SoloGumbelConfig::eval_az(16),
            777,
        )
        .expect("gumbel game");
        assert!(res.turns >= 1);
    }

    #[test]
    fn depth1_choose_power_has_zero_cache_collision_and_play_card_encodes_spatial_geometry() {
        use labyrinth_rules::hex::hex_distance;
        use labyrinth_solo::types::{SoloAction, SoloPhase};

        let (cards, _) =
            default_canonical_deck("solo-depth1-test", DeckGenerationConfig::default())
                .expect("deck");
        let cfg = SoloConfig::ferryman_baseline();
        let st = labyrinth_solo::create_solo_game("d1-0", cfg, cards).expect("state");
        let legal = labyrinth_solo::get_legal_actions(&st, 64);

        // Verify PlayCard actions encode rotated world portals [35..41], junction scores [41..47],
        // tile counts [64..68], and nav proximity [72].
        let first_play = legal
            .iter()
            .copied()
            .find(|a| matches!(a, SoloAction::PlayCard { .. }))
            .expect("play card");
        let a_feat = encode_solo_action_features(&st, first_play);
        assert!(
            a_feat[35..41].iter().any(|&v| v > 0.5),
            "PlayCard must encode rotated world outer portals in [35..41]"
        );
        assert!(
            a_feat[41..47].iter().any(|&v| v.abs() > 0.0),
            "PlayCard must encode per-edge junction scores in [41..47]"
        );
        assert!(
            a_feat[64..68].iter().sum::<f32>() > 0.99,
            "PlayCard must encode normalized 6-tile counts in [64..68]"
        );
        assert!(
            a_feat[72] > 0.0,
            "Ferryman PlayCard must encode nav-target proximity in [72]"
        );

        // Find two distinct dist >= 2 placements of the same card (or distinct coords) and verify
        // their Depth-1 ChoosePower encoded state vectors are strictly distinct!
        let far_plays: Vec<SoloAction> = legal
            .iter()
            .copied()
            .filter(|a| {
                matches!(
                    *a,
                    SoloAction::PlayCard { coord, .. }
                        if hex_distance(coord, st.explorer.pos.coord) >= 2
                )
            })
            .collect();
        if far_plays.len() >= 2 {
            let a0 = far_plays[0];
            let a1 = far_plays
                .iter()
                .copied()
                .find(|&a| a != a0)
                .expect("distinct far play");
            let s0 = labyrinth_solo::apply_action(&st, a0).expect("apply a0");
            let s1 = labyrinth_solo::apply_action(&st, a1).expect("apply a1");
            assert!(matches!(s0.phase, SoloPhase::ChoosePower { .. }));
            assert!(matches!(s1.phase, SoloPhase::ChoosePower { .. }));
            let e0 = encode_solo_input(&s0);
            let e1 = encode_solo_input(&s1);
            assert_ne!(
                e0, e1,
                "Depth-1 ChoosePower states collided for distinct dist >= 2 PlayCard placements!"
            );
        }
    }

    #[test]
    fn hoisted_action_encoder_is_bit_for_bit_identical_across_all_7_archetypes() {
        use labyrinth_solo::types::{SoloPhase, SplitMix64};

        let (cards, _) =
            default_canonical_deck("solo-hoist-parity", DeckGenerationConfig::default())
                .expect("deck");
        let mut pt_dual = SoloConfig::patron_tour_baseline();
        pt_dual.label = "w3-hoist/patron-duallens".into();
        if let labyrinth_solo::config::SoloArchetypeConfig::PatronTour {
            scoring,
            taste_persona,
            ..
        } = &mut pt_dual.archetype
        {
            *scoring = labyrinth_solo::config::PatronScoring::DualLens;
            *taste_persona = true;
        }
        let mut spot_cfg = SoloConfig::usurpers_wake_baseline();
        spot_cfg.label = "w3-hoist/spotlight".into();
        spot_cfg.common.charm_command =
            labyrinth_solo::config::CharmCommandTreatment::VerbatimPawn;
        if let labyrinth_solo::config::SoloArchetypeConfig::UsurpersWake {
            obsession,
            rival_board_mode,
            auditor_spotlight,
            win_race_target,
            rival_race_target,
            ..
        } = &mut spot_cfg.archetype
        {
            *obsession = labyrinth_solo::config::UsurperObsession::FixedRedirectDenyStun;
            *rival_board_mode = labyrinth_solo::config::RivalBoardMode::HexArrowSeek;
            *auditor_spotlight = true;
            *win_race_target = Some(10);
            *rival_race_target = Some(8);
        }
        let configs = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::devils_arithmetic_baseline(),
            SoloConfig::no_honor_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::ferryman_baseline(),
            SoloConfig::ouroboros_baseline(),
            pt_dual,
            spot_cfg,
        ];
        let mut rng = SplitMix64::new(987_654);
        for cfg in configs {
            let mut st = labyrinth_solo::create_solo_game("hoist-0", cfg.clone(), cards.clone())
                .expect("state");
            for step in 0..18 {
                if matches!(st.phase, SoloPhase::GameOver { .. }) {
                    break;
                }
                let legal = labyrinth_solo::get_legal_actions(&st, MAX_CANDIDATE_ACTIONS);
                let (_, hoisted) = encode_solo_state_and_actions(&st, &legal);
                for (i, &act) in legal.iter().enumerate() {
                    let single = encode_solo_action_features(&st, act);
                    assert_eq!(
                        hoisted[i], single,
                        "hoisted encoder mismatch on {} step {step} action {act:?}",
                        cfg.label
                    );
                }
                let act = legal[rng.gen_range_usize(legal.len())];
                st = labyrinth_solo::apply_action(&st, act).expect("step");
            }
        }
    }

    #[test]
    fn rule_cache_workspace_parity_and_from_bytes_rejects_bad_dims() {
        let (cards, _) =
            default_canonical_deck("solo-rc-parity", DeckGenerationConfig::default())
                .expect("deck");
        let net = SoloFastNet::deterministic_random(1337);
        let cfg = SoloConfig::devils_arithmetic_baseline();
        let st = labyrinth_solo::create_solo_game("rc-0", cfg.clone(), cards).expect("state");
        let legal = labyrinth_solo::get_legal_actions(&st, 32);
        let (inp, acts) = encode_solo_state_and_actions(&st, &legal);
        let direct = net.evaluate_with_logits(&inp, &acts);
        let rc = net.prepare_rule_cache(&encode_solo_rule_features(&cfg));
        let mut ws = SoloFastWorkspace::new();
        let cached = net.evaluate_with_rule_cache_ws(&inp, &acts, &rc, &mut ws);
        assert!((direct.val_z - cached.val_z).abs() < 1e-6);
        assert!((direct.val_pwin - cached.val_pwin).abs() < 1e-6);
        for (a, b) in direct.logits.iter().zip(&cached.logits) {
            assert!((a - b).abs() < 1e-5, "logit drift {a} vs {b}");
        }

        // Corrupt rule_fc1 out_dim in serialized bytes -> from_bytes MUST return Err (no panic)!
        let mut bad = net.to_bytes();
        // Bytes 0..4 magic, 4..8 num_blocks, 8..12 rule_fc1.in_dim, 12..16 rule_fc1.out_dim
        bad[12..16].copy_from_slice(&999u32.to_le_bytes());
        assert!(SoloFastNet::from_bytes(&bad).is_err());
    }

    #[test]
    fn active_obs_hash_separates_abyssal_bust_and_usurpers_rival_and_clutch_not_tautological() {
        use labyrinth_solo::config::{ExtractionZone, HeistSubMode, SoloArchetypeConfig};
        use labyrinth_solo::types::ArchetypeState;

        let (cards, _) =
            default_canonical_deck("solo-audit-ai", DeckGenerationConfig::default()).expect("deck");

        // 1. AbyssalWager bust vs safe must produce distinct active_obs_hash AND expose poison_mask!
        let mut nh_cfg = SoloConfig::no_honor_baseline();
        if let SoloArchetypeConfig::NoHonorAmongThieves {
            sub_mode,
            extraction_zone,
            ..
        } = &mut nh_cfg.archetype
        {
            *sub_mode = HeistSubMode::AbyssalWager;
            *extraction_zone = ExtractionZone::OriginReturn;
        }
        let mut s_safe =
            labyrinth_solo::create_solo_game("ab-0", nh_cfg, cards.clone()).expect("abyssal");
        if let ArchetypeState::NoHonor(nh) = &mut s_safe.mode {
            nh.delve = 4;
            nh.lives = 3;
        }
        let mut s_bust = s_safe.clone();
        if let ArchetypeState::NoHonor(nh) = &mut s_bust.mode {
            nh.delve = 0;
            nh.lives = 2;
        }
        assert_ne!(
            active_obs_hash(&s_safe),
            active_obs_hash(&s_bust),
            "AbyssalWager safe vs bust must NOT alias in active_obs_hash!"
        );
        let feat_safe = encode_solo_state_features(&s_safe);
        assert!(
            feat_safe[144..160].iter().any(|&v| v > 0.5),
            "AbyssalWager with delve >= 3 must populate poison_mask [144..160]!"
        );

        // 2. UsurpersWake losing state must NOT saturate is_progress_value at 1.0, and Greedy must record non-zero avg_q_gap!
        let uw_cfg = SoloConfig::usurpers_wake_baseline();
        let mut uw = labyrinth_solo::create_solo_game("uw-p", uw_cfg.clone(), cards.clone())
            .expect("uw");
        if let ArchetypeState::UsurpersWake(u) = &mut uw.mode {
            u.player_claimed = vec![1; 12];
            u.rival_claimed = vec![2; 15];
        }
        assert!(
            is_progress_value(&uw) < 0.90,
            "UsurpersWake losing state must stay below 0.90 progress, got {}",
            is_progress_value(&uw)
        );
        let g_res = play_solo_game(
            "uw-grd-qgap",
            uw_cfg,
            cards,
            SoloAgentConfig::for_tier(SoloAgentTier::Greedy),
            42,
        )
        .expect("greedy game");
        assert!(
            g_res.avg_q_gap > 0.0,
            "Greedy must record non-zero avg_q_gap, got {}",
            g_res.avg_q_gap
        );
    }

    #[test]
    fn solo_v7_stratified_candidates_gumbel_sigma_framing_encoder_and_ws_parity() {
        use labyrinth_rules::types::{HexCoord, PlacedCard};
        use labyrinth_solo::config::{PatronMotion, SoloArchetypeConfig};
        use labyrinth_solo::types::{ArchetypeState, SoloAction, SoloPhase};

        let (cards, _) =
            default_canonical_deck("solo-v7-tests", DeckGenerationConfig::default())
                .expect("deck");

        // 1. `[CRITICAL-1]` East-Explorer vs West Sightline `ext`: Explorer's adjacent portal
        //    rotations MUST NOT be starved, `curr_ext` MUST be included, and `cap=2` MUST return 2!
        let mut pt_cfg = SoloConfig::patron_tour_baseline();
        if let labyrinth_solo::config::SoloArchetypeConfig::PatronTour {
            motion,
            taste_persona,
            taste_bonus_pts,
            ..
        } = &mut pt_cfg.archetype
        {
            *motion = PatronMotion::WanderingCelebrity;
            *taste_persona = true;
            *taste_bonus_pts = 2;
        }
        let mut st =
            labyrinth_solo::create_solo_game("v7-strat-0", pt_cfg, cards.clone()).expect("pt");
        // Expand maze West (`edge 5 = (-1, 0)`) so Patron's `ext` lies West (`(-3, 0)`) while
        // Explorer stands East (`(1, 0)` — or `neighbor_coord((0,0), 2)`)!
        let west_c = HexCoord::new(-2, 0);
        // Pick a card with >= 5 outer portals from `draw_pile` so `(-2, 0)` connects BOTH `(-1, 0)` AND `(-3, 0)`!
        let card_pos = st
            .draw_pile
            .iter()
            .position(|&c| labyrinth_solo::board::card_outer_portal_mask(&st.cards, c).count_ones() >= 5)
            .expect("card with >= 5 portals");
        let cid = st.draw_pile.remove(card_pos);
        let rot = labyrinth_rules::hex::ALL_EDGES
            .into_iter()
            .find(|&r| {
                let wm = labyrinth_solo::board::rotate_portal_mask(
                    labyrinth_solo::board::card_outer_portal_mask(&st.cards, cid),
                    r,
                );
                (wm & (1u8 << 5)) != 0
                    && labyrinth_rules::graph::has_any_path_connection_at(
                        &st.board,
                        &st.cards,
                        cid,
                        west_c,
                        r,
                        None,
                        None,
                        None,
                    )
            })
            .expect("connecting rot exposing edge 5");
        st.board.insert(west_c, PlacedCard::new(cid, west_c, rot));
        if let ArchetypeState::PatronTour(pt) = &mut st.mode {
            pt.patron_edge = 5; // Westward ray along (-1, 0) -> (-2, 0) -> `ext` (-3, 0)!
        }
        st.explorer = labyrinth_solo::board::best_connected_explorer_on(
            &st.board,
            &st.cards,
            HexCoord::new(1, 0),
            None,
        )
        .expect("east explorer");
        st.phase = SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        };
        let all_legal = labyrinth_solo::get_all_legal_actions(&st);
        let cap64 = labyrinth_solo::get_legal_actions(&st, MAX_CANDIDATE_ACTIONS);
        let cap2 = labyrinth_solo::get_legal_actions(&st, 2);
        assert!(all_legal.len() > 2, "expected >2 legal PlayCard moves");
        assert_eq!(cap2.len(), 2, "cap=2 forced-move probe MUST return 2 when >=2 legal exist!");
        let mut distinct_coords = Vec::new();
        for a in &cap64 {
            if let SoloAction::PlayCard { coord, .. } = *a
                && !distinct_coords.contains(&coord)
            {
                distinct_coords.push(coord);
            }
        }
        assert!(
            distinct_coords.len() >= 6,
            "expected >= 6 distinct frontier coords in stratified PlayCard(64), got {}",
            distinct_coords.len()
        );
        let exp_adj_count = cap64
            .iter()
            .filter(|a| {
                matches!(a, SoloAction::PlayCard { coord, .. } if labyrinth_rules::hex::hex_distance(*coord, st.explorer.pos.coord) == 1)
            })
            .count();
        assert!(
            exp_adj_count >= 4,
            "Explorer's East portal exits must NEVER be starved by West Sightline `ext`! got {exp_adj_count}"
        );
        let expected_ext = HexCoord::new(-3, 0);
        assert!(
            distinct_coords.contains(&expected_ext),
            "Patron Sightline `ext` (-3, 0) must be guaranteed in Tier 1!"
        );

        // 2. Calibrated Danihelka `gumbel_sigma` (`(20 + max_v) * 0.16 * delta_q`):
        //    - Gentle at `max_v = 1` (`< 1.0` logit on `+0.18`) so Phase-0 noise never overrides prior!
        //    - Strong at `max_v = 28` (`> 5x` ratio over `-0.04` visited losers & >65% mass under +2.5 prior gap!)
        assert!(
            gumbel_sigma(0.18, 1) > 0.45 && gumbel_sigma(0.18, 1) < 0.85,
            "Phase-0 gumbel_sigma(0.18, 1) must be gentle; got {}",
            gumbel_sigma(0.18, 1)
        );
        let max_v = 28u32;
        let mut logits = [-2.5f32; 64];
        logits[0] = gumbel_sigma(0.18, max_v);
        for l in logits.iter_mut().skip(1).take(15) {
            *l = gumbel_sigma(-0.04, max_v);
        }
        let lmax = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let exps: Vec<f32> = logits.iter().map(|&l| (l - lmax).exp()).collect();
        let sum_e: f32 = exps.iter().sum();
        let p_best = exps[0] / sum_e;
        let p_unvisited: f32 = exps[16..].iter().sum::<f32>() / sum_e;
        assert!(
            exps[0] / exps[1] > 4.5 && p_best > 0.20 && p_unvisited < 0.25,
            "calibrated gumbel_sigma failed: ratio={:.2}, best={p_best:.3}, unvis={p_unvisited:.3}",
            exps[0] / exps[1]
        );

        // 3. `[CRITICAL-2]` `active_obs_hash` Option framing prevents `(Some(C), None)` aliasing `(None, Some(C))`!
        let mut h_a = st.clone();
        h_a.last_placed_coord = Some(HexCoord::new(1, -1));
        h_a.primary_triggered_hex = None;
        let mut h_b = st.clone();
        h_b.last_placed_coord = None;
        h_b.primary_triggered_hex = Some(HexCoord::new(1, -1));
        assert_ne!(
            active_obs_hash(&h_a),
            active_obs_hash(&h_b),
            "Swapped optional coord fields MUST NOT alias in active_obs_hash!"
        );

        // 4. `[CRITICAL-3]` Encoder `PlayCard` `out[80..87, 93, 95]` & `evaluate_leaf_in_ws` exact parity!
        let net = SoloFastNet::deterministic_random(4242);
        let rf = encode_solo_rule_features(&st.config);
        let rc = net.prepare_rule_cache(&rf);
        let mut ws = SoloFastWorkspace::new();
        let (inp_direct, acts_direct) = encode_solo_state_and_actions(&st, &cap64);
        let (inp_into, k_into) =
            encode_solo_state_and_actions_into(&st, &cap64, &rc.rule_feat, &mut ws.leaf_actions);
        assert_eq!(inp_direct, inp_into);
        assert_eq!(k_into, cap64.len());
        let ev_direct = net.evaluate_with_logits(&inp_direct, &acts_direct);
        let ev_ws = net.evaluate_leaf_in_ws(&inp_into, k_into, &rc, &mut ws);
        assert!((ev_direct.val_z - ev_ws.val_z).abs() < 1e-5);
        assert!((ev_direct.val_pwin - ev_ws.val_pwin).abs() < 1e-5);
        for (a, b) in ev_direct.logits.iter().zip(&ev_ws.logits) {
            assert!((a - b).abs() < 1e-4, "leaf_ws SIMD logit drift {a} vs {b}");
        }

        // 5. Audit Loop 7 `[CRITICAL-1]` & `[CRITICAL-4]`: `STATE_DIM[192..208]` MUST preserve
        //    100% of `sec_mask` (zero clobbering!), and `WatchmanSpotlight` `stashed_this_turn`
        //    MUST NOT alias in `active_obs_hash` and `STATE_DIM[164..166]` MUST stay `0.0`!
        let feat_pt = encode_solo_state_features(&st);
        let ArchetypeState::PatronTour(pt) = &st.mode else {
            panic!("expected PatronTour");
        };
        let tp_id = pt.taste_persona.expect("taste_persona");
        let tp_mask = st.card(tp_id).power_mask();
        for p in labyrinth_rules::types::Power::ALL {
            let expected = f32::from((tp_mask & p.bit()) != 0);
            assert_eq!(
                feat_pt[192 + p.index()],
                expected,
                "STATE_DIM[192..208] sec_mask clobbered on PatronTour power {p:?}!"
            );
        }

        let mut w_cfg = SoloConfig::no_honor_baseline();
        w_cfg.common.charm_command = labyrinth_solo::config::CharmCommandTreatment::VerbatimPawn;
        if let SoloArchetypeConfig::NoHonorAmongThieves { sub_mode, .. } = &mut w_cfg.archetype {
            *sub_mode = labyrinth_solo::config::HeistSubMode::WatchmanSpotlight;
        }
        let mut s_w0 =
            labyrinth_solo::create_solo_game("v7-watchman-hash", w_cfg, cards).expect("watchman");
        let feat_w = encode_solo_state_features(&s_w0);
        assert_eq!(feat_w[164], 0.0, "WatchmanSpotlight escapes_remaining must be 0.0");
        assert_eq!(feat_w[165], 0.0, "WatchmanSpotlight lives must be 0.0");
        let mut s_w1 = s_w0.clone();
        if let ArchetypeState::NoHonor(nh) = &mut s_w1.mode {
            nh.stashed_this_turn = true;
        }
        assert_ne!(
            active_obs_hash(&s_w0),
            active_obs_hash(&s_w1),
            "WatchmanSpotlight stashed_this_turn MUST NOT alias in active_obs_hash!"
        );
        if let ArchetypeState::NoHonor(nh) = &mut s_w0.mode {
            nh.haul.push(nh.vault_slots[0].take().expect("v0"));
        }
        let feat_w_haul = encode_solo_state_features(&s_w0);
        let ArchetypeState::NoHonor(nh) = &s_w0.mode else {
            panic!("expected NoHonor");
        };
        let haul_m = s_w0.card(nh.haul[0]).power_mask();
        for p in labyrinth_rules::types::Power::ALL {
            let expected = f32::from((haul_m & p.bit()) != 0);
            assert_eq!(
                feat_w_haul[192 + p.index()],
                expected,
                "STATE_DIM[192..208] haul sec_mask clobbered on WatchmanSpotlight power {p:?}!"
            );
        }
    }

    #[test]
    fn solo_v7_full_k_shrinkage_and_mid_move_collision_guardrails() {
        let (cards, _) =
            default_canonical_deck("solo-v7-guard", DeckGenerationConfig::default()).expect("deck");

        // 1. Full-K Empirical-Bayes shrinkage warmstart teacher covers ALL legal actions (zero 52-action cliff!).
        let st = labyrinth_solo::create_solo_game(
            "v7-fullk",
            SoloConfig::shadow_hunt_baseline(),
            cards.clone(),
        )
        .expect("shadow");
        let mut st_play = st.clone();
        if matches!(st_play.phase, labyrinth_solo::types::SoloPhase::ChooseTurnOrder) {
            labyrinth_solo::apply_action_mut(
                &mut st_play,
                labyrinth_solo::types::SoloAction::ChooseTurnOrder { play_first: true },
            )
            .expect("play first");
        }
        let legal = labyrinth_solo::get_legal_actions(&st_play, MAX_CANDIDATE_ACTIONS);
        assert!(legal.len() > 20, "expected large PlayCard legal set, got {}", legal.len());
        let mut rng = labyrinth_solo::types::SplitMix64::new(1234);
        let dec = choose_action_with_q_policy_sims(&st_play, 32, 14, 1.2, &mut rng);
        assert_eq!(
            dec.policy.len(),
            legal.len(),
            "Full-K shrinkage warmstart teacher MUST emit probabilities over all K legal actions!"
        );
        let p_sum: f32 = dec.policy.iter().map(|&(_, p)| p).sum();
        assert!((p_sum - 1.0).abs() < 1e-4, "policy must sum to 1.0, got {p_sum}");
        assert!(
            dec.policy.iter().all(|&(_, p)| p.is_finite() && p >= 0.0),
            "all probabilities must be finite non-negative"
        );
        // Variance-controlled MCTS-dominant Full-K target (`sqrt(v)` + `T_q=0.11` + `0.85/0.15`):
        // `best_act` must be the true argmax of the teacher distribution (never hijacked by
        // unsearched quick_scores) and carry strong non-uniform mass without noisy spikes.
        let best_p = dec
            .policy
            .iter()
            .find(|x| x.0 == dec.action)
            .map_or(0.0, |x| x.1);
        let max_p = dec
            .policy
            .iter()
            .map(|&(_, p)| p)
            .fold(0.0_f32, f32::max);
        assert!(
            best_p + 1e-6 >= max_p && best_p >= 0.08 && best_p >= 3.0 / (legal.len() as f32),
            "MCTS best_act must be teacher argmax with strong non-uniform mass (best={best_p:.3}, max={max_p:.3}, K={})",
            legal.len()
        );

        // 2. Active-obs hash distinguishes `stall_rotary_move_phases` & `overpay_events`!
        let mut st2 = st_play.clone();
        st2.telemetry.total_move_phases += 1;
        st2.telemetry.stall_rotary_move_phases += 1;
        assert_ne!(
            active_obs_hash(&st_play),
            active_obs_hash(&st2),
            "stall_rotary_move_phases MUST be mixed into active_obs_hash!"
        );
    }
}
