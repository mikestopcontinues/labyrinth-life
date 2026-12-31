#![allow(clippy::expect_used)]

use lablife_core::{
    DeckGenerationConfig, RULESET_SCHEMA_VERSION, default_canonical_deck, hash_seed_64,
};
use lablife_rules::types::{
    CardDef, ChaptersMode, CommandMode, CreativityMode, DevianceMode, FaithMode, FreshHexMode,
    HazardMoveMode, HexCoord, KnowHowMode, LuckMode, MarketMode, PlaymatRimMode, Power,
    RulesetConfig, SanctuaryMode, SideHustleMode, VoidBehavior,
};
use lablife_solo::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence, HunterMotion,
    HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode,
    RulesetToSoloAdapter, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, SoloLuckMode,
    SoloRulebookProjection, StalkerBountyMode, StrikeSeverity, TwinCollisionRule, UsurperObsession,
};
use lablife_solo::{
    ArchetypeState, SoloAction, SoloError, SoloEvent, SoloMode, SoloOutcome, SoloPhase, SoloReplay,
    SoloSession, apply_action_mut, assert_solo_invariants, create_solo_game, get_legal_actions,
    solo_target_points,
};
use std::collections::HashSet;
use std::sync::Arc;

fn test_deck() -> Arc<[CardDef]> {
    default_canonical_deck("solo-abstractions-golden", DeckGenerationConfig::default())
        .expect("canonical deck")
        .0
}

fn assert_unique_axes(proj: &SoloRulebookProjection) {
    let mut seen = HashSet::new();
    for d in &proj.deltas {
        assert!(
            seen.insert(d.axis.as_str()),
            "duplicate delta axis '{}' in {:?}",
            d.axis,
            proj.deltas
        );
    }
}

fn golden_configs() -> Vec<(&'static str, SoloConfig, u64)> {
    let mut oy_v7 = SoloConfig::other_you_baseline();
    oy_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    if let SoloArchetypeConfig::TheOtherYou {
        tether_radius,
        max_sync_gap,
        cadence,
        goal_entries_to_bank,
        goal_quota_each,
        lives,
        choose_lead,
        synergy,
        collision_rule,
        follow_steps,
        zero_death_burn_cards,
        muse_on_bank,
        ..
    } = &mut oy_v7.archetype
    {
        *tether_radius = None;
        *max_sync_gap = None;
        *cadence = DualCadence::Both5;
        *goal_entries_to_bank = 2;
        *goal_quota_each = 4;
        *lives = 4;
        *choose_lead = true;
        *synergy = OtherYouSynergy::TwinSightline;
        *collision_rule = TwinCollisionRule::SwapGoals;
        *follow_steps = 3;
        *zero_death_burn_cards = 2;
        *muse_on_bank = true;
    }

    let mut sh_v7 = SoloConfig::shadow_hunt_baseline();
    sh_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    sh_v7.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        hunger_ambush,
        strike_severity,
        torches,
        target_points,
        goal_entries_to_bank,
        strike_relocation,
        predator_mode,
        open_goal_count,
        stalker_bounty,
        gaze_dare,
        stalker_stun_on_match,
        ..
    } = &mut sh_v7.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::AlwaysOneHexToward;
        *hunger_ambush = false;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *torches = 3;
        *target_points = 11;
        *goal_entries_to_bank = 1;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
        *gaze_dare = true;
        *stalker_stun_on_match = true;
    }

    let mut uw_v7 = SoloConfig::usurpers_wake_baseline();
    uw_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    uw_v7.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        restless_burn_cards,
        obsession,
        ..
    } = &mut uw_v7.archetype
    {
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(5);
        *rival_race_target = Some(5);
        *restless_burn_cards = 2;
        *obsession = UsurperObsession::FixedRedirectDenyStun;
    }

    let mut pt_v7 = SoloConfig::patron_tour_baseline();
    pt_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    if let SoloArchetypeConfig::PatronTour {
        target_points,
        motion,
        scoring,
        taste_persona,
        diva_selfie,
        ..
    } = &mut pt_v7.archetype
    {
        *target_points = 14;
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::DistanceScaled { cap: 3 };
        *taste_persona = true;
        *diva_selfie = true;
    }

    // Golden FNV-1a digests captured against unmodified master (23e72c9) prior to SoloModeHooks refactor.
    vec![
        (
            "other_you_base",
            SoloConfig::other_you_baseline(),
            0xdda8_a814_ea83_b8e5,
        ),
        ("other_you_v7", oy_v7, 0x2b8a_cabd_51a7_f513),
        (
            "shadow_hunt_base",
            SoloConfig::shadow_hunt_baseline(),
            0x6fb8_991d_a652_699d,
        ),
        ("shadow_hunt_v7", sh_v7, 0x2e7d_8542_5a4f_2cd8),
        (
            "usurpers_wake_base",
            SoloConfig::usurpers_wake_baseline(),
            0x0956_6355_d1d0_5db5,
        ),
        ("usurpers_wake_v7", uw_v7, 0x03e2_0ae6_9665_7dac),
        (
            "patron_tour_base",
            SoloConfig::patron_tour_baseline(),
            0x1cda_cd94_d45b_88da,
        ),
        ("patron_tour_v7", pt_v7, 0x5e8d_4cb1_03d0_7b72),
    ]
}

#[test]
fn solo_mode_hooks_preserve_bit_exact_rollouts_across_all_four_crowned_modes() {
    let deck = test_deck();
    for (name, cfg, expected_digest) in golden_configs() {
        let mut combined = String::new();
        for seed_idx in 0..4u64 {
            let seed = format!("golden-{name}-{seed_idx}");
            let mut state = create_solo_game(&seed, cfg.clone(), deck.clone()).expect("create");
            let mut pick_rng = hash_seed_64(&seed);
            for _ in 0..600 {
                if matches!(state.phase, SoloPhase::GameOver { .. }) {
                    break;
                }
                let legal = get_legal_actions(&state, 64);
                assert_ne!(legal, []);
                pick_rng = pick_rng
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let action = legal[(pick_rng as usize) % legal.len()];
                apply_action_mut(&mut state, action).expect("apply");
                assert_solo_invariants(&state);
            }
            let outcome: Option<SoloOutcome> = match state.phase {
                SoloPhase::GameOver { outcome } => Some(outcome),
                SoloPhase::ChooseLead
                | SoloPhase::ChooseTurnOrder
                | SoloPhase::PlayCard { .. }
                | SoloPhase::ChoosePower { .. }
                | SoloPhase::ResolvePower { .. }
                | SoloPhase::Move { .. }
                | SoloPhase::ChooseSwapGoal { .. }
                | SoloPhase::ChooseLuckDiscard { .. } => None,
            };
            let mode_sig = match &state.mode {
                ArchetypeState::OtherYou(oy) => format!(
                    "oy:{}:{}:{}:{}:{}:{}:{}:{}",
                    oy.partner.pos.coord.q,
                    oy.partner.pos.coord.r,
                    oy.hits_a,
                    oy.hits_b,
                    oy.banked_a.len(),
                    oy.banked_b.len(),
                    oy.lives,
                    oy.mentor_triggers
                ),
                ArchetypeState::ShadowHunt(sh) => format!(
                    "sh:{}:{}:{}:{}:{}",
                    sh.points,
                    sh.torches,
                    sh.banked_goals.len(),
                    sh.dares_scored,
                    sh.bounties_scored
                ),
                ArchetypeState::UsurpersWake(uw) => format!(
                    "uw:{}:{}:{}:{}:{}:{}:{}",
                    uw.player_claimed.len(),
                    uw.rival_claimed.len(),
                    uw.hazard_debt,
                    uw.score_points,
                    uw.rival_steals,
                    uw.spotlight_catches,
                    uw.obsession_triggers
                ),
                ArchetypeState::PatronTour(pt) => format!(
                    "pt:{}:{}:{}:{}:{}",
                    pt.points,
                    pt.banked_commissions.len(),
                    pt.vistas_scored,
                    pt.taste_bonuses,
                    pt.diva_selfies
                ),
            };
            let rec = format!(
                "{outcome:?}|t={}|a={}|b={}|d={}|v={}|s={}|e={:?}|{mode_sig}\n",
                state.turn,
                state.telemetry.actions_applied,
                state.board.len(),
                state.telemetry.dead_ends,
                state.telemetry.voids,
                state.telemetry.scoring_entries,
                state.explorer,
            );
            combined.push_str(&rec);
        }
        let actual_digest = hash_seed_64(&combined);
        assert_eq!(
            actual_digest, expected_digest,
            "rollout parity drift for {name}: expected 0x{expected_digest:016x}, got 0x{actual_digest:016x}"
        );
    }
}

#[test]
fn solo_mode_preserves_crowned_encoder_slots() {
    assert_eq!(SoloMode::TheOtherYou.arch_idx(), 0);
    assert_eq!(SoloMode::ShadowHunt.arch_idx(), 1);
    assert_eq!(SoloMode::UsurpersWake.arch_idx(), 4);
    assert_eq!(SoloMode::PatronTour.arch_idx(), 7);
    for cfg in [
        SoloConfig::other_you_baseline(),
        SoloConfig::shadow_hunt_baseline(),
        SoloConfig::usurpers_wake_baseline(),
        SoloConfig::patron_tour_baseline(),
    ] {
        assert_eq!(
            SoloMode::from_config(&cfg.archetype).key(),
            cfg.archetype.key()
        );
    }
}

#[test]
fn ruleset_to_solo_adapter_deduplicates_tracks_all_axes_and_aligns_hints() {
    // 1. Canonical Open table MP ruleset tracks hardcoded solo divergences.
    let open_mp = RulesetConfig::canonical();
    let open_proj = RulesetToSoloAdapter::project_common(&open_mp);
    assert_unique_axes(&open_proj);
    assert_eq!(open_proj.common.board, BoardGeometry::OpenTable);
    assert_eq!(open_proj.common.defense_slot, DefenseSlot::KnowHow);
    assert_eq!(open_proj.common.luck_mode, SoloLuckMode::DiscardAndDraw);
    assert_eq!(
        open_proj.common.turn_order,
        lablife_solo::config::SoloTurnOrderMode::MoveThenPlay
    );
    for expected in [
        "clock",
        "void-behavior",
        "hand-size",
        "optional-power",
        "fresh-hex-mode",
        "goal-swap-mode",
    ] {
        assert!(
            open_proj.has_delta(expected),
            "missing delta '{expected}' in {:?}",
            open_proj.deltas
        );
    }

    // 2. Diverging MP ruleset covering every Wave-A/B & hardcoded solo axis emits zero duplicate axes.
    let mut rich_mp = RulesetConfig::infinite_playmat();
    rich_mp.playmat_rim_mode = PlaymatRimMode::SixLoops;
    rich_mp.board_radius_limit = Some(5);
    rich_mp.know_how_mode = KnowHowMode::RemoveAndDraw;
    rich_mp.deviance_mode = DevianceMode::Sanctuary;
    rich_mp.sanctuary_mode = SanctuaryMode::SelfOnly;
    rich_mp.luck_mode = LuckMode::Draw3Keep3;
    rich_mp.luck_draw_count = 4;
    rich_mp.greed_chain_limit = Some(0);
    rich_mp.greed_reinvention = true;
    rich_mp.hazard_move_mode = HazardMoveMode::Ricochet;
    rich_mp.dead_end_penalty = -2;
    rich_mp.command_mode = CommandMode::HijackScore;
    rich_mp.command_steps = 4;
    rich_mp.chapters_mode = ChaptersMode::Midlife50;
    rich_mp.side_hustle_mode = SideHustleMode::LuckOnly;
    rich_mp.last_lap_finale = true;
    rich_mp.mid_stride_play = true;
    rich_mp.market_mode = MarketMode::Open2;
    rich_mp.creativity_mode = CreativityMode::BoardOrMarket;
    rich_mp.faith_mode = FaithMode::TableGoalFallback;
    rich_mp.disabled_powers_mask = Power::Charm.bit() | Power::Brawn.bit();

    let rich_proj = RulesetToSoloAdapter::project_common(&rich_mp);
    assert_unique_axes(&rich_proj);
    assert_eq!(rich_proj.common.greed_chain_limit, None);
    for axis in [
        "charm-command",
        "disabled-powers",
        "defense-slot",
        "know-how-mode",
        "sanctuary-mode",
        "board",
        "greed-chain-limit",
        "luck-mode",
        "luck-draw-count",
        "hazard-move-mode",
        "hazards-scoring",
        "greed-reinvention",
        "command-mode",
        "command-steps",
        "chapters-mode",
        "side-hustle-mode",
        "last-lap-finale",
        "mid-stride-play",
        "market-mode",
        "creativity-mode",
        "faith-mode",
    ] {
        assert!(rich_proj.has_delta(axis), "missing axis '{axis}'");
    }
    let rich_for_pt =
        RulesetToSoloAdapter::project_for_config(&rich_mp, &SoloConfig::patron_tour_baseline());
    assert_unique_axes(&rich_for_pt);

    // 3. PatronTour uses VoidBehavior::KeepGoal (not OptionalSwap) and omits goal-swap-mode delta.
    let mut keep_goal_mp = RulesetConfig::canonical();
    keep_goal_mp.void_behavior = VoidBehavior::KeepGoal;
    let pt_keep = RulesetToSoloAdapter::project_for_config(
        &keep_goal_mp,
        &SoloConfig::patron_tour_baseline(),
    );
    assert_unique_axes(&pt_keep);
    assert!(!pt_keep.has_delta("void-behavior"));
    assert!(!pt_keep.has_delta("goal-swap-mode"));
    let oy_keep =
        RulesetToSoloAdapter::project_for_config(&keep_goal_mp, &SoloConfig::other_you_baseline());
    assert_unique_axes(&oy_keep);
    assert!(oy_keep.has_delta("void-behavior"));

    // 4. greed_chain_limit: Some(0) is rejected by SoloConfig::validate() and normalized by adapter.
    let mut bad_greed = SoloConfig::patron_tour_baseline();
    bad_greed.common.greed_chain_limit = Some(0);
    assert!(bad_greed.validate().is_err());

    let mut zero_greed_mp = RulesetConfig::canonical();
    zero_greed_mp.greed_chain_limit = Some(0);
    let adapted_uw = RulesetToSoloAdapter::apply_mp_common(
        &zero_greed_mp,
        &SoloConfig::usurpers_wake_baseline(),
    )
    .expect("adapted off-board usurpers wake must normalize Some(0) and keep ModeVerb");
    assert_eq!(adapted_uw.common.greed_chain_limit, None);
    assert_eq!(
        adapted_uw.common.charm_command,
        CharmCommandTreatment::ModeVerb
    );

    // 5. to_mp_ruleset_hint aligns all shared and hardcoded solo axes cleanly across all 4 modes.
    for (_, cfg, _) in golden_configs() {
        let hint = RulesetToSoloAdapter::to_mp_ruleset_hint(&cfg);
        assert!(hint.optional_power);
        assert_eq!(hint.fresh_hex_mode, FreshHexMode::OncePerTurn);
        let proj = RulesetToSoloAdapter::project_for_config(&hint, &cfg);
        assert_unique_axes(&proj);
        for aligned in [
            "optional-power",
            "fresh-hex-mode",
            "goal-swap-mode",
            "void-behavior",
            "hand-size",
            "board",
            "turn-order",
            "luck-mode",
            "defense-slot",
            "greed-chain-limit",
            "hazard-move-mode",
            "hazards-scoring",
            "command-mode",
            "command-steps",
        ] {
            assert!(
                !proj.has_delta(aligned),
                "unexpected drift on '{aligned}' for {}: {:?}",
                cfg.label,
                proj.deltas
            );
        }
    }
}

#[test]
fn solo_session_enforces_legality_and_rejects_corrupt_actions_without_mutation() {
    let deck = test_deck();
    let cfg = SoloConfig::patron_tour_baseline();
    let mut session = SoloSession::new("legality-check", cfg, deck).expect("new session");
    let before_state = session.state().board.clone();
    let before_hand = session.state().hand.clone();
    let card_id = before_hand[0];

    // 1. rotation = 6 must be rejected without mutating session.
    let bad_rot = SoloAction::PlayCard {
        card_id,
        coord: HexCoord::new(2, 0),
        rotation: 6,
    };
    assert!(matches!(
        session.apply(bad_rot),
        Err(SoloError::IllegalAction { .. })
    ));

    // 2. Out-of-bounds / disconnected coord must be rejected.
    let bad_coord = SoloAction::PlayCard {
        card_id,
        coord: HexCoord::new(99, 99),
        rotation: 0,
    };
    assert!(matches!(
        session.apply(bad_coord),
        Err(SoloError::IllegalAction { .. })
    ));

    // 3. PassSealedPlacement while legal placements exist must be rejected.
    assert!(matches!(
        session.apply(SoloAction::PassSealedPlacement),
        Err(SoloError::IllegalAction { .. })
    ));

    // 4. Wrong power action during PlayCard phase must be rejected.
    assert!(matches!(
        session.apply(SoloAction::PowerGusto),
        Err(SoloError::IllegalAction { .. })
    ));
    assert!(matches!(
        session.apply(SoloAction::PowerFizzle),
        Err(SoloError::IllegalAction { .. })
    ));

    assert_eq!(session.state().board, before_state);
    assert_eq!(session.state().hand, before_hand);
    assert_eq!(session.action_log(), []);
    assert_eq!(session.events(), []);

    // Advance legally into ChoosePower -> check illegal ChoosePower rejected.
    let play = session
        .legal_actions(64)
        .into_iter()
        .find(|a| matches!(a, SoloAction::PlayCard { .. }))
        .expect("legal play");
    session.apply(play).expect("apply play");
    assert!(matches!(
        session.state().phase,
        SoloPhase::ChoosePower { .. }
    ));
    let illegal_power = Power::ALL
        .into_iter()
        .find(|&p| {
            !session
                .legal_actions(64)
                .contains(&SoloAction::ChoosePower { power: p })
        })
        .expect("some power not offered");
    assert!(matches!(
        session.apply(SoloAction::ChoosePower {
            power: illegal_power
        }),
        Err(SoloError::IllegalAction { .. })
    ));

    // Drive to GameOver and verify further actions return Err(SoloError::GameOver).
    let mut rng = hash_seed_64("drive-to-gameover");
    for _ in 0..800 {
        if session.is_game_over() {
            break;
        }
        let legal = session.legal_actions(64);
        rng = rng
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        session
            .apply(legal[(rng as usize) % legal.len()])
            .expect("apply legal");
    }
    assert!(session.is_game_over());
    assert!(matches!(
        session.apply(SoloAction::DeclinePower),
        Err(SoloError::GameOver)
    ));
}

#[test]
fn solo_replay_round_trips_through_serde_json_and_validates_envelope() {
    let deck = test_deck();
    for (name, cfg, _digest) in golden_configs() {
        let seed = format!("serde-rt-{name}");
        let mut session = SoloSession::new(&seed, cfg.clone(), deck.clone()).expect("new session");
        let mut pick_rng = hash_seed_64(&seed);
        for _ in 0..80 {
            if session.is_game_over() {
                break;
            }
            let legal = session.legal_actions(64);
            assert_ne!(legal, []);
            pick_rng = pick_rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            session
                .apply(legal[(pick_rng as usize) % legal.len()])
                .expect("apply action");
        }

        let replay = session.to_replay().expect("export SoloReplay");
        let json = serde_json::to_string(&replay).expect("serialize SoloReplay JSON");
        let decoded: SoloReplay = serde_json::from_str(&json).expect("deserialize SoloReplay JSON");
        assert_eq!(decoded, replay);
        assert_eq!(decoded.ruleset_schema_version, RULESET_SCHEMA_VERSION);
        assert_eq!(decoded.target_points, solo_target_points(&cfg));

        let replayed = SoloSession::replay_from(&decoded, deck.clone()).expect("replay_from");
        assert_eq!(replayed.state().turn, session.state().turn);
        assert_eq!(replayed.state().phase, session.state().phase);
        assert_eq!(replayed.state().board, session.state().board);
        assert_eq!(replayed.events(), session.events());
        assert_eq!(replayed.action_log(), session.action_log());

        // Negative serde deserialize tests on tampered envelope fields.
        let mut v: serde_json::Value = serde_json::from_str(&json).expect("parse json value");
        v["rulesetSchemaVersion"] = serde_json::json!(RULESET_SCHEMA_VERSION + 1);
        assert!(serde_json::from_value::<SoloReplay>(v).is_err());

        let mut v2: serde_json::Value = serde_json::from_str(&json).expect("parse json value");
        v2["targetPoints"] = serde_json::json!(solo_target_points(&cfg) + 1);
        assert!(serde_json::from_value::<SoloReplay>(v2).is_err());

        let mut v3: serde_json::Value = serde_json::from_str(&json).expect("parse json value");
        v3["mpRulesetHint"]["turn"]["optionalPower"] = serde_json::json!(false);
        assert!(serde_json::from_value::<SoloReplay>(v3).is_err());

        let mut v4: serde_json::Value = serde_json::from_str(&json).expect("parse json value");
        v4["config"]["common"]["greed_chain_limit"] = serde_json::json!(0);
        assert!(serde_json::from_value::<SoloReplay>(v4).is_err());
    }
}

#[test]
fn solo_session_emits_positive_points_delta_on_turn_rollover_scoring_step() {
    let deck = test_deck();
    let mut found_rollover_score = false;

    for seed_idx in 0..48u32 {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        cfg.common.turn_order = lablife_solo::config::SoloTurnOrderMode::PlayThenMove;
        if let SoloArchetypeConfig::ShadowHunt {
            open_goal_count,
            goal_entries_to_bank,
            target_points,
            ..
        } = &mut cfg.archetype
        {
            *open_goal_count = 3;
            *goal_entries_to_bank = 1;
            *target_points = 30;
        }
        let seed = format!("rollover-score-{seed_idx}");
        let mut session = SoloSession::new(&seed, cfg, deck.clone()).expect("new session");
        let mut rng = hash_seed_64(&seed);

        for _ in 0..200 {
            if session.is_game_over() {
                break;
            }
            let prev_turn = session.state().turn;
            let prev_turn_gained = session.state().turn_score_gained;
            let legal = session.legal_actions(64);
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let act = legal[(rng as usize) % legal.len()];
            let delta = session.apply(act).expect("apply legal");
            let next_turn = session.state().turn;

            let events: &[SoloEvent] = &delta.events;
            for ev in events {
                if next_turn > prev_turn && ev.kind == "score-hex" {
                    assert_eq!(session.state().turn_score_gained, 0);
                    let expected_pos = ev.points_delta.is_some_and(|pd| pd > 0);
                    assert!(
                        expected_pos,
                        "rollover score-hex (prev_turn_gained={prev_turn_gained}) must emit positive points_delta: {ev:?}"
                    );
                    found_rollover_score = true;
                }
            }
        }
        if found_rollover_score {
            break;
        }
    }

    assert!(
        found_rollover_score,
        "expected at least one turn-ending scoring step across 48 ShadowHunt seeds"
    );
}
