#![allow(clippy::expect_used)]

use lablife_audience::solo_space::{
    MODE_PATRON_TOUR, MODE_SHADOW_HUNT, MODE_THE_OTHER_YOU, MODE_USURPERS_WAKE,
    SOLO_WAVE6_MODE_IDS, SOLO_WAVE6_SHARED_AXES, canonical_solo_wave6_space,
    solo_config_json_to_wave6_key, solo_config_json_to_wave6_parts,
    solo_wave6_default_sampler_config,
};
use serde_json::{Value, json};

fn coherent_count(mode_id: &str) -> usize {
    let space = canonical_solo_wave6_space();
    let mode = space
        .modes
        .iter()
        .find(|m| m.mode_id == mode_id)
        .expect("mode");
    let total: usize = mode.axes.iter().map(|a| a.options.len()).product();
    let mut forbidden = 0usize;
    for &(ax_a, lv_a, ax_b, lv_b) in mode.forbidden_pairs {
        assert!(
            mode.axes
                .iter()
                .any(|a| a.name == ax_a && a.options.iter().any(|o| o.value == lv_a))
        );
        assert!(
            mode.axes
                .iter()
                .any(|a| a.name == ax_b && a.options.iter().any(|o| o.value == lv_b))
        );
        let rest: usize = mode
            .axes
            .iter()
            .filter(|a| a.name != ax_a && a.name != ax_b)
            .map(|a| a.options.len())
            .product();
        forbidden += rest;
    }
    total - forbidden
}

fn shadow_json(hunter_motion: &str, severity: &str) -> Value {
    json!({
        "label": "test",
        "is_control": false,
        "common": {
            "charm_command": "verbatim-pawn",
            "erosion": "none",
            "defense_slot": "sanctuary",
            "board": "open-table",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "clock": { "deck-as-clock": { "deck_size": 30 } },
            "turn_order": "play-then-move",
            "starting_flower": true
        },
        "archetype": {
            "archetype": "shadow-hunt",
            "hunter_count": 1,
            "hunter_motion": hunter_motion,
            "hunger_ambush": false,
            "strike_severity": severity,
            "torches": 4,
            "target_points": 9,
            "goal_entries_to_bank": 1,
            "strike_relocation": "stay-put-stun1",
            "stalker_signature": false,
            "predator_mode": "the-gaze",
            "dare_bonus": false,
            "open_goal_count": 3,
            "stalker_bounty": "none",
            "gaze_dare": true,
            "stalker_stun_on_match": false
        }
    })
}

fn usurper_json(rbm: &str, obsession: &str, start_claims: u8, rival_target: u8) -> Value {
    json!({
        "label": "test",
        "is_control": false,
        "common": {
            "charm_command": "verbatim-pawn",
            "erosion": "wake-collapse",
            "defense_slot": "sanctuary",
            "board": "open-table",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "clock": { "deck-as-clock": { "deck_size": 30 } },
            "turn_order": "play-then-move",
            "starting_flower": true
        },
        "archetype": {
            "archetype": "usurpers-wake",
            "market_width": 3,
            "rival_motion": "bounce",
            "claim_cap_per_turn": 1,
            "rival_sanctuary": "embargo",
            "net_target": 10,
            "obsession": obsession,
            "coup": "none",
            "rival_starting_claims": start_claims,
            "rival_board_mode": rbm,
            "auditor_spotlight": true,
            "win_race_target": 12,
            "rival_race_target": rival_target,
            "restless_burn_cards": 2
        }
    })
}

fn twin_json(synergy: &str, collision: &str, burn: u8, lives: u8) -> Value {
    json!({
        "label": "test",
        "is_control": false,
        "common": {
            "charm_command": "verbatim-pawn",
            "erosion": "none",
            "defense_slot": "sanctuary",
            "board": "open-table",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "clock": { "deck-as-clock": { "deck_size": 29 } },
            "turn_order": "play-then-move",
            "starting_flower": true
        },
        "archetype": {
            "archetype": "the-other-you",
            "tether_radius": null,
            "max_sync_gap": null,
            "cadence": "both5",
            "goal_entries_to_bank": 2,
            "goal_quota_each": 4,
            "lives": lives,
            "choose_lead": true,
            "synergy": synergy,
            "collision_rule": collision,
            "follow_steps": 3,
            "mentor_persona": false,
            "spent_reunion": false,
            "zero_death_burn_cards": burn,
            "muse_on_bank": true
        }
    })
}

fn patron_json(motion: &str, scoring: &Value, diva_selfie: bool) -> Value {
    json!({
        "label": "test",
        "is_control": false,
        "common": {
            "charm_command": "verbatim-pawn",
            "erosion": "none",
            "defense_slot": "sanctuary",
            "board": "open-table",
            "greed_chain_limit": 1,
            "luck_mode": "draw2-keep3-return-bottom",
            "restless_labyrinth": true,
            "clock": { "deck-as-clock": { "deck_size": 32 } },
            "turn_order": "play-then-move",
            "starting_flower": true
        },
        "archetype": {
            "archetype": "patron-tour",
            "open_commissions": 3,
            "target_points": 13,
            "motion": motion,
            "scoring": scoring,
            "taste_persona": false,
            "taste_bonus_pts": 1,
            "restless_burn_cards": 2,
            "diva_selfie": diva_selfie
        }
    })
}

#[test]
fn canonical_wave6_space_matches_exact_counts_and_defaults() {
    let space = canonical_solo_wave6_space();
    assert_eq!(space.modes.len(), 4);
    assert_eq!(space.shared_axes, &SOLO_WAVE6_SHARED_AXES);
    for (m, expected_id) in space.modes.iter().zip(SOLO_WAVE6_MODE_IDS) {
        assert_eq!(m.mode_id, expected_id);
    }

    let c_sh = coherent_count(MODE_SHADOW_HUNT);
    let c_uw = coherent_count(MODE_USURPERS_WAKE);
    let c_ty = coherent_count(MODE_THE_OTHER_YOU);
    let c_pt = coherent_count(MODE_PATRON_TOUR);
    assert_eq!(c_sh, 4_320);
    assert_eq!(c_uw, 28_512);
    assert_eq!(c_ty, 2_688);
    assert_eq!(c_pt, 7_680);
    assert_eq!(c_sh + c_uw + c_ty + c_pt, 43_200);

    let sh_mode = space
        .modes
        .iter()
        .find(|m| m.mode_id == MODE_SHADOW_HUNT)
        .expect("shadow-hunt mode");
    let sh_deck = sh_mode
        .axes
        .iter()
        .find(|a| a.name == "deck_size")
        .expect("shadow-hunt deck_size axis");
    let deck_vals: Vec<&str> = sh_deck.options.iter().map(|o| o.value).collect();
    assert_eq!(deck_vals, vec!["24", "25", "26", "28", "30", "32"]);

    let d = solo_wave6_default_sampler_config();
    assert_eq!(d.screen_budget, 12);
    assert_eq!(d.promote_budget, 4);
    assert_eq!(d.min_per_mode_screen, 1);
    assert_eq!(d.frontier_alpha, 0.65);
}

#[test]
fn parses_every_wave6_mode_and_enum_encoding_and_rejects_controls_or_drift() {
    // Shadow Hunt enums
    for (raw_hm, want_hm) in [
        ("always-one-hex-toward", "always-1"),
        ("clockwork-pursue", "clockwork-pursue"),
        ("score-triggered-one-hex", "score-1"),
    ] {
        for (raw_sev, want_sev) in [
            ("one-torch-only", "torch-only"),
            ("one-torch-minus1", "torch-minus1"),
        ] {
            let key = solo_config_json_to_wave6_key(&shadow_json(raw_hm, raw_sev).to_string())
                .expect("valid shadow-hunt");
            assert!(key.starts_with("shadow-hunt:"), "{key}");
            assert!(key.contains(&format!("hunter_motion={want_hm}")));
            assert!(key.contains(&format!("strike_severity={want_sev}")));
        }
    }

    // Usurper's Wake enums
    for (raw_rbm, want_rbm) in [
        ("clockwork-advance-gap-pause", "gap-pause"),
        ("clockwork-advance", "advance"),
        ("hex-arrow-seek-fast", "seek-fast"),
    ] {
        for (raw_obs, want_obs) in [("fixed-redirect-deny-stun", "fixed-stun"), ("none", "none")] {
            let key =
                solo_config_json_to_wave6_key(&usurper_json(raw_rbm, raw_obs, 0, 4).to_string())
                    .expect("valid usurpers-wake");
            assert!(key.starts_with("usurpers-wake:"), "{key}");
            assert!(key.contains(&format!("rival_board_mode={want_rbm}")));
            assert!(key.contains(&format!("obsession={want_obs}")));
        }
    }

    // Twin Sightline enums (including lives == 3 when burn==0 vs lives == 4 when burn>0)
    let (m_id, parts) = solo_config_json_to_wave6_parts(
        &twin_json("cross-twin-resonance", "lose-life", 0, 3).to_string(),
    )
    .expect("valid twin 3 lives");
    assert_eq!(m_id, MODE_THE_OTHER_YOU);
    assert_eq!(parts["synergy"], "cross-twin");
    assert_eq!(parts["collision_rule"], "lose-life");
    assert!(
        solo_config_json_to_wave6_key(&twin_json("twin-sightline", "swap-goals", 2, 4).to_string())
            .is_some()
    );
    assert!(
        solo_config_json_to_wave6_key(&twin_json("twin-sightline", "swap-goals", 2, 3).to_string())
            .is_none()
    );
    assert!(
        solo_config_json_to_wave6_key(&twin_json("twin-sightline", "swap-goals", 0, 4).to_string())
            .is_none()
    );

    // Patron Tour enums
    for (raw_sc, want_sc) in [
        (json!("strict-sightline"), "strict"),
        (json!("dual-lens"), "dual-lens"),
        (json!({ "distance-scaled": { "cap": 2 } }), "panorama-2"),
        (json!({ "distance-scaled": { "cap": 3 } }), "panorama-3"),
    ] {
        let key = solo_config_json_to_wave6_key(
            &patron_json("wandering-celebrity", &raw_sc, true).to_string(),
        )
        .expect("valid patron wandering");
        assert!(key.contains(&format!("scoring={want_sc}")));
        assert!(key.contains("motion=wandering"));
    }
    let rot_key = solo_config_json_to_wave6_key(
        &patron_json("rotate60-cw", &json!("strict-sightline"), false).to_string(),
    )
    .expect("valid patron rotate60");
    assert!(rot_key.contains("motion=rotate-60"));

    // Forbidden pairs
    assert!(
        solo_config_json_to_wave6_key(&usurper_json("clockwork-advance", "none", 2, 3).to_string())
            .is_none()
    );
    assert!(
        solo_config_json_to_wave6_key(
            &patron_json("rotate60-cw", &json!("strict-sightline"), true).to_string()
        )
        .is_none()
    );

    // Controls and out-of-grid mutations
    let mut ctrl = shadow_json("always-one-hex-toward", "one-torch-only");
    ctrl["is_control"] = json!(true);
    assert!(solo_config_json_to_wave6_key(&ctrl.to_string()).is_none());

    let mut no_restless = shadow_json("always-one-hex-toward", "one-torch-only");
    no_restless["common"]["restless_labyrinth"] = json!(false);
    assert!(solo_config_json_to_wave6_key(&no_restless.to_string()).is_none());

    let mut sep_clock = shadow_json("always-one-hex-toward", "one-torch-only");
    sep_clock["common"]["clock"] = json!({ "separate-clock": { "clock_turns": 24 } });
    assert!(solo_config_json_to_wave6_key(&sep_clock.to_string()).is_none());

    let mut dead_cc = shadow_json("always-one-hex-toward", "one-torch-only");
    dead_cc["common"]["charm_command"] = json!("dead-charm-command");
    assert!(solo_config_json_to_wave6_key(&dead_cc.to_string()).is_none());

    let mut bad_erosion = shadow_json("always-one-hex-toward", "one-torch-only");
    bad_erosion["common"]["erosion"] = json!("wake-collapse");
    assert!(solo_config_json_to_wave6_key(&bad_erosion.to_string()).is_none());

    let mut no_spot = usurper_json("clockwork-advance", "none", 0, 4);
    no_spot["archetype"]["auditor_spotlight"] = json!(false);
    assert!(solo_config_json_to_wave6_key(&no_spot.to_string()).is_none());

    let mut bad_bonus = patron_json("wandering-celebrity", &json!("strict-sightline"), false);
    bad_bonus["archetype"]["taste_bonus_pts"] = json!(2);
    assert!(solo_config_json_to_wave6_key(&bad_bonus.to_string()).is_none());

    // Wave-6.5 extended boundary levels must parse cleanly (and retired 11/12 rejected).
    let mut sh_25 = shadow_json("always-one-hex-toward", "one-torch-only");
    sh_25["common"]["clock"] = json!({ "deck-as-clock": { "deck_size": 25 } });
    let (m_25, parts_25) =
        solo_config_json_to_wave6_parts(&sh_25.to_string()).expect("valid shadow-hunt deck=25");
    assert_eq!(m_25, MODE_SHADOW_HUNT);
    assert_eq!(parts_25["deck_size"], "25");

    let mut sh_ext = shadow_json("always-one-hex-toward", "one-torch-only");
    sh_ext["archetype"]["target_points"] = json!(6);
    assert!(
        solo_config_json_to_wave6_key(&sh_ext.to_string())
            .is_some_and(|k| k.contains("target_points=6"))
    );
    sh_ext["archetype"]["target_points"] = json!(10);
    assert!(
        solo_config_json_to_wave6_key(&sh_ext.to_string())
            .is_some_and(|k| k.contains("target_points=10"))
    );
    for retired in [11, 12] {
        sh_ext["archetype"]["target_points"] = json!(retired);
        assert!(solo_config_json_to_wave6_key(&sh_ext.to_string()).is_none());
    }
    let mut uw_ext = usurper_json("clockwork-advance", "none", 0, 5);
    uw_ext["common"]["clock"] = json!({ "deck-as-clock": { "deck_size": 38 } });
    uw_ext["archetype"]["market_width"] = json!(5);
    uw_ext["archetype"]["win_race_target"] = json!(14);
    assert!(
        solo_config_json_to_wave6_key(&uw_ext.to_string())
            .is_some_and(|k| k.contains("deck_size=38")
                && k.contains("market_width=5")
                && k.contains("win_race_target=14"))
    );
    let mut toy_ext = twin_json("twin-sightline", "swap-goals", 0, 3);
    toy_ext["common"]["clock"] = json!({ "deck-as-clock": { "deck_size": 20 } });
    assert!(
        solo_config_json_to_wave6_key(&toy_ext.to_string())
            .is_some_and(|k| k.contains("deck_size=20"))
    );
    let mut pt_ext = patron_json("wandering-celebrity", &json!("strict-sightline"), false);
    pt_ext["common"]["clock"] = json!({ "deck-as-clock": { "deck_size": 18 } });
    pt_ext["archetype"]["open_commissions"] = json!(5);
    assert!(
        solo_config_json_to_wave6_key(&pt_ext.to_string())
            .is_some_and(|k| k.contains("deck_size=18") && k.contains("open_commissions=5"))
    );

    assert!(solo_config_json_to_wave6_key("{invalid").is_none());
}
