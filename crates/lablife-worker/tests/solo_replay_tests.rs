use lablife_core::{
    DeckGenerationConfig, MAX_SEED_LEN, RULESET_SCHEMA_VERSION, default_canonical_deck,
};
use lablife_solo::SoloSession;
use lablife_solo::config::{
    CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DualCadence, ErosionRule, HunterMotion,
    HunterRelocation, OtherYouSynergy, PatronMotion, PatronScoring, RivalBoardMode, RivalMotion,
    RivalSanctuaryMode, ShadowPredatorMode, SoloArchetypeConfig, SoloConfig, StalkerBountyMode,
    StrikeSeverity, TwinCollisionRule, UsurperCoupRule, UsurperObsession,
};
use lablife_worker::{
    IMMUTABLE_CACHE_CONTROL, InMemoryStore, MAX_REPLAY_BYTES, SOLO_REPLAY_ID_PREFIX,
    StoredReplayRecord, ValidatedReplay, WorkerRequest, handle_request, replay_etag,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn req(method: &str, path: &str, body: Vec<u8>, now_iso: &str) -> WorkerRequest {
    WorkerRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        headers: BTreeMap::new(),
        body,
        now_iso: now_iso.to_owned(),
    }
}

fn req_inm(path: &str, if_none_match: &str) -> WorkerRequest {
    let mut headers = BTreeMap::new();
    headers.insert("If-None-Match".to_owned(), if_none_match.to_owned());
    WorkerRequest {
        method: "GET".to_owned(),
        path: path.to_owned(),
        headers,
        body: Vec::new(),
        now_iso: "2026-12-30T12:00:00Z".to_owned(),
    }
}

fn wave1_common(deck_size: u8, erosion: ErosionRule) -> CommonSoloAxes {
    let mut common =
        CommonSoloAxes::default_with_deck(deck_size, CharmCommandTreatment::VerbatimPawn);
    common.erosion = erosion;
    common.restless_labyrinth = true;
    common
}

fn all_eight_solo_configs() -> Vec<(&'static str, SoloConfig)> {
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
        stalker_signature,
        predator_mode,
        dare_bonus,
        open_goal_count,
        stalker_bounty,
        gaze_dare,
        stalker_stun_on_match,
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
        *stalker_signature = false;
        *predator_mode = ShadowPredatorMode::TheGaze;
        *dare_bonus = false;
        *open_goal_count = 3;
        *stalker_bounty = StalkerBountyMode::None;
        *gaze_dare = true;
        *stalker_stun_on_match = true;
    }

    let mut uw_v7 = SoloConfig::usurpers_wake_baseline();
    uw_v7.common.charm_command = CharmCommandTreatment::VerbatimPawn;
    uw_v7.common.erosion = ErosionRule::WakeCollapse;
    uw_v7.common.restless_labyrinth = true;
    uw_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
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
    } = &mut uw_v7.archetype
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

    let mut oy_v7 = SoloConfig::other_you_baseline();
    oy_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    oy_v7.common.restless_labyrinth = true;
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
        *mentor_persona = false;
        *spent_reunion = false;
        *zero_death_burn_cards = 2;
        *muse_on_bank = true;
    }

    let mut pt_v7 = SoloConfig::patron_tour_baseline();
    pt_v7.common.clock = ClockCoupling::DeckAsClock { deck_size: 30 };
    pt_v7.common.restless_labyrinth = true;
    pt_v7.common.erosion = ErosionRule::None;
    if let SoloArchetypeConfig::PatronTour {
        open_commissions,
        target_points,
        motion,
        scoring,
        taste_persona,
        taste_bonus_pts,
        restless_burn_cards,
        diva_selfie,
    } = &mut pt_v7.archetype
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

    let sh_wave1 = SoloConfig {
        label: "wave1/shadow-hunt-clean".into(),
        is_control: false,
        common: wave1_common(26, ErosionRule::None),
        archetype: SoloArchetypeConfig::ShadowHunt {
            hunter_count: 1,
            hunter_motion: HunterMotion::AlwaysOneHexToward,
            hunger_ambush: false,
            strike_severity: StrikeSeverity::OneTorchOnly,
            torches: 3,
            target_points: 9,
            goal_entries_to_bank: 1,
            strike_relocation: HunterRelocation::StayPutStun1,
            stalker_signature: false,
            predator_mode: ShadowPredatorMode::TheGaze,
            dare_bonus: false,
            open_goal_count: 3,
            stalker_bounty: StalkerBountyMode::None,
            gaze_dare: true,
            stalker_stun_on_match: false,
        },
    };

    let uw_wave1 = SoloConfig {
        label: "wave1/usurpers-wake-clean".into(),
        is_control: false,
        common: wave1_common(28, ErosionRule::None),
        archetype: SoloArchetypeConfig::UsurpersWake {
            market_width: 3,
            rival_motion: RivalMotion::Bounce,
            claim_cap_per_turn: Some(1),
            rival_sanctuary: RivalSanctuaryMode::Embargo,
            net_target: 10,
            obsession: UsurperObsession::None,
            coup: UsurperCoupRule::None,
            rival_starting_claims: 0,
            rival_board_mode: RivalBoardMode::ClockworkAdvance,
            auditor_spotlight: true,
            win_race_target: Some(11),
            rival_race_target: Some(4),
            restless_burn_cards: 1,
        },
    };

    let oy_wave1 = SoloConfig {
        label: "wave1/the-other-you-cross-twin".into(),
        is_control: false,
        common: wave1_common(29, ErosionRule::None),
        archetype: SoloArchetypeConfig::TheOtherYou {
            tether_radius: None,
            max_sync_gap: None,
            cadence: DualCadence::Both5,
            goal_entries_to_bank: 2,
            goal_quota_each: 5,
            lives: 3,
            choose_lead: true,
            synergy: OtherYouSynergy::CrossTwinResonance,
            collision_rule: TwinCollisionRule::SwapGoals,
            follow_steps: 3,
            mentor_persona: false,
            spent_reunion: false,
            zero_death_burn_cards: 0,
            muse_on_bank: true,
        },
    };

    let pt_wave1 = SoloConfig {
        label: "wave1/patron-tour-dual-lens".into(),
        is_control: false,
        common: wave1_common(26, ErosionRule::None),
        archetype: SoloArchetypeConfig::PatronTour {
            open_commissions: 3,
            target_points: 13,
            motion: PatronMotion::WanderingCelebrity,
            scoring: PatronScoring::DistanceScaled { cap: 3 },
            taste_persona: false,
            taste_bonus_pts: 1,
            restless_burn_cards: 1,
            diva_selfie: false,
        },
    };

    vec![
        ("shadow-hunt", sh_v7),
        ("usurpers-wake", uw_v7),
        ("the-other-you", oy_v7),
        ("patron-tour", pt_v7),
        ("shadow-hunt-clean", sh_wave1),
        ("usurpers-wake-clean", uw_wave1),
        ("the-other-you-cross-twin", oy_wave1),
        ("patron-tour-dual-lens", pt_wave1),
    ]
}

fn build_solo_replay_json(seed: &str, config: SoloConfig, steps: usize) -> Result<String, String> {
    let (deck, _) =
        default_canonical_deck(seed, DeckGenerationConfig::default()).map_err(|e| e.to_string())?;
    let mut session = SoloSession::new(seed, config, deck).map_err(|e| e.to_string())?;
    for _ in 0..steps {
        if session.is_game_over() {
            break;
        }
        let legal = session.legal_actions(4);
        let action = legal
            .first()
            .copied()
            .ok_or_else(|| "expected at least one legal action".to_owned())?;
        session.apply(action).map_err(|e| e.to_string())?;
    }
    let replay = session.to_replay().map_err(|e| e.to_string())?;
    serde_json::to_string(&replay).map_err(|e| e.to_string())
}

#[test]
fn solo_replays_roundtrip_all_eight_v7_and_wave1_presets() {
    let mut store = InMemoryStore::default();

    for (preset_id, config) in all_eight_solo_configs() {
        let seed = format!("solo-worker-{preset_id}");
        let raw_json = build_solo_replay_json(&seed, config, 2).expect("solo replay json");

        let post = handle_request(
            &req(
                "POST",
                "/api/replays",
                raw_json.into_bytes(),
                "2026-12-30T10:00:00Z",
            ),
            &mut store,
        );
        assert_eq!(
            post.status,
            201,
            "preset {preset_id} failed: {}",
            String::from_utf8_lossy(&post.body)
        );
        let post_json: Value = serde_json::from_slice(&post.body).expect("post json");
        let id = post_json["id"].as_str().expect("id").to_owned();
        assert!(
            id.starts_with(SOLO_REPLAY_ID_PREFIX) && id.len() == SOLO_REPLAY_ID_PREFIX.len() + 16,
            "unexpected solo replay id {id}"
        );
        assert_eq!(post_json["rulesetSchemaVersion"], RULESET_SCHEMA_VERSION);
        assert_eq!(post_json["actionCount"], 2);

        let get = handle_request(
            &req(
                "GET",
                &format!("/api/replays/{id}"),
                Vec::new(),
                "2026-12-30T10:00:01Z",
            ),
            &mut store,
        );
        assert_eq!(get.status, 200);
        assert_eq!(
            get.headers.get("Cache-Control").map(String::as_str),
            Some(IMMUTABLE_CACHE_CONTROL)
        );
        let etag = get.headers.get("ETag").expect("etag").clone();
        assert_eq!(etag, replay_etag(&id));
        let get_json: Value = serde_json::from_slice(&get.body).expect("get json");
        assert_eq!(get_json["id"], id);
        assert_eq!(get_json["replay"]["seed"], seed);
        assert!(get_json["replay"].get("config").is_some());
        assert!(get_json["replay"].get("mpRulesetHint").is_some());
        assert!(get_json["replay"].get("ruleset").is_none());
        assert!(get_json["replay"].get("playerCount").is_none());

        let not_mod = handle_request(&req_inm(&format!("/api/replays/{id}"), &etag), &mut store);
        assert_eq!(not_mod.status, 304);
    }
}

#[test]
fn solo_replay_idempotency_preserves_created_at_and_collision_returns_409() {
    let mut store = InMemoryStore::default();
    let (_, config) = all_eight_solo_configs().remove(0);
    let raw_json = build_solo_replay_json("solo-idempotent-seed", config, 1).expect("solo json");

    let first = handle_request(
        &req(
            "POST",
            "/api/replays",
            raw_json.clone().into_bytes(),
            "2026-12-30T10:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(first.status, 201);
    let id = serde_json::from_slice::<Value>(&first.body).expect("json")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // Duplicate POST at a later timestamp succeeds with 201 and keeps original createdAt.
    let second = handle_request(
        &req(
            "POST",
            "/api/replays",
            raw_json.clone().into_bytes(),
            "2026-12-30T11:30:00Z",
        ),
        &mut store,
    );
    assert_eq!(second.status, 201);
    let second_id = serde_json::from_slice::<Value>(&second.body).expect("json")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    assert_eq!(second_id, id);

    let get = handle_request(
        &req(
            "GET",
            &format!("/api/replays/{id}"),
            Vec::new(),
            "2026-12-30T11:31:00Z",
        ),
        &mut store,
    );
    let get_json: Value = serde_json::from_slice(&get.body).expect("json");
    assert_eq!(get_json["createdAt"], "2026-12-30T10:00:00Z");

    // Simulate a hash collision where stored replay JSON differs from the incoming replay.
    let (_, other_cfg) = all_eight_solo_configs().remove(1);
    let other_raw = build_solo_replay_json("solo-other-seed", other_cfg, 1).expect("other json");
    let other_replay: ValidatedReplay = serde_json::from_str(&other_raw).expect("valid solo");
    store.replays.insert(
        id.clone(),
        StoredReplayRecord {
            id: id.clone(),
            created_at: "2026-12-30T09:00:00Z".to_owned(),
            replay: other_replay,
        },
    );
    let conflict = handle_request(
        &req(
            "POST",
            "/api/replays",
            raw_json.into_bytes(),
            "2026-12-30T12:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(conflict.status, 409);
}

#[test]
fn solo_replay_rejects_invalid_payloads_with_400_and_oversized_with_413() {
    let mut store = InMemoryStore::default();
    let (_, config) = all_eight_solo_configs().remove(0);
    let valid_json = build_solo_replay_json("solo-valid-base", config, 1).expect("valid solo");
    let valid_val: Value = serde_json::from_str(&valid_json).expect("valid json");

    // Malformed JSON & non-object JSON
    for bad in [b"{bad json".as_slice(), b"[]".as_slice(), b"42".as_slice()] {
        let res = handle_request(
            &req("POST", "/api/replays", bad.to_vec(), "2026-12-30T10:00:00Z"),
            &mut store,
        );
        assert_eq!(res.status, 400);
    }

    // Hybrid MP + Solo object
    let mut hybrid = valid_val.clone();
    hybrid["playerCount"] = json!(2);
    let hybrid_res = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&hybrid).expect("ser"),
            "2026-12-30T10:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(hybrid_res.status, 400);

    // Invalid seed (blank & >128 Unicode scalars)
    for bad_seed in ["   ".to_owned(), "🦊".repeat(MAX_SEED_LEN + 1)] {
        let mut bad = valid_val.clone();
        bad["seed"] = json!(bad_seed);
        let res = handle_request(
            &req(
                "POST",
                "/api/replays",
                serde_json::to_vec(&bad).expect("ser"),
                "2026-12-30T10:00:00Z",
            ),
            &mut store,
        );
        assert_eq!(res.status, 400);
    }

    // Invalid/illegal action sequence (syntactically valid SoloAction illegal in current phase)
    let mut bad_action = valid_val.clone();
    bad_action["actions"] = json!(["PassSealedPlacement"]);
    let bad_action_res = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&bad_action).expect("ser"),
            "2026-12-30T10:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(bad_action_res.status, 400);
    assert!(
        String::from_utf8_lossy(&bad_action_res.body).contains("illegal action"),
        "expected SoloSession::replay_from illegal action error, got {}",
        String::from_utf8_lossy(&bad_action_res.body)
    );

    // Unknown archetype key
    let mut bad_arch = valid_val.clone();
    bad_arch["config"]["archetype"] = json!({ "not-a-mode": {} });
    let bad_arch_res = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&bad_arch).expect("ser"),
            "2026-12-30T10:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(bad_arch_res.status, 400);

    // Mismatched mpRulesetHint (valid value that disagrees with SoloConfig)
    let mut bad_hint = valid_val.clone();
    assert_eq!(
        bad_hint["mpRulesetHint"]["powers"]["commandSteps"],
        json!(5)
    );
    bad_hint["mpRulesetHint"]["powers"]["commandSteps"] = json!(6);
    let bad_hint_res = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&bad_hint).expect("ser"),
            "2026-12-30T10:00:00Z",
        ),
        &mut store,
    );
    assert_eq!(bad_hint_res.status, 400);

    // Mismatched targetPoints & schema version
    let mut bad_target = valid_val.clone();
    bad_target["targetPoints"] = json!(99);
    assert_eq!(
        handle_request(
            &req(
                "POST",
                "/api/replays",
                serde_json::to_vec(&bad_target).expect("ser"),
                "2026-12-30T10:00:00Z",
            ),
            &mut store,
        )
        .status,
        400
    );

    let mut bad_schema = valid_val;
    bad_schema["rulesetSchemaVersion"] = json!(RULESET_SCHEMA_VERSION + 1);
    assert_eq!(
        handle_request(
            &req(
                "POST",
                "/api/replays",
                serde_json::to_vec(&bad_schema).expect("ser"),
                "2026-12-30T10:00:00Z",
            ),
            &mut store,
        )
        .status,
        400
    );

    // Oversized payload -> 413
    let huge = vec![b'x'; MAX_REPLAY_BYTES + 1];
    assert_eq!(
        handle_request(
            &req("POST", "/api/replays", huge, "2026-12-30T10:00:00Z"),
            &mut store
        )
        .status,
        413
    );
}
