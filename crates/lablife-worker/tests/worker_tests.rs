use lablife_core::{
    GameReplay, ModelManifest, RULESET_SCHEMA_VERSION, RulesetConfig, RulesetSpec, Seed,
};
use lablife_worker::{
    GameRoomState, InMemoryStore, MAX_REPLAY_BYTES, RoomEvent, WorkerRequest, handle_request,
    list_canonical_models, resolve_canonical_model, validate_room_id,
};
use serde_json::{Value, json};

fn req(method: &str, path: &str, body: Vec<u8>) -> WorkerRequest {
    WorkerRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        body,
        now_iso: "2026-12-27T12:00:00Z".to_owned(),
    }
}

fn sample_playtest_wire_ruleset(creativity_mode: &str, market_mode: &str) -> Value {
    json!({
        "id": "v8-kit1-double-crown",
        "name": "Kit #1",
        "description": "Playtest wire fixture",
        "commandSteps": 5,
        "matchPoints": 2,
        "mismatchPoints": -1,
        "deadEndPenalty": -1,
        "allowNegativeScores": false,
        "initialHandSize": 5,
        "targetPointsByPlayerCount": { "2": 20, "3": 18 },
        "connectivityMode": "touched-only",
        "reorientMustFlip": true,
        "powerChainMode": "no-repeat-power",
        "maxChainDepth": null,
        "commandCanWinOnOtherTurn": true,
        "stealthScoring": "all-entered",
        "stealthAllowRevisitCard": true,
        "deckExhaustionMode": "reshuffle-then-sudden-death",
        "voidOnEmptyDeck": "keep-goal",
        "greedChainLimit": null,
        "deadlockMode": "draw-tie",
        "placementOverflowMode": "replace-to-discard",
        "infinitePlaymat": false,
        "boardRadiusLimit": null,
        "disabledPowers": [],
        "marketMode": market_mode,
        "creativityMode": creativity_mode
    })
}

#[test]
fn health_decks_models_and_replays_roundtrip() {
    let manifest_toml = include_str!("../../../data/models/manifest.toml");
    let manifest = ModelManifest::from_toml_str(manifest_toml).expect("parse manifest");
    let first_id = manifest
        .models
        .keys()
        .next()
        .expect("at least one model")
        .clone();
    let first_entry = manifest.get(&first_id).expect("entry").clone();

    let mut store = InMemoryStore::with_manifest(manifest);
    store
        .models
        .insert(first_entry.path.clone(), b"LAZ4-FAKE-WEIGHTS".to_vec());

    // 1. Health check
    let health = handle_request(&req("GET", "/api/health", Vec::new()), &mut store);
    assert_eq!(health.status, 200);
    let h_json: Value = serde_json::from_slice(&health.body).expect("json");
    assert_eq!(h_json["ok"], true);
    assert_eq!(h_json["service"], "lablife-worker");
    assert_eq!(h_json["rulesetSchemaVersion"], RULESET_SCHEMA_VERSION);

    // 2. Deterministic deck generation + D1 cache hit on second call
    let d1 = handle_request(&req("GET", "/api/decks/cf-seed-42", Vec::new()), &mut store);
    assert_eq!(d1.status, 200);
    let d1_json: Value = serde_json::from_slice(&d1.body).expect("deck json");
    assert_eq!(d1_json["seed"], "cf-seed-42");
    assert_eq!(d1_json["source"], "generated");
    assert_eq!(d1_json["cards"].as_array().map(Vec::len), Some(120));

    let d2 = handle_request(&req("GET", "/api/decks/cf-seed-42", Vec::new()), &mut store);
    assert_eq!(d2.status, 200);
    let d2_json: Value = serde_json::from_slice(&d2.body).expect("deck json 2");
    assert_eq!(d2_json["source"], "store");
    assert_eq!(d2_json["specHash"], d1_json["specHash"]);

    let list = handle_request(&req("GET", "/api/decks", Vec::new()), &mut store);
    assert_eq!(list.status, 200);
    let list_json: Value = serde_json::from_slice(&list.body).expect("list json");
    assert_eq!(list_json["decks"].as_array().map(Vec::len), Some(1));

    // Reject empty seed
    let bad_seed = handle_request(&req("GET", "/api/decks/   ", Vec::new()), &mut store);
    assert_eq!(bad_seed.status, 400);

    // 3. Model manifest listing + immutable R2 model delivery with ETag
    let m_list = handle_request(&req("GET", "/api/models", Vec::new()), &mut store);
    assert_eq!(m_list.status, 200);
    let m_list_json: Value = serde_json::from_slice(&m_list.body).expect("models list");
    assert!(
        m_list_json["models"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty())
    );
    assert_ne!(list_canonical_models().expect("manifest models").len(), 0);
    assert_eq!(
        resolve_canonical_model(&first_id).expect("resolve").sha256,
        first_entry.sha256
    );
    assert!(resolve_canonical_model("../escape").is_err());

    let m_res = handle_request(
        &req("GET", &format!("/api/models/{first_id}"), Vec::new()),
        &mut store,
    );
    assert_eq!(m_res.status, 200);
    assert_eq!(m_res.body, b"LAZ4-FAKE-WEIGHTS");
    assert!(
        m_res
            .headers
            .get("Cache-Control")
            .is_some_and(|v| v.contains("immutable"))
    );
    assert_eq!(
        m_res.headers.get("X-Model-Sha256"),
        Some(&first_entry.sha256)
    );

    // 4. Schema-versioned GameReplay POST + GET round-trip (nested RulesetSpec)
    let replay = GameReplay::new(
        Seed::new("cf-seed-42").expect("seed"),
        3,
        20,
        RulesetSpec::try_from_config(&RulesetConfig::canonical()).expect("spec"),
        vec![json!({ "type": "step-move" })],
    );
    let r_body = serde_json::to_vec(&replay).expect("serialize replay");
    let r_post = handle_request(&req("POST", "/api/replays", r_body), &mut store);
    assert_eq!(r_post.status, 201);
    let r_post_json: Value = serde_json::from_slice(&r_post.body).expect("post json");
    let replay_id = r_post_json["id"].as_str().expect("id").to_owned();
    assert_eq!(r_post_json["actionCount"], 1);

    let r_get = handle_request(
        &req("GET", &format!("/api/replays/{replay_id}"), Vec::new()),
        &mut store,
    );
    assert_eq!(r_get.status, 200);
    let r_get_json: Value = serde_json::from_slice(&r_get.body).expect("get json");
    assert_eq!(r_get_json["replay"]["seed"], "cf-seed-42");

    // 5. Playtest camelCase WireRulesetConfig normalization & Wave-B coherence enforcement
    let wire_replay = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "cf-wire-seed",
        "playerCount": 3,
        "targetPoints": 20,
        "ruleset": sample_playtest_wire_ruleset("board-or-market", "open2"),
        "actions": [{ "type": "draft-market-card", "marketIdx": 0 }]
    });
    let w_post = handle_request(
        &req("POST", "/api/replays", serde_json::to_vec(&wire_replay).expect("ser")),
        &mut store,
    );
    assert_eq!(w_post.status, 201);
    let w_id = serde_json::from_slice::<Value>(&w_post.body).expect("json")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let w_get = handle_request(&req("GET", &format!("/api/replays/{w_id}"), Vec::new()), &mut store);
    assert_eq!(w_get.status, 200);
    let w_stored: Value = serde_json::from_slice(&w_get.body).expect("stored");
    assert_eq!(w_stored["replay"]["ruleset"]["deck"]["market"], "open2");
    assert_eq!(
        w_stored["replay"]["ruleset"]["powers"]["creativity"],
        "board-or-market"
    );

    // Reject illegal Wave-B combo (creativityMode=board-or-market with blind-deck)
    let illegal_wire = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "cf-illegal-seed",
        "playerCount": 3,
        "targetPoints": 20,
        "ruleset": sample_playtest_wire_ruleset("board-or-market", "blind-deck"),
        "actions": []
    });
    let illegal_post = handle_request(
        &req("POST", "/api/replays", serde_json::to_vec(&illegal_wire).expect("ser")),
        &mut store,
    );
    assert_eq!(illegal_post.status, 400);

    // Reject incoherent directly-POSTed nested RulesetSpec + whitespace-only seed
    let mut bad_nested = serde_json::to_value(&replay).expect("to_value");
    bad_nested["ruleset"]["deck"]["market"] = json!("blind-deck");
    bad_nested["ruleset"]["powers"]["creativity"] = json!("board-or-market");
    let bad_nested_post = handle_request(
        &req("POST", "/api/replays", serde_json::to_vec(&bad_nested).expect("ser")),
        &mut store,
    );
    assert_eq!(bad_nested_post.status, 400);

    let mut blank_seed_replay = serde_json::to_value(&replay).expect("to_value");
    blank_seed_replay["seed"] = json!("   ");
    let blank_seed_post = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&blank_seed_replay).expect("ser"),
        ),
        &mut store,
    );
    assert_eq!(blank_seed_post.status, 400);

    // Reject incompatible schema version
    let mut bad_replay = replay;
    bad_replay.ruleset_schema_version = 999;
    let bad_post = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&bad_replay).expect("ser"),
        ),
        &mut store,
    );
    assert_eq!(bad_post.status, 400);

    // Reject oversized replay payload with 413
    let oversize = vec![b' '; MAX_REPLAY_BYTES + 1];
    let too_big = handle_request(&req("POST", "/api/replays", oversize), &mut store);
    assert_eq!(too_big.status, 413);
}

#[test]
fn game_room_state_manages_seats_reconnects_and_actions() {
    assert!(validate_room_id("room_alpha-01").is_ok());
    assert!(validate_room_id("../bad").is_err());
    assert!(validate_room_id("   ").is_err());

    let mut room = GameRoomState::new("room-1", "seed-room", 2).expect("create room");
    let s1 = room
        .apply(RoomEvent::Join {
            player_name: "Mike".to_owned(),
        })
        .expect("join 1");
    assert_eq!(s1.seats.len(), 1);
    let s2 = room
        .apply(RoomEvent::Join {
            player_name: "Aria".to_owned(),
        })
        .expect("join 2");
    assert_eq!(s2.seats.len(), 2);

    // Room full -> 409 Conflict
    let full_err = room
        .apply(RoomEvent::Join {
            player_name: "Extra".to_owned(),
        })
        .expect_err("full");
    assert_eq!(full_err.status_code(), 409);

    // Leave + Reconnect + JSON roundtrip
    let after_leave = room.apply(RoomEvent::Leave { seat_index: 1 }).expect("leave");
    assert!(!after_leave.seats[1].connected);
    let after_rejoin = room
        .apply(RoomEvent::Reconnect { seat_index: 1 })
        .expect("reconnect");
    assert!(after_rejoin.seats[1].connected);

    let persisted = room.to_json().expect("serialize room");
    let mut restored = GameRoomState::from_json(&persisted).expect("restore room");

    // Action sequenced
    let s3 = restored
        .apply(RoomEvent::SubmitAction {
            seat_index: 0,
            action: json!({ "type": "step-move" }),
        })
        .expect("action");
    assert_eq!(s3.action_seq, 1);
}
