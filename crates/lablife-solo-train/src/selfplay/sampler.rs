use super::SOLO_V7_ARCHETYPE_COUNT;
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, DualCadence, ErosionRule, HunterMotion, HunterRelocation,
    OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, ShadowPredatorMode,
    SoloArchetypeConfig, SoloConfig, StalkerBountyMode, StrikeSeverity, TwinCollisionRule,
    UsurperCoupRule, UsurperObsession,
};
use lablife_solo::types::SplitMix64;

/// Canonical 4-mode `solo-v7` crowned Wave-5/5.5 Champions evaluated after every Metal GPU round.
pub fn solo_v7_eval_configs() -> Vec<(u8, SoloConfig)> {
    let mut out = Vec::with_capacity(SOLO_V7_ARCHETYPE_COUNT);

    // 0: Shadow Hunt Crowned R2 Champion (`S5` Bank-Time Stalker Stun + 1-Visit Instant Open Goals + Gaze Dare, t11-d30-l3)
    let mut sh = SoloConfig::shadow_hunt_baseline();
    sh.label = "v7-shadow/r2-s5-1entry-t11-d30-l3".into();
    sh.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    sh.common.restless_labyrinth = true;
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        hunger_ambush,
        strike_severity,
        torches,
        target_points,
        goal_entries_to_bank,
        strike_relocation,
        stalker_signature,
        predator_mode,
        dare_bonus,
        open_goal_count,
        stalker_bounty,
        gaze_dare,
        stalker_stun_on_match,
    } = &mut sh.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::AlwaysOneHexToward;
        *hunger_ambush = false;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *torches = 3;
        *target_points = 11;
        *goal_entries_to_bank = 1;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *stalker_signature = false;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = false;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
        *gaze_dare = true;
        *stalker_stun_on_match = true;
    }
    out.push((0, sh));

    // 1: Auditor's Spotlight Crowned R3 Champion (`R4` Moat-Pause + Restless Burn-2 + Obsession, t12 vs r4, d30)
    let mut uw = SoloConfig::usurpers_wake_baseline();
    uw.label = "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30".into();
    uw.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    uw.common.erosion = ErosionRule::WakeCollapse;
    uw.common.restless_labyrinth = true;
    uw.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    if let SoloArchetypeConfig::UsurpersWake {
        market_width,
        claim_cap_per_turn,
        obsession,
        coup,
        rival_starting_claims,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        restless_burn_cards,
        ..
    } = &mut uw.archetype
    {
        *market_width = 3;
        *claim_cap_per_turn = Some(1);
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::None;
        *rival_starting_claims = 0;
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(12);
        *rival_race_target = Some(4);
        *restless_burn_cards = 2;
    }
    out.push((1, uw));

    // 2: The Grand Tour Crowned R2 Champion (`Panorama + Wandering Diva Selfie + Taste +1`, t14-d30)
    let mut pt = SoloConfig::patron_tour_baseline();
    pt.label = "v7-patron/r2-panorama-diva-taste1-t14-d30".into();
    pt.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    pt.common.restless_labyrinth = true;
    pt.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::PatronTour {
        open_commissions,
        target_points,
        motion,
        scoring,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        diva_selfie,
        ..
    } = &mut pt.archetype
    {
        *open_commissions = 3;
        *target_points = 14;
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::DistanceScaled { cap: 3 };
        *taste_persona = true;
        *taste_bonus_pts = 1;
        *restless_burn_cards = 2;
        *diva_selfie = true;
    }
    out.push((2, pt));

    // 3: Twin Sightline Crowned R2 Champion (`O5` Bank-Time Muse + Zero-Death Goal-Swap + `5/3` + Burn-2, d30)
    let mut oy = SoloConfig::other_you_baseline();
    oy.label = "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30".into();
    oy.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    oy.common.restless_labyrinth = true;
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
        mentor_persona,
        spent_reunion,
        zero_death_burn_cards,
        muse_on_bank,
    } = &mut oy.archetype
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
        *mentor_persona = false;
        *spent_reunion = false;
        *zero_death_burn_cards = 2;
        *muse_on_bank = true;
    }
    out.push((3, oy));

    out
}

/// Strictly stratified 4-mode `solo-v7` Wave-5/5.5 champion sampler (`arch_idx = game_idx % 4`,
/// 25%/mode covering ALL 4 crowned Wave-5/5.5 champions, complete 3-rung ladders, co-finalists,
/// 20% light deck jitter, and 16% Wave-5/5.5 `FiLM` counterfactual ablation calibration!).
pub fn sample_solo_v7_config(round: usize, game_idx: usize) -> (u8, SoloConfig) {
    let arch_idx = (game_idx % SOLO_V7_ARCHETYPE_COUNT) as u8;
    let mut rng = SplitMix64::new(
        0xD1B5_4A32_D192_ED03u64
            .wrapping_add((round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .wrapping_add((game_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)),
    );
    let pick = rng.gen_range_usize(100);
    let mut cfg = match arch_idx {
        0 => sample_shadow_hunt(pick),
        1 => sample_usurpers_wake(pick),
        2 => sample_patron_tour(pick),
        _ => sample_other_you(pick),
    };

    // 20% light deck-size jitter (`±1..2`) for smooth generalization across clock budgets
    if rng.gen_range_usize(100) < 20 {
        let mut jittered = cfg.clone();
        if let ClockCoupling::DeckAsClock { ref mut deck_size } = jittered.common.clock {
            let delta: i16 = match rng.gen_range_usize(4) {
                0 => -2,
                1 => -1,
                2 => 1,
                _ => 2,
            };
            *deck_size = (i16::from(*deck_size) + delta).clamp(24, 40) as u8;
        }
        if jittered.validate().is_ok() {
            cfg = jittered;
        }
    }

    // 16% Wave-5/5.5 counterfactual ablation calibration so FiLM columns stay well-calibrated during
    // paired CRN `#dead-cc` AND signature-mechanic neural ablations!
    let abl_roll = rng.gen_range_usize(100);
    if abl_roll < 16 {
        let mut ablated = cfg.clone();
        if abl_roll < 8 {
            ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
        } else {
            apply_signature_ablation(&mut ablated, arch_idx, abl_roll.is_multiple_of(2));
        }
        if ablated.validate().is_ok() {
            cfg = ablated;
        }
    }

    (arch_idx, cfg)
}

fn sample_shadow_hunt(pick: usize) -> SoloConfig {
    let mut c = SoloConfig::shadow_hunt_baseline();
    c.common.restless_labyrinth = true;
    let (entries, target, deck, torches, s5_stun) = if pick < 65 {
        match pick % 4 {
            0 => (1, 11, 30, 3, true),
            1 => (1, 12, 30, 3, true),
            2 => (1, 10, 30, 3, true),
            _ => (1, 9, 30, 4, false),
        }
    } else if pick < 85 {
        (2, 11, 30, 3, true)
    } else {
        (1, 9, 30, 3, false)
    };
    c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
    if let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        hunter_motion,
        hunger_ambush,
        strike_severity,
        torches: t,
        target_points,
        goal_entries_to_bank,
        strike_relocation,
        stalker_signature,
        predator_mode,
        dare_bonus,
        open_goal_count,
        stalker_bounty,
        gaze_dare,
        stalker_stun_on_match,
    } = &mut c.archetype
    {
        *hunter_count = 1;
        *hunter_motion = HunterMotion::AlwaysOneHexToward;
        *hunger_ambush = false;
        *strike_severity = StrikeSeverity::OneTorchOnly;
        *t = torches;
        *target_points = target;
        *goal_entries_to_bank = entries;
        *strike_relocation = HunterRelocation::StayPutStun1;
        *stalker_signature = false;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = false;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
        *gaze_dare = true;
        *stalker_stun_on_match = s5_stun;
    }
    c
}

fn sample_usurpers_wake(pick: usize) -> SoloConfig {
    let mut c = SoloConfig::usurpers_wake_baseline();
    let (is_wake, win_t, riv_t, deck) = if pick < 75 {
        match pick % 3 {
            0 => (true, 12, 4, 30),
            1 => (true, 12, 5, 30),
            _ => (true, 11, 3, 28),
        }
    } else {
        (false, 11, 6, 32)
    };
    c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    c.common.erosion = if is_wake {
        ErosionRule::WakeCollapse
    } else {
        ErosionRule::None
    };
    c.common.restless_labyrinth = true;
    c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
    if let SoloArchetypeConfig::UsurpersWake {
        market_width,
        claim_cap_per_turn,
        obsession,
        coup,
        rival_starting_claims,
        rival_board_mode,
        auditor_spotlight,
        win_race_target,
        rival_race_target,
        restless_burn_cards,
        ..
    } = &mut c.archetype
    {
        *market_width = 3;
        *claim_cap_per_turn = Some(1);
        *obsession = UsurperObsession::FixedRedirectDenyStun;
        *coup = UsurperCoupRule::None;
        *rival_starting_claims = 0;
        *rival_board_mode = RivalBoardMode::ClockworkAdvanceGapPause;
        *auditor_spotlight = true;
        *win_race_target = Some(win_t);
        *rival_race_target = Some(riv_t);
        *restless_burn_cards = 2;
    }
    c
}

fn sample_patron_tour(pick: usize) -> SoloConfig {
    let mut c = SoloConfig::patron_tour_baseline();
    c.common.restless_labyrinth = true;
    c.common.erosion = ErosionRule::None;
    let (target, deck, diva, taste) = if pick < 65 {
        if pick.is_multiple_of(2) {
            (14, 30, true, true)
        } else {
            (15, 30, true, true)
        }
    } else if pick < 85 {
        if pick.is_multiple_of(2) {
            (13, 30, true, false)
        } else {
            (14, 30, true, false)
        }
    } else {
        (13, 32, false, false)
    };
    c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
    if let SoloArchetypeConfig::PatronTour {
        open_commissions,
        target_points,
        motion,
        scoring,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        diva_selfie,
        ..
    } = &mut c.archetype
    {
        *open_commissions = 3;
        *target_points = target;
        *motion = PatronMotion::WanderingCelebrity;
        *scoring = PatronScoring::DistanceScaled { cap: 3 };
        *taste_persona = taste;
        *taste_bonus_pts = 1;
        *restless_burn_cards = 2;
        *diva_selfie = diva;
    }
    c
}

fn sample_other_you(pick: usize) -> SoloConfig {
    let mut c = SoloConfig::other_you_baseline();
    c.common.restless_labyrinth = true;
    let (coll, burn, lives, deck, muse) = if pick < 65 {
        match pick % 3 {
            0 => (TwinCollisionRule::SwapGoals, 2, 4, 30, true),
            1 => (TwinCollisionRule::SwapGoals, 2, 4, 29, true),
            _ => (TwinCollisionRule::SwapGoals, 2, 4, 31, true),
        }
    } else if pick < 85 {
        (TwinCollisionRule::SwapGoals, 1, 4, 34, false)
    } else {
        (TwinCollisionRule::LoseLife, 0, 3, 32, true)
    };
    c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
    if let SoloArchetypeConfig::TheOtherYou {
        tether_radius,
        max_sync_gap,
        cadence,
        goal_entries_to_bank,
        goal_quota_each,
        lives: lv,
        choose_lead,
        synergy,
        collision_rule,
        follow_steps,
        mentor_persona,
        spent_reunion,
        zero_death_burn_cards,
        muse_on_bank,
    } = &mut c.archetype
    {
        *tether_radius = None;
        *max_sync_gap = None;
        *cadence = DualCadence::Both5;
        *goal_entries_to_bank = 2;
        *goal_quota_each = 4;
        *lv = lives;
        *choose_lead = true;
        *synergy = OtherYouSynergy::TwinSightline;
        *collision_rule = coll;
        *follow_steps = 3;
        *mentor_persona = false;
        *spent_reunion = false;
        *zero_death_burn_cards = burn;
        *muse_on_bank = muse;
    }
    c
}

fn apply_signature_ablation(ablated: &mut SoloConfig, arch_idx: u8, alt_bit: bool) {
    match arch_idx {
        0 => {
            if let SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match,
                gaze_dare,
                ..
            } = &mut ablated.archetype
            {
                if alt_bit && *stalker_stun_on_match {
                    *stalker_stun_on_match = false;
                } else {
                    *gaze_dare = false;
                }
            }
        }
        1 => {
            if let SoloArchetypeConfig::UsurpersWake {
                rival_board_mode,
                obsession,
                ..
            } = &mut ablated.archetype
            {
                if alt_bit {
                    *rival_board_mode = RivalBoardMode::ClockworkAdvance;
                } else {
                    *obsession = UsurperObsession::None;
                }
            }
        }
        2 => {
            if let SoloArchetypeConfig::PatronTour {
                diva_selfie,
                taste_persona,
                ..
            } = &mut ablated.archetype
            {
                if alt_bit && *taste_persona {
                    *taste_persona = false;
                } else {
                    *diva_selfie = false;
                }
            }
        }
        _ => {
            if let SoloArchetypeConfig::TheOtherYou {
                muse_on_bank,
                synergy,
                ..
            } = &mut ablated.archetype
            {
                if alt_bit && *muse_on_bank {
                    *muse_on_bank = false;
                } else {
                    *synergy = OtherYouSynergy::None;
                }
            }
        }
    }
}
