use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, DualCadence, ErosionRule, HunterMotion,
    HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode,
    ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, StalkerBountyMode, StrikeSeverity,
    TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};

/// Paired CRN ablation specification: `(base_config, ablated_config, ablation_kind)`.
pub struct AblationPair {
    pub base_label: String,
    pub ablated: SoloConfig,
    pub kind: String,
}

/// Wave-5 `8.00+` Unified 1P BGG Breakthrough Matrix (21 configs + 26 matched 120-card CRN ablations):
/// 1. **The Grand Tour (5 cells):** Progressive 3-rung Panorama+Diva ladder — R1 Cozy (`t13-d32`),
///    re-centered R2 Zero-Taste (`t13`/`t14-d30`), centered R2 Taste+1 (`t14-d30`), R3 Virtuoso Taste+1 (`t15-d30`).
/// 2. **Shadow Hunt (6 cells):** Cozy R1 (`l4`), re-centered `S3+S2` 1-visit Instant Gaze Dare (`t9/t10/t11-d30`),
///    plus **`S5` Zero-Lookup Bank-Time Stalker Stun-on-Match** (2-entry `t11` & 1-entry `t10`).
/// 3. **Auditor's Spotlight (5 cells):** **`R4` Restless Burn-2** curing `4.6%` Wake Moat-Pause stall +
///    live Rival race (`r5`/`r4`/`r3`) + R1 Cozy Intact Burn-2.
/// 4. **The Other You / Twin Sightline (5 cells):** Locked `5-Lead / 3-Follow` (`82.5%` H2H), re-centered
///    Zero-Death `SwapGoals` (`d34-burn1`, `d32-burn1`, `d32-burn2`), plus **`O5` Zero-Lookup Bank-Time Twin Muse**
///    (Zero-Death `d32-burn1` & 3-Lives `d32-l3`).
pub fn build_wave5_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::with_capacity(21);
    let mut ablations = Vec::with_capacity(26);

    // ---- Stack 1: The Grand Tour — Progressive 3-Rung Panorama + Diva Ladder (5 cells) ----
    let pt5_mk = |lbl: &str, diva: bool, taste: bool, target: i16, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
        if let SoloArchetypeConfig::PatronTour {
            open_commissions,
            target_points,
            motion,
            scoring,
            taste_persona,
            taste_bonus_pts,
            restless_burn_cards,
            diva_selfie,
        } = &mut c.archetype
        {
            *open_commissions = 3;
            *target_points = target;
            *motion = PatronMotion::WanderingCelebrity;
            *scoring = PatronScoring::DistanceScaled { cap: 4 };
            *taste_persona = taste;
            *taste_bonus_pts = 1;
            *restless_burn_cards = 2;
            *diva_selfie = diva;
        }
        c
    };
    cfgs.push(pt5_mk("w5-patron/r1-panorama-cozy-t13-d32", false, false, 13, 32));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-notaste-t13-d30", true, false, 13, 30));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-notaste-t14-d30", true, false, 14, 30));
    cfgs.push(pt5_mk("w5-patron/r2-panorama-diva-taste1-t14-d30", true, true, 14, 30));
    cfgs.push(pt5_mk("w5-patron/r3-panorama-diva-taste1-t15-d30", true, true, 15, 30));

    // ---- Stack 2: Shadow Hunt — Cozy R1 + S3+S2 Re-Centered + S5 Bank-Time Stalker Stun (6 cells) ----
    let sh5_mk = |lbl: &str,
                  entries: u8,
                  target: i16,
                  deck: u8,
                  torches: u8,
                  s5_stun: bool|
     -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
    };
    cfgs.push(sh5_mk("w5-shadow/r1-s3-cozy-t10-d30-l4", 2, 10, 30, 4, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t9-d30-l3", 1, 9, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t10-d30-l3", 1, 10, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s3-s2-1entry-t11-d30-l3", 1, 11, 30, 3, false));
    cfgs.push(sh5_mk("w5-shadow/s5-stalker-stun-2entry-t11-d30-l3", 2, 11, 30, 3, true));
    cfgs.push(sh5_mk("w5-shadow/s5-stalker-stun-1entry-t10-d30-l3", 1, 10, 30, 3, true));

    // ---- Stack 3: Auditor's Spotlight — R4 Burn-2 Anti-Stall + Live Rival Race (5 cells) ----
    let riv5_mk = |lbl: &str,
                   board_mode: RivalBoardMode,
                   erosion: ErosionRule,
                   win_t: u8,
                   riv_t: u8,
                   deck: u8|
     -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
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
            *rival_board_mode = board_mode;
            *auditor_spotlight = true;
            *win_race_target = Some(win_t);
            *rival_race_target = Some(riv_t);
            *restless_burn_cards = 2;
        }
        c
    };
    cfgs.push(riv5_mk(
        "w5-rival/r1-intact-cozy-burn2-t11-r6-d32",
        RivalBoardMode::ClockworkAdvance,
        ErosionRule::None,
        11,
        6,
        32,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r5-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        5,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r4-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        4,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t12-r3-d30",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        12,
        3,
        30,
    ));
    cfgs.push(riv5_mk(
        "w5-rival/r4-moatpause-burn2-t11-r3-d28",
        RivalBoardMode::ClockworkAdvanceGapPause,
        ErosionRule::WakeCollapse,
        11,
        3,
        28,
    ));

    // ---- Stack 4: Twin Sightline (Locked 5/3) — Re-Centered Zero-Death + O5 Bank-Time Twin Muse (5 cells) ----
    let oy5_mk = |lbl: &str,
                  coll: TwinCollisionRule,
                  zero_death_burn: u8,
                  lives: u8,
                  deck: u8,
                  muse: bool|
     -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
            *zero_death_burn_cards = zero_death_burn;
            *muse_on_bank = muse;
        }
        c
    };
    cfgs.push(oy5_mk("w5-orbit/r1-zerodeath-53-burn1-d34", TwinCollisionRule::SwapGoals, 1, 4, 34, false));
    cfgs.push(oy5_mk("w5-orbit/r2-zerodeath-53-burn1-d32", TwinCollisionRule::SwapGoals, 1, 4, 32, false));
    cfgs.push(oy5_mk("w5-orbit/r2-zerodeath-53-burn2-d32", TwinCollisionRule::SwapGoals, 2, 4, 32, false));
    cfgs.push(oy5_mk("w5-orbit/o5-muse-zerodeath-53-burn1-d32", TwinCollisionRule::SwapGoals, 1, 4, 32, true));
    cfgs.push(oy5_mk("w5-orbit/o5-muse-lives-53-d32-l3", TwinCollisionRule::LoseLife, 0, 3, 32, true));

    // Matched 120-card CRN `#dead-cc` ablation on EVERY Wave-5 cell!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 5 Targeted Signature-Mechanic CRN Ablations (all collision-free with base cells!)
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-patron/r2-panorama-diva-notaste-t13-d30")
        .cloned()
    {
        c.label = "w5-patron/r2-panorama-diva-notaste-t13-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-patron/r2-panorama-diva-notaste-t13-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-patron/r3-panorama-diva-taste1-t15-d30")
        .cloned()
    {
        c.label = "w5-patron/r3-panorama-diva-taste1-t15-d30#no-taste".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut c.archetype {
            *taste_persona = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-patron/r3-panorama-diva-taste1-t15-d30".into(),
            ablated: c,
            kind: "no-taste-persona".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3")
        .cloned()
    {
        c.label = "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3#no-stalker-stun".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt {
            stalker_stun_on_match,
            ..
        } = &mut c.archetype
        {
            *stalker_stun_on_match = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-shadow/s5-stalker-stun-2entry-t11-d30-l3".into(),
            ablated: c,
            kind: "no-stalker-stun".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-rival/r4-moatpause-burn2-t12-r4-d30")
        .cloned()
    {
        c.label = "w5-rival/r4-moatpause-burn2-t12-r4-d30#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake {
            rival_board_mode, ..
        } = &mut c.archetype
        {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "w5-rival/r4-moatpause-burn2-t12-r4-d30".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs
        .iter()
        .find(|x| x.label == "w5-orbit/o5-muse-lives-53-d32-l3")
        .cloned()
    {
        c.label = "w5-orbit/o5-muse-lives-53-d32-l3#no-muse".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
            *muse_on_bank = false;
        }
        ablations.push(AblationPair {
            base_label: "w5-orbit/o5-muse-lives-53-d32-l3".into(),
            ablated: c,
            kind: "no-muse".into(),
        });
    }

    (cfgs, ablations)
}

/// Wave-5.5 Targeted Numeric Centering Micro-Sweep (7 configs + 13 matched 120-card CRN ablations = 20 cells):
/// Centers the two landslide Wave-5 AB/BA H2H winners before locking all 4 champions for 20-round `solo-v7`:
/// 1. **Twin Sightline (`83.8%` H2H winner):** `O5` Bank-Time Muse + Zero-Death Goal-Swap + `5/3` + `Burn-2` at `d29`, `d30`, `d31`
/// 2. **Shadow Hunt (`76.7%` H2H winner):** `S5` Bank-Time Stalker Stun + 1-Visit Instant Open Goals + Gaze Dare at `t11-d30`, `t11-d29`, `t12-d30` + Cozy Rung-1 `r1-s3-1entry-cozy-t9-d30-l4`.
#[must_use]
pub fn build_wave55_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::new();
    let mut ablations = Vec::new();

    // ---- 1. Twin Sightline: O5 Bank-Time Twin Muse + Zero-Death Goal-Swap + 5/3 + Burn-2 (3 cells) ----
    let oy55_mk = |lbl: &str, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
        } = &mut c.archetype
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
        c
    };
    for (lbl, deck) in [
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d29", 29u8),
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d30", 30u8),
        ("w55-orbit/o5-muse-zerodeath-53-burn2-d31", 31u8),
    ] {
        cfgs.push(oy55_mk(lbl, deck));
    }

    // ---- 2. Shadow Hunt: S5 Bank-Time Stalker Stun + 1-Visit Instant Open Goals + Cozy R1 (4 cells) ----
    let sh55_mk = |lbl: &str, target: i16, deck: u8, torches: u8, s5_stun: bool| -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
            *goal_entries_to_bank = 1;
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
    };
    cfgs.push(sh55_mk("w55-shadow/r1-s3-1entry-cozy-t9-d30-l4", 9, 30, 4, false));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t11-d30-l3", 11, 30, 3, true));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t11-d29-l3", 11, 29, 3, true));
    cfgs.push(sh55_mk("w55-shadow/s5-stalker-stun-1entry-t12-d30-l3", 12, 30, 3, true));

    // Matched 120-card CRN `#dead-cc` ablation on all 7 cells + `#no-muse` / `#no-stalker-stun` on all 6 Persona cells!
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
        if lbl.starts_with("w55-orbit/o5-muse-")
            && let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned()
        {
            c.label = format!("{lbl}#no-muse");
            c.is_control = true;
            if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
                *muse_on_bank = false;
            }
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "no-muse".into(),
            });
        }
        if lbl.starts_with("w55-shadow/s5-stalker-stun-")
            && let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned()
        {
            c.label = format!("{lbl}#no-stalker-stun");
            c.is_control = true;
            if let SoloArchetypeConfig::ShadowHunt {
                stalker_stun_on_match,
                ..
            } = &mut c.archetype
            {
                *stalker_stun_on_match = false;
            }
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "no-stalker-stun".into(),
            });
        }
    }

    (cfgs, ablations)
}

/// Wave-5/5.5 Final Crowned Champions & 3-Rung Ladders Neural Eval Matrix (`--matrix wave5-final`):
/// 16 base configs (`v7-*` labels matching `LLLab` UI `solo-v7-final.sqlite`) + 16 `#dead-cc` +
/// 5 signature-mechanic CRN ablations = 37 cells!
#[must_use]
pub fn build_wave5_final_matrix() -> (Vec<SoloConfig>, Vec<AblationPair>) {
    let mut cfgs = Vec::new();
    let mut ablations = Vec::new();

    // ---- 1. Shadow Hunt (`v7-shadow/` — 5 cells) ----
    let sh_mk = |lbl: &str, entries: u8, target: i16, deck: u8, torches: u8, s5_stun: bool| -> SoloConfig {
        let mut c = SoloConfig::shadow_hunt_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
    };
    cfgs.push(sh_mk("v7-shadow/r1-s3-1entry-cozy-t9-d30-l4", 1, 9, 30, 4, false));
    cfgs.push(sh_mk("v7-shadow/r2-s5-1entry-t11-d30-l3", 1, 11, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/r3-s5-1entry-t12-d30-l3", 1, 12, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/alt-s5-2entry-t11-d30-l3", 2, 11, 30, 3, true));
    cfgs.push(sh_mk("v7-shadow/alt-s3-s2-1entry-t9-d30-l3", 1, 9, 30, 3, false));

    // ---- 2. Auditor's Spotlight (`v7-rival/` — 3 cells) ----
    let rw_mk = |lbl: &str, erosion: ErosionRule, win_t: u8, riv_t: u8, deck: u8| -> SoloConfig {
        let mut c = SoloConfig::usurpers_wake_baseline();
        c.label = lbl.into();
        c.common.charm_command = CharmCommandTreatment::VerbatimPawn;
        c.common.erosion = erosion;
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
    };
    cfgs.push(rw_mk("v7-rival/r1-intact-cozy-burn2-t11-r6-d32", ErosionRule::None, 11, 6, 32));
    cfgs.push(rw_mk("v7-rival/r2-r4-moatpause-burn2-t12-r5-d30", ErosionRule::WakeCollapse, 12, 5, 30));
    cfgs.push(rw_mk("v7-rival/r3-r4-moatpause-burn2-t12-r4-d30", ErosionRule::WakeCollapse, 12, 4, 30));

    // ---- 3. The Grand Tour (`v7-patron/` — 4 cells) ----
    let pt_mk = |lbl: &str, target: i16, deck: u8, diva: bool, taste: bool| -> SoloConfig {
        let mut c = SoloConfig::patron_tour_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
        c.common.erosion = ErosionRule::None;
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
    };
    cfgs.push(pt_mk("v7-patron/r1-panorama-cozy-t13-d32", 13, 32, false, false));
    cfgs.push(pt_mk("v7-patron/r2-panorama-diva-taste1-t14-d30", 14, 30, true, true));
    cfgs.push(pt_mk("v7-patron/r3-panorama-diva-taste1-t15-d30", 15, 30, true, true));
    cfgs.push(pt_mk("v7-patron/alt-panorama-diva-notaste-t13-d30", 13, 30, true, false));

    // ---- 4. Twin Sightline (`v7-orbit/` — 4 cells) ----
    let oy_mk = |lbl: &str, coll: TwinCollisionRule, burn: u8, lives: u8, deck: u8, muse: bool| -> SoloConfig {
        let mut c = SoloConfig::other_you_baseline();
        c.label = lbl.into();
        c.common.clock = ClockCoupling::DeckAsClock { deck_size: deck };
        c.common.restless_labyrinth = true;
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
    };
    cfgs.push(oy_mk("v7-orbit/r1-zerodeath-53-burn1-d34", TwinCollisionRule::SwapGoals, 1, 4, 34, false));
    cfgs.push(oy_mk("v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30", TwinCollisionRule::SwapGoals, 2, 4, 30, true));
    cfgs.push(oy_mk("v7-orbit/r3-o5-muse-zerodeath-53-burn2-d29", TwinCollisionRule::SwapGoals, 2, 4, 29, true));
    cfgs.push(oy_mk("v7-orbit/alt-o5-muse-lives-53-d32-l3", TwinCollisionRule::LoseLife, 0, 3, 32, true));

    // Matched 120-card CRN `#dead-cc` on all 16 cells
    let labels: Vec<String> = cfgs.iter().map(|c| c.label.clone()).collect();
    for lbl in &labels {
        if let Some(mut c) = cfgs.iter().find(|x| x.label == *lbl).cloned() {
            c.label = format!("{lbl}#dead-cc");
            c.is_control = true;
            c.common.charm_command = CharmCommandTreatment::DeadCharmCommand;
            ablations.push(AblationPair {
                base_label: lbl.clone(),
                ablated: c,
                kind: "dead-charm-command-120".into(),
            });
        }
    }

    // 5 Collision-Free Signature-Mechanic Neural Ablations
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-shadow/r2-s5-1entry-t11-d30-l3").cloned() {
        c.label = "v7-shadow/r2-s5-1entry-t11-d30-l3#no-stalker-stun".into();
        c.is_control = true;
        if let SoloArchetypeConfig::ShadowHunt { stalker_stun_on_match, .. } = &mut c.archetype {
            *stalker_stun_on_match = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-shadow/r2-s5-1entry-t11-d30-l3".into(),
            ablated: c,
            kind: "no-stalker-stun".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30").cloned() {
        c.label = "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30#no-gappause".into();
        c.is_control = true;
        if let SoloArchetypeConfig::UsurpersWake { rival_board_mode, .. } = &mut c.archetype {
            *rival_board_mode = RivalBoardMode::ClockworkAdvance;
        }
        ablations.push(AblationPair {
            base_label: "v7-rival/r3-r4-moatpause-burn2-t12-r4-d30".into(),
            ablated: c,
            kind: "no-gap-pause".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-patron/alt-panorama-diva-notaste-t13-d30").cloned() {
        c.label = "v7-patron/alt-panorama-diva-notaste-t13-d30#no-diva".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { diva_selfie, .. } = &mut c.archetype {
            *diva_selfie = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-patron/alt-panorama-diva-notaste-t13-d30".into(),
            ablated: c,
            kind: "no-diva-selfie".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-patron/r3-panorama-diva-taste1-t15-d30").cloned() {
        c.label = "v7-patron/r3-panorama-diva-taste1-t15-d30#no-taste".into();
        c.is_control = true;
        if let SoloArchetypeConfig::PatronTour { taste_persona, .. } = &mut c.archetype {
            *taste_persona = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-patron/r3-panorama-diva-taste1-t15-d30".into(),
            ablated: c,
            kind: "no-taste-persona".into(),
        });
    }
    if let Some(mut c) = cfgs.iter().find(|x| x.label == "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30").cloned() {
        c.label = "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30#no-muse".into();
        c.is_control = true;
        if let SoloArchetypeConfig::TheOtherYou { muse_on_bank, .. } = &mut c.archetype {
            *muse_on_bank = false;
        }
        ablations.push(AblationPair {
            base_label: "v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30".into(),
            ablated: c,
            kind: "no-muse".into(),
        });
    }

    (cfgs, ablations)
}
