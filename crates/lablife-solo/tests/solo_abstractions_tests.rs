#![allow(clippy::expect_used)]

use lablife_core::{
    DeckGenerationConfig, GameReplay, RULESET_SCHEMA_VERSION, default_canonical_deck, hash_seed_64,
};
use lablife_rules::types::{
    CardDef, DevianceMode, KnowHowMode, LuckMode, PlaymatRimMode, Power, RulesetConfig,
    TurnOrderMode, VoidBehavior,
};
use lablife_solo::config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, DefenseSlot, DualCadence, HunterMotion,
    HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode,
    RulesetToSoloAdapter, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, SoloLuckMode,
    StalkerBountyMode, StrikeSeverity, TwinCollisionRule, UsurperObsession,
};
use lablife_solo::{
    ArchetypeState, SoloEvent, SoloMode, SoloOutcome, SoloPhase, SoloSession, apply_action_mut,
    assert_solo_invariants, create_solo_game, get_legal_actions, solo_target_points,
};
use std::sync::Arc;

fn test_deck() -> Arc<[CardDef]> {
    default_canonical_deck("solo-abstractions-golden", DeckGenerationConfig::default())
        .expect("canonical deck")
        .0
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
fn ruleset_to_solo_adapter_projects_diverse_mp_candidates_and_counts_deltas() {
    // 1. Canonical Open table MP ruleset.
    let open_mp = RulesetConfig::canonical();
    let open_proj = RulesetToSoloAdapter::project_common(&open_mp);
    assert_eq!(open_proj.common.board, BoardGeometry::OpenTable);
    assert_eq!(open_proj.common.defense_slot, DefenseSlot::KnowHow);
    assert_eq!(open_proj.common.luck_mode, SoloLuckMode::DiscardAndDraw);
    assert_eq!(open_proj.common.turn_order, TurnOrderMode::MoveThenPlay);
    assert!(open_proj.has_delta("clock"));
    assert!(open_proj.has_delta("void-behavior"));
    assert!(open_proj.has_delta("hand-size"));

    // 2. Playmat R=3 Full18Loops + KnowHow Sanctuary + Draw2Keep3 + PlayThenMove + Disabled Charm/Command.
    let mut pm18 = RulesetConfig::infinite_playmat();
    pm18.playmat_rim_mode = PlaymatRimMode::Full18Loops;
    pm18.know_how_mode = KnowHowMode::Sanctuary;
    pm18.luck_mode = LuckMode::Draw2Keep3;
    pm18.turn_order_mode = TurnOrderMode::PlayThenMove;
    pm18.greed_chain_limit = Some(1);
    pm18.void_behavior = VoidBehavior::OptionalSwap;
    pm18.initial_hand_size = 3;
    pm18.disabled_powers_mask = Power::Charm.bit() | Power::Command.bit();
    let pm18_proj = RulesetToSoloAdapter::project_common(&pm18);
    assert_eq!(pm18_proj.common.board, BoardGeometry::PlaymatR3Pm18);
    assert_eq!(pm18_proj.common.defense_slot, DefenseSlot::Sanctuary);
    assert_eq!(
        pm18_proj.common.luck_mode,
        SoloLuckMode::Draw2Keep3ReturnBottom
    );
    assert_eq!(pm18_proj.common.turn_order, TurnOrderMode::PlayThenMove);
    assert_eq!(pm18_proj.common.greed_chain_limit, Some(1));
    assert_eq!(
        pm18_proj.common.charm_command,
        CharmCommandTreatment::DeadCharmCommand
    );
    assert_eq!(
        pm18_proj.delta_count(),
        1,
        "only clock should diverge: {:?}",
        pm18_proj.deltas
    );

    // 3. Playmat Half9Loops vs SixLoops fallback, ArenaR2, and custom open radius.
    let mut pm9 = RulesetConfig::infinite_playmat();
    pm9.playmat_rim_mode = PlaymatRimMode::Half9Loops;
    assert_eq!(
        RulesetToSoloAdapter::project_common(&pm9).common.board,
        BoardGeometry::PlaymatR3Pm9
    );
    let mut six = RulesetConfig::infinite_playmat();
    six.playmat_rim_mode = PlaymatRimMode::SixLoops;
    let six_proj = RulesetToSoloAdapter::project_common(&six);
    assert_eq!(six_proj.common.board, BoardGeometry::PlaymatR3Pm9);
    assert!(six_proj.has_delta("board"));

    let mut arena2 = RulesetConfig::canonical();
    arena2.board_radius_limit = Some(2);
    assert_eq!(
        RulesetToSoloAdapter::project_common(&arena2).common.board,
        BoardGeometry::ArenaR2
    );

    let mut open4 = RulesetConfig::canonical();
    open4.board_radius_limit = Some(4);
    let open4_proj = RulesetToSoloAdapter::project_common(&open4);
    assert_eq!(open4_proj.common.board, BoardGeometry::OpenTable);
    assert!(open4_proj.has_delta("board"));

    // 4. Sanctuary hosted on Deviance or Luck emits explicit slot deltas; TopDeckPower maps verbatim.
    let mut dev_sanc = RulesetConfig::canonical();
    dev_sanc.deviance_mode = DevianceMode::Sanctuary;
    dev_sanc.luck_mode = LuckMode::TopDeckPower;
    let dev_proj = RulesetToSoloAdapter::project_common(&dev_sanc);
    assert_eq!(dev_proj.common.defense_slot, DefenseSlot::Sanctuary);
    assert_eq!(dev_proj.common.luck_mode, SoloLuckMode::TopDeckPower);
    assert!(dev_proj.has_delta("defense-slot"));

    let mut luck_sanc = RulesetConfig::canonical();
    luck_sanc.luck_mode = LuckMode::Sanctuary;
    let luck_proj = RulesetToSoloAdapter::project_common(&luck_sanc);
    assert_eq!(luck_proj.common.defense_slot, DefenseSlot::Sanctuary);
    assert!(luck_proj.has_delta("defense-slot"));
    assert!(luck_proj.has_delta("luck-mode"));

    // 5. Partial Charm-only disable + non-CC disable emit explicit deltas.
    let mut partial_disable = RulesetConfig::canonical();
    partial_disable.disabled_powers_mask = Power::Charm.bit() | Power::Brawn.bit();
    let pd_proj = RulesetToSoloAdapter::project_common(&partial_disable);
    assert_eq!(
        pd_proj.common.charm_command,
        CharmCommandTreatment::VerbatimPawn
    );
    assert!(pd_proj.has_delta("charm-command"));
    assert!(pd_proj.has_delta("disabled-powers"));

    // 6. apply_mp_common preserves off-board UsurpersWake validity (ModeVerb instead of VerbatimPawn).
    let adapted_uw =
        RulesetToSoloAdapter::apply_mp_common(&open_mp, &SoloConfig::usurpers_wake_baseline())
            .expect("adapted off-board usurpers wake must validate");
    assert_eq!(
        adapted_uw.common.charm_command,
        CharmCommandTreatment::ModeVerb
    );
    assert_eq!(adapted_uw.common.turn_order, TurnOrderMode::MoveThenPlay);
    assert_eq!(adapted_uw.common.luck_mode, SoloLuckMode::DiscardAndDraw);

    // 7. project_for_config ranks simple PatronTour baseline strictly lower in exception count than loaded v7 configs.
    let pt_proj =
        RulesetToSoloAdapter::project_for_config(&pm18, &SoloConfig::patron_tour_baseline());
    assert!(pt_proj.has_delta("solo-mode"));
    assert!(pt_proj.has_delta("restless-labyrinth"));
    assert!(!pt_proj.has_delta("erosion"));

    let oy_proj =
        RulesetToSoloAdapter::project_for_config(&pm18, &SoloConfig::other_you_baseline());
    assert!(oy_proj.has_delta("twin-constraints"));
    let uw_proj =
        RulesetToSoloAdapter::project_for_config(&pm18, &SoloConfig::usurpers_wake_baseline());
    assert!(uw_proj.has_delta("erosion"));
    assert!(pt_proj.delta_count() < oy_proj.delta_count());

    // 8. Display formatting on SoloRulebookDelta.
    assert!(
        pt_proj.deltas[0]
            .to_string()
            .contains(&format!("{}:", pt_proj.deltas[0].axis))
    );
}

#[test]
fn solo_session_emits_events_and_round_trips_replay_across_all_four_modes() {
    let deck = test_deck();
    for (name, cfg, _digest) in golden_configs() {
        let seed = format!("session-rt-{name}");
        let mut session = SoloSession::new(&seed, cfg.clone(), deck.clone()).expect("new session");
        assert_eq!(session.seed().as_str(), seed);
        assert_eq!(session.outcome(), None);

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
            let act = legal[(pick_rng as usize) % legal.len()];
            let delta = session.apply(act).expect("apply action");
            assert_eq!(delta.is_game_over, session.is_game_over());
        }

        let events: &[SoloEvent] = session.events();
        assert!(
            !events.is_empty(),
            "{name}: expected synthesized SoloEvents"
        );
        for (idx, ev) in events.iter().enumerate() {
            assert_eq!(ev.seq, (idx as u32) + 1);
        }

        let replay: GameReplay<_> = session.to_replay().expect("export replay");
        assert_eq!(replay.ruleset_schema_version, RULESET_SCHEMA_VERSION);
        assert_eq!(replay.player_count, 1);
        assert_eq!(replay.target_points, solo_target_points(&cfg));
        assert_eq!(replay.actions, session.action_log());

        let replayed = SoloSession::replay_from(&replay, cfg.clone(), deck.clone())
            .expect("replay_from round-trip");
        assert_eq!(replayed.state().turn, session.state().turn);
        assert_eq!(replayed.state().phase, session.state().phase);
        assert_eq!(replayed.state().explorer, session.state().explorer);
        assert_eq!(replayed.state().board, session.state().board);
        assert_eq!(replayed.events(), session.events());
        assert_eq!(replayed.action_log(), session.action_log());

        // Negative checks on invalid replay headers.
        let mut bad_players = replay.clone();
        bad_players.player_count = 2;
        assert!(SoloSession::replay_from(&bad_players, cfg.clone(), deck.clone()).is_err());

        let mut bad_version = replay.clone();
        bad_version.ruleset_schema_version = RULESET_SCHEMA_VERSION + 1;
        assert!(SoloSession::replay_from(&bad_version, cfg.clone(), deck.clone()).is_err());

        let mut bad_target = replay;
        bad_target.target_points = solo_target_points(&cfg) + 1;
        assert!(SoloSession::replay_from(&bad_target, cfg, deck.clone()).is_err());
    }
}
