use lablife_core::{
    GameReplay, ModelManifest, RULESET_SCHEMA_VERSION, RulesetConfig, RulesetSpec, Seed,
};
use lablife_worker::{
    GameRoomState, InMemoryStore, RoomEvent, WorkerRequest, handle_request,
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

#[test]
fn health_decks_models_and_replays_roundtrip() {
    let manifest_toml = include_str!("../../../data/models/manifest.toml");
    let manifest = ModelManifest::from_toml_str(manifest_toml).expect("parse manifest");
    let first_id = manifest.models.keys().next().expect("at least one model").clone();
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

    // 3. Immutable R2 model delivery with ETag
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

    // 4. Schema-versioned GameReplay POST + GET round-trip + invalid schema rejection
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
}

#[test]
fn game_room_state_manages_seats_and_actions() {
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
    // Room full
    assert!(
        room.apply(RoomEvent::Join {
            player_name: "Extra".to_owned(),
        })
        .is_err()
    );
    // Action sequenced
    let s3 = room
        .apply(RoomEvent::SubmitAction {
            seat_index: 0,
            action: json!({ "type": "step-move" }),
        })
        .expect("action");
    assert_eq!(s3.action_seq, 1);
}
