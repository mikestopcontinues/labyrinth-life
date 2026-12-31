use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, HunterMotion, RivalBoardMode, SoloArchetypeConfig,
    SoloConfig, StalkerBountyMode, TwinCollisionRule, UsurperObsession,
};

#[test]
fn all_four_crowned_baselines_pass_validation() {
    for (name, cfg) in [
        ("other-you", SoloConfig::other_you_baseline()),
        ("shadow-hunt", SoloConfig::shadow_hunt_baseline()),
        ("usurpers-wake", SoloConfig::usurpers_wake_baseline()),
        ("patron-tour", SoloConfig::patron_tour_baseline()),
    ] {
        assert!(
            cfg.validate().is_ok(),
            "crowned baseline `{name}` must pass validation: {:?}",
            cfg.validate()
        );
    }
}

#[test]
fn common_charm_command_and_clock_guards_reject_invalid_and_accept_boundaries() {
    // 1. VerbatimPawn rejected on off-board UsurpersWake, accepted on on-maze UsurpersWake.
    let mut off_board_verbatim = SoloConfig::usurpers_wake_baseline();
    off_board_verbatim.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    let err = off_board_verbatim
        .validate()
        .expect_err("off-board UsurpersWake must reject VerbatimPawn")
        .to_string();
    assert!(
        err.contains("VerbatimPawn") && err.contains("usurpers-wake"),
        "unexpected err: {err}"
    );

    let mut on_maze_verbatim = off_board_verbatim;
    if let SoloArchetypeConfig::UsurpersWake {
        rival_board_mode, ..
    } = &mut on_maze_verbatim.archetype
    {
        *rival_board_mode = RivalBoardMode::ClockworkAdvance;
    }
    assert!(on_maze_verbatim.validate().is_ok());

    // 2. DeckAsClock requires deck_size >= 6.
    let mut deck_too_small = SoloConfig::other_you_baseline();
    deck_too_small.common.clock = ClockCoupling::DeckAsClock { deck_size: 5 };
    let err = deck_too_small
        .validate()
        .expect_err("deck_size=5 must fail")
        .to_string();
    assert!(err.contains("deck_size must be >= 6"), "got: {err}");

    let mut deck_min = deck_too_small;
    deck_min.common.clock = ClockCoupling::DeckAsClock { deck_size: 6 };
    assert!(deck_min.validate().is_ok());

    // 3. SeparateClock requires clock_turns >= 4.
    let mut clock_too_short = SoloConfig::patron_tour_baseline();
    clock_too_short.common.clock = ClockCoupling::SeparateClock { clock_turns: 3 };
    let err = clock_too_short
        .validate()
        .expect_err("clock_turns=3 must fail")
        .to_string();
    assert!(err.contains("clock_turns must be >= 4"), "got: {err}");

    let mut clock_min = clock_too_short;
    clock_min.common.clock = ClockCoupling::SeparateClock { clock_turns: 4 };
    assert!(clock_min.validate().is_ok());
}

#[test]
fn the_other_you_validation_guards_enforce_bounds_and_persona_reserve() {
    let mutate = |f: fn(&mut SoloConfig)| {
        let mut cfg = SoloConfig::other_you_baseline();
        f(&mut cfg);
        cfg
    };

    for (label, cfg) in [
        (
            "zero entries",
            mutate(|c| {
                if let SoloArchetypeConfig::TheOtherYou {
                    goal_entries_to_bank,
                    ..
                } = &mut c.archetype
                {
                    *goal_entries_to_bank = 0;
                }
            }),
        ),
        (
            "zero quota",
            mutate(|c| {
                if let SoloArchetypeConfig::TheOtherYou {
                    goal_quota_each, ..
                } = &mut c.archetype
                {
                    *goal_quota_each = 0;
                }
            }),
        ),
        (
            "zero lives",
            mutate(|c| {
                if let SoloArchetypeConfig::TheOtherYou { lives, .. } = &mut c.archetype {
                    *lives = 0;
                }
            }),
        ),
    ] {
        let err = cfg
            .validate()
            .expect_err(&format!("{label} must be rejected"))
            .to_string();
        assert!(
            err.contains("TheOtherYou entries, quota, and lives must be >= 1"),
            "{label}: got {err}"
        );
    }

    // `TwinCollisionRule::None` is strictly reserved for `is_control = true` ablation configs.
    let mut non_ctrl_none = SoloConfig::other_you_baseline();
    non_ctrl_none.is_control = false;
    if let SoloArchetypeConfig::TheOtherYou { collision_rule, .. } = &mut non_ctrl_none.archetype {
        *collision_rule = TwinCollisionRule::None;
    }
    let err = non_ctrl_none
        .validate()
        .expect_err("non-control TwinCollisionRule::None must fail")
        .to_string();
    assert!(err.contains("is_control"), "got: {err}");
    let mut ctrl_none = non_ctrl_none;
    ctrl_none.is_control = true;
    assert!(ctrl_none.validate().is_ok());

    for bad_steps in [0u8, 6u8] {
        let mut cfg = SoloConfig::other_you_baseline();
        if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } = &mut cfg.archetype {
            *follow_steps = bad_steps;
        }
        let err = cfg
            .validate()
            .expect_err("bad follow_steps must fail")
            .to_string();
        assert!(err.contains("follow_steps must be 1..=5"), "got: {err}");
    }
    for ok_steps in [1u8, 5u8] {
        let mut cfg = SoloConfig::other_you_baseline();
        if let SoloArchetypeConfig::TheOtherYou { follow_steps, .. } = &mut cfg.archetype {
            *follow_steps = ok_steps;
        }
        assert!(cfg.validate().is_ok());
    }

    // Both mentor_persona and muse_on_bank require DeckAsClock with deck_size <= 70.
    for use_muse in [false, true] {
        let with_persona = |clock: ClockCoupling| {
            let mut cfg = SoloConfig::other_you_baseline();
            cfg.common.clock = clock;
            if let SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                ..
            } = &mut cfg.archetype
            {
                if use_muse {
                    *muse_on_bank = true;
                } else {
                    *mentor_persona = true;
                }
            }
            cfg
        };
        let err_sep = with_persona(ClockCoupling::SeparateClock { clock_turns: 10 })
            .validate()
            .expect_err("persona with SeparateClock must fail")
            .to_string();
        assert!(
            err_sep.contains("TheOtherYou Persona requires DeckAsClock"),
            "got: {err_sep}"
        );

        let err_big = with_persona(ClockCoupling::DeckAsClock { deck_size: 71 })
            .validate()
            .expect_err("persona with deck_size=71 must fail")
            .to_string();
        assert!(err_big.contains("deck_size <= 70"), "got: {err_big}");

        assert!(
            with_persona(ClockCoupling::DeckAsClock { deck_size: 70 })
                .validate()
                .is_ok()
        );
    }
}

#[test]
fn shadow_hunt_validation_guards_enforce_bounds_bounty_pathfollow_and_persona_reserve() {
    for bad_hunters in [0u8, 3u8] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt { hunter_count, .. } = &mut cfg.archetype {
            *hunter_count = bad_hunters;
        }
        let err = cfg
            .validate()
            .expect_err("bad hunter_count must fail")
            .to_string();
        assert!(err.contains("hunter_count must be 1 or 2"), "got: {err}");
    }
    for ok_hunters in [1u8, 2u8] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt { hunter_count, .. } = &mut cfg.archetype {
            *hunter_count = ok_hunters;
        }
        assert!(cfg.validate().is_ok());
    }

    for bad_goals in [0u8, 4u8] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt {
            open_goal_count, ..
        } = &mut cfg.archetype
        {
            *open_goal_count = bad_goals;
        }
        let err = cfg
            .validate()
            .expect_err("bad open_goal_count must fail")
            .to_string();
        assert!(err.contains("open_goal_count must be 1..=3"), "got: {err}");
    }
    for ok_goals in [1u8, 3u8] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt {
            open_goal_count, ..
        } = &mut cfg.archetype
        {
            *open_goal_count = ok_goals;
        }
        assert!(cfg.validate().is_ok());
    }

    // stalker_bounty requires stalker_signature OR stalker_stun_on_match.
    for bounty in [StalkerBountyMode::AnyBank, StalkerBountyMode::DareOnly] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt { stalker_bounty, .. } = &mut cfg.archetype {
            *stalker_bounty = bounty;
        }
        let err = cfg
            .validate()
            .expect_err("stalker_bounty without Stalker Persona must fail")
            .to_string();
        assert!(
            err.contains("stalker_bounty requires a Stalker Persona"),
            "got: {err}"
        );

        let mut ok_sig = cfg.clone();
        if let SoloArchetypeConfig::ShadowHunt {
            stalker_signature, ..
        } = &mut ok_sig.archetype
        {
            *stalker_signature = true;
        }
        assert!(ok_sig.validate().is_ok());

        let mut ok_stun = cfg;
        if let SoloArchetypeConfig::ShadowHunt {
            stalker_stun_on_match,
            ..
        } = &mut ok_stun.archetype
        {
            *stalker_stun_on_match = true;
        }
        assert!(ok_stun.validate().is_ok());
    }

    // PathFollow quiet_steps / surge_steps >= 1.
    for motion in [
        HunterMotion::PathFollow {
            quiet_steps: 0,
            surge_steps: 4,
        },
        HunterMotion::PathFollow {
            quiet_steps: 3,
            surge_steps: 0,
        },
    ] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt { hunter_motion, .. } = &mut cfg.archetype {
            *hunter_motion = motion;
        }
        let err = cfg
            .validate()
            .expect_err("zero PathFollow steps must fail")
            .to_string();
        assert!(err.contains("PathFollow steps must be >= 1"), "got: {err}");
    }

    // torches, target_points, goal_entries_to_bank >= 1.
    for (torches_v, target_v, entries_v) in [(0, 18, 3), (3, 0, 3), (3, -2, 3), (3, 18, 0)] {
        let mut cfg = SoloConfig::shadow_hunt_baseline();
        if let SoloArchetypeConfig::ShadowHunt {
            torches,
            target_points,
            goal_entries_to_bank,
            ..
        } = &mut cfg.archetype
        {
            *torches = torches_v;
            *target_points = target_v;
            *goal_entries_to_bank = entries_v;
        }
        let err = cfg
            .validate()
            .expect_err("invalid torches/target/entries must fail")
            .to_string();
        assert!(
            err.contains("ShadowHunt torches, target_points, and entries must be >= 1"),
            "got: {err}"
        );
    }

    // Stalker Persona (signature or stun_on_match) requires DeckAsClock with deck_size <= 70.
    for use_stun in [false, true] {
        let with_stalker = |clock: ClockCoupling| {
            let mut cfg = SoloConfig::shadow_hunt_baseline();
            cfg.common.clock = clock;
            if let SoloArchetypeConfig::ShadowHunt {
                stalker_signature,
                stalker_stun_on_match,
                ..
            } = &mut cfg.archetype
            {
                if use_stun {
                    *stalker_stun_on_match = true;
                } else {
                    *stalker_signature = true;
                }
            }
            cfg
        };
        let err_sep = with_stalker(ClockCoupling::SeparateClock { clock_turns: 12 })
            .validate()
            .expect_err("Stalker Persona with SeparateClock must fail")
            .to_string();
        assert!(
            err_sep.contains("ShadowHunt Stalker Persona requires DeckAsClock"),
            "got: {err_sep}"
        );
        let err_big = with_stalker(ClockCoupling::DeckAsClock { deck_size: 71 })
            .validate()
            .expect_err("Stalker Persona with deck_size=71 must fail")
            .to_string();
        assert!(err_big.contains("deck_size <= 70"), "got: {err_big}");
        assert!(
            with_stalker(ClockCoupling::DeckAsClock { deck_size: 70 })
                .validate()
                .is_ok()
        );
    }
}

#[test]
fn usurpers_wake_validation_guards_enforce_bounds_spotlight_races_and_persona_reserve() {
    for bad_burn in [0u8, 4u8] {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake {
            restless_burn_cards,
            ..
        } = &mut cfg.archetype
        {
            *restless_burn_cards = bad_burn;
        }
        let err = cfg
            .validate()
            .expect_err("bad restless_burn_cards must fail")
            .to_string();
        assert!(
            err.contains("restless_burn_cards must be 1..=3"),
            "got: {err}"
        );
    }

    for bad_width in [1u8, 6u8] {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake { market_width, .. } = &mut cfg.archetype {
            *market_width = bad_width;
        }
        let err = cfg
            .validate()
            .expect_err("bad market_width must fail")
            .to_string();
        assert!(err.contains("market_width must be 2..=5"), "got: {err}");
    }
    for ok_width in [2u8, 5u8] {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake { market_width, .. } = &mut cfg.archetype {
            *market_width = ok_width;
        }
        assert!(cfg.validate().is_ok());
    }

    for bad_target in [0i16, -3i16] {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake { net_target, .. } = &mut cfg.archetype {
            *net_target = bad_target;
        }
        let err = cfg
            .validate()
            .expect_err("non-positive net_target must fail")
            .to_string();
        assert!(err.contains("net_target must be >= 1"), "got: {err}");
    }

    {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake {
            rival_starting_claims,
            ..
        } = &mut cfg.archetype
        {
            *rival_starting_claims = 5;
        }
        let err = cfg
            .validate()
            .expect_err("rival_starting_claims=5 must fail")
            .to_string();
        assert!(
            err.contains("rival_starting_claims must be <= 4"),
            "got: {err}"
        );
    }

    // auditor_spotlight requires an on-maze rival_board_mode.
    {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake {
            auditor_spotlight, ..
        } = &mut cfg.archetype
        {
            *auditor_spotlight = true;
        }
        let err = cfg
            .validate()
            .expect_err("auditor_spotlight with OffBoardMarket must fail")
            .to_string();
        assert!(
            err.contains("auditor_spotlight requires an on-maze rival_board_mode"),
            "got: {err}"
        );

        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &mut cfg.archetype
        {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        assert!(cfg.validate().is_ok());
    }

    // win_race_target and rival_race_target must be >= 1 when Some.
    {
        let mut cfg = SoloConfig::usurpers_wake_baseline();
        if let SoloArchetypeConfig::UsurpersWake {
            win_race_target, ..
        } = &mut cfg.archetype
        {
            *win_race_target = Some(0);
        }
        let err = cfg
            .validate()
            .expect_err("win_race_target=Some(0) must fail")
            .to_string();
        assert!(err.contains("win_race_target must be >= 1"), "got: {err}");

        if let SoloArchetypeConfig::UsurpersWake {
            win_race_target,
            rival_race_target,
            ..
        } = &mut cfg.archetype
        {
            *win_race_target = Some(1);
            *rival_race_target = Some(0);
        }
        let err = cfg
            .validate()
            .expect_err("rival_race_target=Some(0) must fail")
            .to_string();
        assert!(err.contains("rival_race_target must be >= 1"), "got: {err}");

        if let SoloArchetypeConfig::UsurpersWake {
            rival_race_target, ..
        } = &mut cfg.archetype
        {
            *rival_race_target = Some(1);
        }
        assert!(cfg.validate().is_ok());
    }

    // obsession != None OR rival_starting_claims > 0 requires DeckAsClock with deck_size <= 70.
    for mode in ["obsession-living", "obsession-fixed", "handicap-claims"] {
        let build = |clock: ClockCoupling| {
            let mut cfg = SoloConfig::usurpers_wake_baseline();
            cfg.common.clock = clock;
            if let SoloArchetypeConfig::UsurpersWake {
                obsession,
                rival_starting_claims,
                ..
            } = &mut cfg.archetype
            {
                match mode {
                    "obsession-living" => *obsession = UsurperObsession::LivingObsession,
                    "obsession-fixed" => *obsession = UsurperObsession::FixedRedirectDenyStun,
                    _ => *rival_starting_claims = 4,
                }
            }
            cfg
        };
        let err_sep = build(ClockCoupling::SeparateClock { clock_turns: 12 })
            .validate()
            .expect_err("Persona/handicap with SeparateClock must fail")
            .to_string();
        assert!(
            err_sep.contains("UsurpersWake Persona/handicap requires DeckAsClock"),
            "{mode}: got {err_sep}"
        );
        let err_big = build(ClockCoupling::DeckAsClock { deck_size: 71 })
            .validate()
            .expect_err("Persona/handicap with deck_size=71 must fail")
            .to_string();
        assert!(err_big.contains("deck_size <= 70"), "{mode}: got {err_big}");
        assert!(
            build(ClockCoupling::DeckAsClock { deck_size: 70 })
                .validate()
                .is_ok()
        );
    }
}

#[test]
fn patron_tour_validation_guards_enforce_bounds_and_taste_persona_reserve() {
    for bad_comm in [0u8, 6u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            open_commissions, ..
        } = &mut cfg.archetype
        {
            *open_commissions = bad_comm;
        }
        let err = cfg
            .validate()
            .expect_err("bad open_commissions must fail")
            .to_string();
        assert!(err.contains("open_commissions must be 1..=5"), "got: {err}");
    }
    for ok_comm in [1u8, 5u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            open_commissions, ..
        } = &mut cfg.archetype
        {
            *open_commissions = ok_comm;
        }
        assert!(cfg.validate().is_ok());
    }

    for bad_target in [0i16, -4i16] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour { target_points, .. } = &mut cfg.archetype {
            *target_points = bad_target;
        }
        let err = cfg
            .validate()
            .expect_err("non-positive target_points must fail")
            .to_string();
        assert!(err.contains("target_points must be >= 1"), "got: {err}");
    }

    for bad_bonus in [0u8, 4u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            taste_bonus_pts, ..
        } = &mut cfg.archetype
        {
            *taste_bonus_pts = bad_bonus;
        }
        let err = cfg
            .validate()
            .expect_err("bad taste_bonus_pts must fail")
            .to_string();
        assert!(err.contains("taste_bonus_pts must be 1..=3"), "got: {err}");
    }
    for ok_bonus in [1u8, 3u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            taste_bonus_pts, ..
        } = &mut cfg.archetype
        {
            *taste_bonus_pts = ok_bonus;
        }
        assert!(cfg.validate().is_ok());
    }

    for bad_burn in [0u8, 5u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            restless_burn_cards,
            ..
        } = &mut cfg.archetype
        {
            *restless_burn_cards = bad_burn;
        }
        let err = cfg
            .validate()
            .expect_err("bad restless_burn_cards must fail")
            .to_string();
        assert!(
            err.contains("restless_burn_cards must be 1..=4"),
            "got: {err}"
        );
    }
    for ok_burn in [1u8, 4u8] {
        let mut cfg = SoloConfig::patron_tour_baseline();
        if let SoloArchetypeConfig::PatronTour {
            restless_burn_cards,
            ..
        } = &mut cfg.archetype
        {
            *restless_burn_cards = ok_burn;
        }
        assert!(cfg.validate().is_ok());
    }

    // taste_persona requires DeckAsClock with deck_size <= 70.
    let with_taste = |clock: ClockCoupling| {
        let mut cfg = SoloConfig::patron_tour_baseline();
        cfg.common.clock = clock;
        if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut cfg.archetype {
            *taste_persona = true;
        }
        cfg
    };
    let err_sep = with_taste(ClockCoupling::SeparateClock { clock_turns: 12 })
        .validate()
        .expect_err("taste_persona with SeparateClock must fail")
        .to_string();
    assert!(
        err_sep.contains("PatronTour taste_persona requires DeckAsClock"),
        "got: {err_sep}"
    );
    let err_big = with_taste(ClockCoupling::DeckAsClock { deck_size: 71 })
        .validate()
        .expect_err("taste_persona with deck_size=71 must fail")
        .to_string();
    assert!(err_big.contains("deck_size <= 70"), "got: {err_big}");
    assert!(
        with_taste(ClockCoupling::DeckAsClock { deck_size: 70 })
            .validate()
            .is_ok()
    );
}
