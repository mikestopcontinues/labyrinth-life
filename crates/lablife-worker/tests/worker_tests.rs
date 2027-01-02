use lablife_core::{
    BoardTopology, CommandMode, DefenseSlot, GameReplay, GoalSwapMode, LuckMode, MAX_SEED_LEN,
    PhilosophyMode, RULESET_SCHEMA_VERSION, RulesetSpec, SanctuaryScope, Seed,
    canonicalize_replay_json,
};
use lablife_worker::{
    DEFAULT_ROOM_TARGET_POINTS, DeckStore, IMMUTABLE_CACHE_CONTROL, IfNoneMatch, InMemoryStore,
    MAX_PLAYER_NAME_LEN, MAX_REPLAY_BYTES, ModelStore, REVALIDATE_CACHE_CONTROL, ReplayStore,
    RoomActionRecord, RoomEvent, RoomGameValidator, RoomMeta, RoomMutation, StoredDeckSummary,
    StoredReplayRecord, WorkerError, WorkerRequest, WorkerResult, canonical_deck_etag_for_seed,
    canonical_model_manifest, canonical_spec_hash, canonical_spec_hash_for_seed, deck_etag,
    evaluate_if_none_match, handle_request, is_immutable_model_id, list_canonical_models,
    list_canonical_models_json, parse_room_ruleset, replay_etag, resolve_canonical_model,
    resolve_canonical_model_json, validate_room_id,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;

fn req(method: &str, path: &str, body: Vec<u8>) -> WorkerRequest {
    WorkerRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        headers: BTreeMap::new(),
        body,
        now_iso: "2026-12-27T12:00:00Z".to_owned(),
    }
}

fn req_with_if_none_match(path: &str, if_none_match: &str) -> WorkerRequest {
    let mut headers = BTreeMap::new();
    headers.insert("If-None-Match".to_owned(), if_none_match.to_owned());
    WorkerRequest {
        method: "GET".to_owned(),
        path: path.to_owned(),
        headers,
        body: Vec::new(),
        now_iso: "2026-12-27T12:00:00Z".to_owned(),
    }
}

fn sample_v4_wire_ruleset(board: &str, command: &str) -> Value {
    json!({
        "board": board,
        "hazardMove": "stop",
        "freshHex": "off",
        "goalSwap": "draw2-pick1",
        "defense": {
            "slot": "know-how",
            "sanctuary": "self-or-perim",
            "luck": "draw3-keep3",
            "philosophy": "discard-blind-top"
        },
        "command": command,
        "stealth": "white-only",
        "charm": "flip-only",
        "chapters": "off",
        "sideHustle": "off",
        "greedReinvention": true
    })
}

fn legacy_v3_flat_ruleset() -> Value {
    json!({
        "id": "v8-kit1-double-crown",
        "name": "Kit #1",
        "description": "Legacy flat fixture",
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
        "marketMode": "open2",
        "creativityMode": "board-or-market"
    })
}

#[test]
fn health_decks_models_and_replays_roundtrip() {
    let manifest = canonical_model_manifest()
        .expect("canonical manifest")
        .clone();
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
        .insert(first_entry.path.clone(), b"LLNN-FAKE-WEIGHTS".to_vec());

    // 1. Health check
    let health = handle_request(&req("GET", "/api/health", Vec::new()), &mut store);
    assert_eq!(health.status, 200);
    let h_json: Value = serde_json::from_slice(&health.body).expect("json");
    assert_eq!(h_json["ok"], true);
    assert_eq!(h_json["service"], "lablife-worker");
    assert_eq!(h_json["rulesetSchemaVersion"], RULESET_SCHEMA_VERSION);

    // 2. Deterministic deck generation + D1 cache hit + must-revalidate ETag + 304 Not Modified
    let d1 = handle_request(&req("GET", "/api/decks/cf-seed-42", Vec::new()), &mut store);
    assert_eq!(d1.status, 200);
    assert_eq!(
        d1.headers.get("Cache-Control").map(String::as_str),
        Some(REVALIDATE_CACHE_CONTROL)
    );
    let d1_etag = d1.headers.get("ETag").expect("deck ETag").clone();
    let d1_json: Value = serde_json::from_slice(&d1.body).expect("deck json");
    assert_eq!(d1_json["seed"], "cf-seed-42");
    assert_eq!(d1_json["source"], "generated");
    assert_eq!(d1_json["cards"].as_array().map(Vec::len), Some(120));

    let d2 = handle_request(&req("GET", "/api/decks/cf-seed-42", Vec::new()), &mut store);
    assert_eq!(d2.status, 200);
    assert_eq!(d2.headers.get("ETag"), Some(&d1_etag));
    let d2_json: Value = serde_json::from_slice(&d2.body).expect("deck json 2");
    assert_eq!(d2_json["source"], "store");
    assert_eq!(d2_json["specHash"], d1_json["specHash"]);

    let d_304 = handle_request(
        &req_with_if_none_match("/api/decks/cf-seed-42", &d1_etag),
        &mut store,
    );
    assert_eq!(d_304.status, 304);
    assert_eq!(d_304.body, Vec::<u8>::new());
    assert_eq!(d_304.headers.get("ETag"), Some(&d1_etag));
    assert_eq!(
        d_304.headers.get("Cache-Control").map(String::as_str),
        Some(REVALIDATE_CACHE_CONTROL)
    );

    let list = handle_request(&req("GET", "/api/decks", Vec::new()), &mut store);
    assert_eq!(list.status, 200);
    let list_json: Value = serde_json::from_slice(&list.body).expect("list json");
    assert_eq!(list_json["decks"].as_array().map(Vec::len), Some(1));

    // Reject empty seed
    let bad_seed = handle_request(&req("GET", "/api/decks/   ", Vec::new()), &mut store);
    assert_eq!(bad_seed.status, 400);

    // 3. Model manifest listing + immutable R2 model delivery with ETag & 304 Not Modified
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

    let expected_model_cc = if is_immutable_model_id(&first_id) {
        IMMUTABLE_CACHE_CONTROL
    } else {
        REVALIDATE_CACHE_CONTROL
    };
    let m_res = handle_request(
        &req("GET", &format!("/api/models/{first_id}"), Vec::new()),
        &mut store,
    );
    assert_eq!(m_res.status, 200);
    assert_eq!(m_res.body, b"LLNN-FAKE-WEIGHTS");
    assert_eq!(
        m_res.headers.get("Cache-Control").map(String::as_str),
        Some(expected_model_cc)
    );
    assert!(is_immutable_model_id("mp.alphazero.v13"));
    assert!(!is_immutable_model_id("mp.alphazero.active"));
    assert!(!is_immutable_model_id("audience.cqr.mp"));
    assert_eq!(
        m_res.headers.get("X-Model-Sha256"),
        Some(&first_entry.sha256)
    );
    let m_etag = m_res.headers.get("ETag").expect("model ETag").clone();
    assert_eq!(m_etag, format!("\"{}\"", first_entry.sha256));

    let m_304 = handle_request(
        &req_with_if_none_match(&format!("/api/models/{first_id}"), &m_etag),
        &mut store,
    );
    assert_eq!(m_304.status, 304);
    assert_eq!(m_304.body, Vec::<u8>::new());
    assert_eq!(m_304.headers.get("ETag"), Some(&m_etag));
    assert_eq!(
        m_304.headers.get("X-Model-Sha256"),
        Some(&first_entry.sha256)
    );

    // 4. Schema-versioned GameReplay POST + GET round-trip + immutable ETag + 304 Not Modified
    let replay = GameReplay::new(
        Seed::new("cf-seed-42").expect("seed"),
        3,
        20,
        RulesetSpec::canonical(),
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
    assert_eq!(
        r_get.headers.get("Cache-Control").map(String::as_str),
        Some(IMMUTABLE_CACHE_CONTROL)
    );
    let r_etag = r_get.headers.get("ETag").expect("replay ETag").clone();
    assert_eq!(r_etag, replay_etag(&replay_id));
    let r_get_json: Value = serde_json::from_slice(&r_get.body).expect("get json");
    assert_eq!(r_get_json["replay"]["seed"], "cf-seed-42");

    let r_304 = handle_request(
        &req_with_if_none_match(&format!("/api/replays/{replay_id}"), &r_etag),
        &mut store,
    );
    assert_eq!(r_304.status, 304);
    assert_eq!(r_304.body, Vec::<u8>::new());
    assert_eq!(r_304.headers.get("ETag"), Some(&r_etag));

    // Missing replay with If-None-Match: * must still return 404
    let r_missing = handle_request(
        &req_with_if_none_match("/api/replays/rpl-0000000000000000", "*"),
        &mut store,
    );
    assert_eq!(r_missing.status, 404);

    // 5. Canonical RulesetSpec v4 round-trip & strict rejection of legacy v3 flat payloads
    let v4_replay = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "cf-wire-seed",
        "playerCount": 3,
        "targetPoints": 20,
        "ruleset": sample_v4_wire_ruleset("pm18", "canon5"),
        "actions": [{ "type": "power-sanctuary", "protectSelf": true, "target": { "kind": "card", "cardId": 4 } }]
    });
    let w_post = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&v4_replay).expect("ser"),
        ),
        &mut store,
    );
    assert_eq!(w_post.status, 201);
    let w_id = serde_json::from_slice::<Value>(&w_post.body).expect("json")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let w_get = handle_request(
        &req("GET", &format!("/api/replays/{w_id}"), Vec::new()),
        &mut store,
    );
    assert_eq!(w_get.status, 200);
    let w_stored: Value = serde_json::from_slice(&w_get.body).expect("stored");
    assert_eq!(w_stored["replay"]["ruleset"]["board"], "pm18");
    assert_eq!(w_stored["replay"]["ruleset"]["command"], "canon5");

    // Legacy v3 flat ruleset payloads must be rejected with HTTP 400 (zero compat shim).
    let legacy_replay = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "cf-legacy-seed",
        "playerCount": 3,
        "targetPoints": 20,
        "ruleset": legacy_v3_flat_ruleset(),
        "actions": []
    });
    let legacy_post = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&legacy_replay).expect("ser"),
        ),
        &mut store,
    );
    assert_eq!(legacy_post.status, 400);

    // Reject invalid defense tagged-union shape (missing required fields / invalid sanctuary scope) + blank seed
    let mut bad_nested = serde_json::to_value(&replay).expect("to_value");
    bad_nested["ruleset"]["defense"] = json!({
        "slot": "know-how",
        "sanctuary": "none",
        "luck": "draw3-keep3",
        "philosophy": "discard-blind-top"
    });
    let bad_nested_post = handle_request(
        &req(
            "POST",
            "/api/replays",
            serde_json::to_vec(&bad_nested).expect("ser"),
        ),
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
fn oncelock_caches_and_if_none_match_semantics() {
    // OnceLock returns identical static references across calls (zero re-parsing)
    let h1 = canonical_spec_hash().expect("spec hash 1");
    let h2 = canonical_spec_hash_for_seed("seed-alpha").expect("spec hash 2");
    let h3 = canonical_spec_hash_for_seed("seed-beta").expect("spec hash 3");
    assert_eq!(h1, h2);
    assert_eq!(h2, h3);
    assert!(std::ptr::eq(h1, h2));
    assert!(canonical_spec_hash_for_seed("   ").is_err());

    let m1 = canonical_model_manifest().expect("manifest 1");
    let m2 = canonical_model_manifest().expect("manifest 2");
    assert!(std::ptr::eq(m1, m2));

    let list_json_1 = list_canonical_models_json().expect("models json 1");
    let list_json_2 = list_canonical_models_json().expect("models json 2");
    assert!(std::ptr::eq(list_json_1, list_json_2));

    let first_id = &list_canonical_models().expect("models")[0].id;
    let entry_json_1 = resolve_canonical_model_json(first_id).expect("entry json 1");
    let entry_json_2 = resolve_canonical_model_json(first_id).expect("entry json 2");
    assert!(std::ptr::eq(entry_json_1, entry_json_2));

    // Distinct seeds produce distinct deterministic ETags
    let etag_a = deck_etag("seed-a", h1);
    let etag_b = deck_etag("seed-b", h1);
    assert_ne!(etag_a, etag_b);
    assert_eq!(etag_a, deck_etag("seed-a", h1));

    // RFC 9110 weak comparison for If-None-Match
    assert_eq!(evaluate_if_none_match(None, &etag_a), IfNoneMatch::None);
    assert_eq!(
        evaluate_if_none_match(Some("  "), &etag_a),
        IfNoneMatch::None
    );
    assert_eq!(
        evaluate_if_none_match(Some("*"), &etag_a),
        IfNoneMatch::Wildcard
    );
    assert_eq!(
        evaluate_if_none_match(Some(&etag_a), &etag_a),
        IfNoneMatch::Match
    );
    assert_eq!(
        evaluate_if_none_match(Some(&format!("W/{etag_a}")), &etag_a),
        IfNoneMatch::Match
    );
    assert_eq!(
        evaluate_if_none_match(Some(&format!("\"other\", {etag_a}")), &etag_a),
        IfNoneMatch::Match
    );
    assert_eq!(
        evaluate_if_none_match(Some(&etag_b), &etag_a),
        IfNoneMatch::NoMatch
    );
}

#[test]
fn room_meta_rules_authority_enforces_legality_turn_order_and_connected_seats() {
    assert!(validate_room_id("room_alpha-01").is_ok());
    assert!(validate_room_id("../bad").is_err());
    assert!(validate_room_id("   ").is_err());

    let mut room = RoomMeta::new("room-1", "seed-room", 2).expect("create room");
    assert_eq!(room.target_points, DEFAULT_ROOM_TARGET_POINTS);
    let m1 = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "Mike".to_owned(),
        })
        .expect("join 1");
    let RoomMutation::SeatsUpdated {
        seats_json: seats_after_1,
        snapshot: s1,
    } = m1
    else {
        panic!("expected SeatsUpdated on join 1");
    };
    assert_eq!(s1.seats.len(), 1);
    assert_ne!(seats_after_1, "");

    let m2 = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "Aria".to_owned(),
        })
        .expect("join 2");
    let RoomMutation::SeatsUpdated { snapshot: s2, .. } = m2 else {
        panic!("expected SeatsUpdated on join 2");
    };
    assert_eq!(s2.seats.len(), 2);

    // Room full -> 409 Conflict
    let full_err = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "Extra".to_owned(),
        })
        .expect_err("full");
    assert_eq!(full_err.status_code(), 409);

    // Direct unvalidated SubmitAction via apply_seat_event must be rejected with 400
    let unvalidated = room
        .apply_seat_event(RoomEvent::SubmitAction {
            seat_index: 0,
            action: json!({ "type": "step-move" }),
        })
        .expect_err("submit-action must require rules validation");
    assert_eq!(unvalidated.status_code(), 400);

    // Leave + Reconnect + row roundtrip
    let RoomMutation::SeatsUpdated {
        snapshot: after_leave,
        ..
    } = room
        .apply_seat_event(RoomEvent::Leave { seat_index: 1 })
        .expect("leave")
    else {
        panic!("expected SeatsUpdated on leave");
    };
    assert!(!after_leave.seats[1].connected);

    let RoomMutation::SeatsUpdated {
        seats_json,
        snapshot: after_rejoin,
    } = room
        .apply_seat_event(RoomEvent::Reconnect { seat_index: 1 })
        .expect("reconnect")
    else {
        panic!("expected SeatsUpdated on reconnect");
    };
    assert!(after_rejoin.seats[1].connected);

    // Rehydrate O(1) metadata row + rules validator
    let ruleset_json = room.ruleset_json().expect("ruleset json");
    let mut restored = RoomMeta::from_row(
        &room.room_id,
        room.seed.as_str(),
        room.max_players,
        room.target_points,
        &ruleset_json,
        &seats_json,
        room.action_seq,
    )
    .expect("restore meta row");
    let mut validator = RoomGameValidator::new(
        restored.seed.as_str(),
        restored.max_players,
        restored.target_points,
        &restored.ruleset,
        &[],
    )
    .expect("create validator");

    assert_eq!(validator.acting_seat(), Some(0));
    let legal_turn0 = validator.legal_actions(8);
    let first_legal = legal_turn0
        .first()
        .copied()
        .expect("legal action on turn 0");
    let first_legal_json = serde_json::to_value(first_legal).expect("serialize legal action");

    // Wrong-turn seat (seat 1 trying to act on seat 0's turn) -> 409 Conflict
    let wrong_turn = validator
        .stage_submit_action(&mut restored, 1, first_legal_json.clone())
        .expect_err("wrong turn must fail");
    assert_eq!(wrong_turn.status_code(), 409);
    assert_eq!(restored.action_seq, 0);

    // Malformed GameAction -> 400 BadRequest
    let malformed = validator
        .stage_submit_action(&mut restored, 0, json!({ "type": "not-a-real-action" }))
        .expect_err("malformed action must fail");
    assert_eq!(malformed.status_code(), 400);

    // Illegal GameAction for current phase (DeclinePower during SetupGoal) -> 400 BadRequest
    let illegal = validator
        .stage_submit_action(&mut restored, 0, json!("DeclinePower"))
        .expect_err("illegal action for SetupGoal must fail");
    assert_eq!(illegal.status_code(), 400);
    assert_eq!(restored.action_seq, 0);

    // Disconnected seat cannot submit even a legal action -> 409 Conflict
    restored
        .apply_seat_event(RoomEvent::Leave { seat_index: 0 })
        .expect("disconnect seat 0");
    let disconnected_err = validator
        .stage_submit_action(&mut restored, 0, first_legal_json)
        .expect_err("disconnected seat must be rejected");
    assert_eq!(disconnected_err.status_code(), 409);
    assert_eq!(restored.action_seq, 0);

    // Reconnect seat 0, then play 12 real legal turns in lockstep verifying O(1) action rows
    restored
        .apply_seat_event(RoomEvent::Reconnect { seat_index: 0 })
        .expect("reconnect seat 0");
    let mut log: Vec<RoomActionRecord> = Vec::new();
    let mut max_action_bytes = 0usize;
    for expected_seq in 1_u64..=12 {
        let seat_index = validator.acting_seat().expect("active seat");
        let legal = validator.legal_actions(8);
        let next_legal = legal.first().copied().expect("legal action");
        let action_val = serde_json::to_value(next_legal).expect("to value");
        let outcome = validator
            .stage_submit_action(&mut restored, seat_index, action_val)
            .expect("submit legal action");
        validator.commit_staged();
        let RoomMutation::ActionAppended { action, snapshot } = outcome else {
            panic!("expected ActionAppended on SubmitAction");
        };
        assert_eq!(action.seq, expected_seq);
        assert_eq!(action.seat_index, seat_index);
        assert_eq!(snapshot.action_seq, expected_seq);
        max_action_bytes = max_action_bytes.max(action.action_json.len());
        log.push(action);
    }

    assert_eq!(log.len(), 12);
    assert_eq!(restored.snapshot().action_seq, 12);
    assert!(
        max_action_bytes < 128,
        "expected O(1) per-turn action_json, got {max_action_bytes} bytes"
    );

    // Unknown seat rejected with 404 without bumping action_seq
    let bad_seat = validator
        .stage_submit_action(&mut restored, 5, json!("DeclinePower"))
        .expect_err("unknown seat");
    assert_eq!(bad_seat.status_code(), 404);
    assert_eq!(restored.action_seq, 12);

    // Rehydrating validator from committed log matches live action_seq & acting_seat
    let committed: Vec<lablife_rules::types::GameAction> = log
        .iter()
        .map(|rec| serde_json::from_str(&rec.action_json).expect("decode action"))
        .collect();
    let rehydrated = RoomGameValidator::new(
        restored.seed.as_str(),
        restored.max_players,
        restored.target_points,
        &restored.ruleset,
        &committed,
    )
    .expect("rehydrate validator");
    assert_eq!(rehydrated.action_seq(), 12);
    assert_eq!(rehydrated.acting_seat(), validator.acting_seat());

    // Custom ruleset + out-of-range target_points validation on RoomMeta::new_with_rules
    let wire_spec =
        parse_room_ruleset(Some(sample_v4_wire_ruleset("pm18", "canon5"))).expect("parse v4");
    assert_eq!(
        wire_spec,
        RulesetSpec {
            board: BoardTopology::Playmat18,
            command: CommandMode::Canon5,
            goal_swap: GoalSwapMode::Draw2Pick1,
            defense: DefenseSlot::KnowHow {
                sanctuary: SanctuaryScope::SelfOrPerimeter,
                luck: LuckMode::Draw3Keep3,
                philosophy: PhilosophyMode::DiscardBlindTop,
            },
            ..RulesetSpec::canonical()
        }
    );
    let custom_room =
        RoomMeta::new_with_rules("custom-1", "seed-custom", 3, 18, wire_spec).expect("custom room");
    assert_eq!(custom_room.target_points, 18);
    assert_eq!(custom_room.ruleset, wire_spec);

    let bad_target = RoomMeta::new_with_rules("custom-2", "seed-custom", 3, 2, wire_spec)
        .expect_err("target < 3 must fail");
    assert_eq!(bad_target.status_code(), 400);

    // Legacy v3 flat ruleset must be rejected by RoomMeta parser.
    let legacy_rules = parse_room_ruleset(Some(legacy_v3_flat_ruleset()))
        .expect_err("legacy flat ruleset must fail");
    assert_eq!(legacy_rules.status_code(), 400);
}

#[test]
fn is_immutable_model_id_edge_cases() {
    for valid in [
        "mp.alphazero.v1",
        "mp.alphazero.v10",
        "mp.alphazero.v13",
        "foo.v1.v2",
    ] {
        assert!(
            is_immutable_model_id(valid),
            "expected '{valid}' to be treated as immutable"
        );
    }

    for mutable_or_invalid in [
        "",
        ".v1",
        "   .v1",
        "v1",
        "foo.v",
        "foo.v0",
        "foo.v01",
        "foo.v00",
        "foo.v1.active",
        "mp.alphazero.active",
        "audience.cqr.mp",
    ] {
        assert!(
            !is_immutable_model_id(mutable_or_invalid),
            "expected '{mutable_or_invalid}' NOT to be treated as immutable"
        );
    }
}

#[test]
fn room_meta_rejects_duplicate_and_oversized_player_names() {
    let mut room = RoomMeta::new("name-check-room", "  room-seed  ", 4).expect("create room");
    assert_eq!(room.seed.as_str(), "room-seed");

    // Empty / whitespace-only rejected with 400
    let empty_err = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "   ".to_owned(),
        })
        .expect_err("empty name");
    assert_eq!(empty_err.status_code(), 400);

    // Oversized ASCII (> MAX_PLAYER_NAME_LEN) rejected with 400
    let long_ascii_err = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "a".repeat(MAX_PLAYER_NAME_LEN + 1),
        })
        .expect_err("oversized ASCII name");
    assert_eq!(long_ascii_err.status_code(), 400);

    // Oversized multibyte Unicode (> MAX_PLAYER_NAME_LEN chars) rejected with 400
    let long_unicode_err = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "é".repeat(MAX_PLAYER_NAME_LEN + 1),
        })
        .expect_err("oversized Unicode name");
    assert_eq!(long_unicode_err.status_code(), 400);
    assert_eq!(room.seats.len(), 0);

    // Exact MAX_PLAYER_NAME_LEN boundary (including outer whitespace that trims to 64) succeeds
    let max_ascii = "a".repeat(MAX_PLAYER_NAME_LEN);
    room.apply_seat_event(RoomEvent::Join {
        player_name: format!("  {max_ascii}  "),
    })
    .expect("64-char trimmed name succeeds");
    assert_eq!(room.seats.len(), 1);
    assert_eq!(room.seats[0].player_name, max_ascii);

    // Exact MAX_PLAYER_NAME_LEN multibyte Unicode succeeds
    let max_unicode = "é".repeat(MAX_PLAYER_NAME_LEN);
    room.apply_seat_event(RoomEvent::Join {
        player_name: max_unicode.clone(),
    })
    .expect("64-char Unicode name succeeds");
    assert_eq!(room.seats.len(), 2);

    // Join normal player, then verify duplicate exact & whitespace-padded joins fail with 409
    room.apply_seat_event(RoomEvent::Join {
        player_name: "Mike".to_owned(),
    })
    .expect("join Mike");
    assert_eq!(room.seats.len(), 3);

    let dup_exact = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "Mike".to_owned(),
        })
        .expect_err("duplicate exact player_name");
    assert_eq!(dup_exact.status_code(), 409);

    let dup_trimmed = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "  Mike  ".to_owned(),
        })
        .expect_err("duplicate trimmed player_name");
    assert_eq!(dup_trimmed.status_code(), 409);

    // Disconnected seat still owns player_name (must use Reconnect, not duplicate Join)
    room.apply_seat_event(RoomEvent::Leave { seat_index: 2 })
        .expect("leave Mike");
    let dup_while_disconnected = room
        .apply_seat_event(RoomEvent::Join {
            player_name: "Mike".to_owned(),
        })
        .expect_err("duplicate player_name after leave");
    assert_eq!(dup_while_disconnected.status_code(), 409);
    assert_eq!(room.seats.len(), 3);

    // Distinct case-sensitive name succeeds into remaining seat
    room.apply_seat_event(RoomEvent::Join {
        player_name: "mike".to_owned(),
    })
    .expect("distinct case name succeeds");
    assert_eq!(room.seats.len(), 4);
}

#[test]
fn missing_model_object_returns_404_on_if_none_match_and_wildcard() {
    let manifest = canonical_model_manifest()
        .expect("canonical manifest")
        .clone();
    let v13_entry = manifest
        .get("mp.alphazero.v13")
        .expect("mp.alphazero.v13 in manifest")
        .clone();
    let active_entry = manifest
        .get("mp.alphazero.active")
        .expect("mp.alphazero.active in manifest")
        .clone();

    let mut store = InMemoryStore::with_manifest(manifest);

    for (model_id, sha256) in [
        ("mp.alphazero.v13", v13_entry.sha256.as_str()),
        ("mp.alphazero.active", active_entry.sha256.as_str()),
    ] {
        let path = format!("/api/models/{model_id}");
        let etag = format!("\"{sha256}\"");
        let weak_etag = format!("W/{etag}");

        let plain = handle_request(&req("GET", &path, Vec::new()), &mut store);
        assert_eq!(plain.status, 404, "plain GET on missing {model_id}");

        let inm_match = handle_request(&req_with_if_none_match(&path, &etag), &mut store);
        assert_eq!(
            inm_match.status, 404,
            "If-None-Match exact ETag on missing {model_id} must return 404, not 304"
        );

        let inm_weak = handle_request(&req_with_if_none_match(&path, &weak_etag), &mut store);
        assert_eq!(
            inm_weak.status, 404,
            "If-None-Match weak ETag on missing {model_id} must return 404, not 304"
        );

        let inm_wild = handle_request(&req_with_if_none_match(&path, "*"), &mut store);
        assert_eq!(
            inm_wild.status, 404,
            "If-None-Match wildcard on missing {model_id} must return 404, not 304"
        );
    }

    // Once present in store, both exact ETag and wildcard return 304 with proper Cache-Control
    store
        .models
        .insert(v13_entry.path.clone(), b"LLNN-V13-BYTES".to_vec());
    let v13_etag = format!("\"{}\"", v13_entry.sha256);
    for inm in [v13_etag.as_str(), "*"] {
        let res = handle_request(
            &req_with_if_none_match("/api/models/mp.alphazero.v13", inm),
            &mut store,
        );
        assert_eq!(res.status, 304);
        assert_eq!(res.body, Vec::<u8>::new());
        assert_eq!(res.headers.get("ETag"), Some(&v13_etag));
        assert_eq!(
            res.headers.get("Cache-Control").map(String::as_str),
            Some(IMMUTABLE_CACHE_CONTROL)
        );
        assert_eq!(res.headers.get("X-Model-Sha256"), Some(&v13_entry.sha256));
    }
}

#[test]
fn trimmed_seed_deck_etag_and_cache_parity() {
    let spec_hash = canonical_spec_hash().expect("spec hash");
    let clean_etag = deck_etag("cf-trim-seed", spec_hash);
    let padded_etag = deck_etag("  cf-trim-seed  ", spec_hash);
    assert_eq!(clean_etag, padded_etag);

    let canonical_clean = canonical_deck_etag_for_seed("cf-trim-seed").expect("clean etag");
    let canonical_padded = canonical_deck_etag_for_seed("  cf-trim-seed\t\n").expect("padded etag");
    assert_eq!(canonical_clean, clean_etag);
    assert_eq!(canonical_padded, clean_etag);
    assert!(canonical_deck_etag_for_seed("   ").is_err());

    // Uncached deck with If-None-Match: * must NOT blindly return 304 before consulting store;
    // it materializes & persists the deck (200), after which If-None-Match: * returns 304.
    let mut store = InMemoryStore::default();
    let wildcard_miss = handle_request(
        &req_with_if_none_match("/api/decks/cf-wildcard-seed", "*"),
        &mut store,
    );
    assert_eq!(wildcard_miss.status, 200);
    let wildcard_json: Value = serde_json::from_slice(&wildcard_miss.body).expect("wildcard json");
    assert_eq!(wildcard_json["source"], "generated");
    let wildcard_hit = handle_request(
        &req_with_if_none_match("/api/decks/cf-wildcard-seed", "*"),
        &mut store,
    );
    assert_eq!(wildcard_hit.status, 304);

    let d1 = handle_request(
        &req("GET", "/api/decks/cf-trim-seed", Vec::new()),
        &mut store,
    );
    assert_eq!(d1.status, 200);
    assert_eq!(d1.headers.get("ETag"), Some(&clean_etag));
    let d1_json: Value = serde_json::from_slice(&d1.body).expect("d1 json");
    assert_eq!(d1_json["source"], "generated");
    assert_eq!(d1_json["seed"], "cf-trim-seed");

    // Whitespace-padded seed hits the exact same store key and returns the exact same ETag
    let d2 = handle_request(
        &req("GET", "/api/decks/  cf-trim-seed  ", Vec::new()),
        &mut store,
    );
    assert_eq!(d2.status, 200);
    assert_eq!(d2.headers.get("ETag"), Some(&clean_etag));
    let d2_json: Value = serde_json::from_slice(&d2.body).expect("d2 json");
    assert_eq!(d2_json["source"], "store");
    assert_eq!(d2_json["seed"], "cf-trim-seed");

    let d3 = handle_request(
        &req_with_if_none_match("/api/decks/  cf-trim-seed  ", &clean_etag),
        &mut store,
    );
    assert_eq!(d3.status, 304);
    assert_eq!(d3.body, Vec::<u8>::new());
    assert_eq!(d3.headers.get("ETag"), Some(&clean_etag));
    assert_eq!(
        d3.headers.get("Cache-Control").map(String::as_str),
        Some(REVALIDATE_CACHE_CONTROL)
    );
}

#[test]
fn auth_error_status_codes_seed_cap_and_core_replay_parity() {
    assert_eq!(
        WorkerError::Unauthorized("missing token".to_owned()).status_code(),
        401
    );
    assert_eq!(
        WorkerError::Forbidden("wrong seat".to_owned()).status_code(),
        403
    );

    let mut store = InMemoryStore::default();

    // Oversized seed (> 128 chars) is rejected with HTTP 400 on GET /api/decks/:seed
    let oversize_seed = "s".repeat(MAX_SEED_LEN + 1);
    let oversize_deck_res = handle_request(
        &req("GET", &format!("/api/decks/{oversize_seed}"), Vec::new()),
        &mut store,
    );
    assert_eq!(oversize_deck_res.status, 400);

    // Exact 128-char seed succeeds
    let max_seed = "s".repeat(MAX_SEED_LEN);
    assert!(canonical_spec_hash_for_seed(&max_seed).is_ok());
    assert!(canonical_spec_hash_for_seed(&oversize_seed).is_err());

    // Worker POST /api/replays produces bit-for-bit identical ID to lablife_core::canonicalize_replay_json
    let wire_payload = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "core-worker-parity",
        "playerCount": 3,
        "targetPoints": 20,
        "ruleset": sample_v4_wire_ruleset("open", "hijack3"),
        "actions": [{ "type": "step-move" }]
    })
    .to_string();
    let expected = canonicalize_replay_json(&wire_payload).expect("core canonicalizes");
    let post_res = handle_request(
        &req("POST", "/api/replays", wire_payload.into_bytes()),
        &mut store,
    );
    assert_eq!(post_res.status, 201);
    let post_json: Value = serde_json::from_slice(&post_res.body).expect("post json");
    assert_eq!(post_json["id"], expected.id);

    // Out-of-range targetPoints and oversized seed rejected with HTTP 400
    let bad_target = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": "bad-target",
        "playerCount": 2,
        "targetPoints": 201,
        "ruleset": sample_v4_wire_ruleset("open", "hijack3"),
        "actions": []
    })
    .to_string();
    let bad_target_res = handle_request(
        &req("POST", "/api/replays", bad_target.into_bytes()),
        &mut store,
    );
    assert_eq!(bad_target_res.status, 400);

    let bad_seed_replay = json!({
        "rulesetSchemaVersion": RULESET_SCHEMA_VERSION,
        "seed": oversize_seed,
        "playerCount": 2,
        "targetPoints": 20,
        "ruleset": sample_v4_wire_ruleset("open", "hijack3"),
        "actions": []
    })
    .to_string();
    let bad_seed_res = handle_request(
        &req("POST", "/api/replays", bad_seed_replay.into_bytes()),
        &mut store,
    );
    assert_eq!(bad_seed_res.status, 400);
}

#[test]
fn replay_etag_avoids_percent_encoding_collisions() {
    assert_eq!(
        replay_etag("rpl-0123456789abcdef"),
        "\"rpl-0123456789abcdef\""
    );
    let spaced = replay_etag("a b");
    let percent = replay_etag("a%20b");
    assert_ne!(
        spaced, percent,
        "strong ETags for 'a b' and 'a%20b' must never collide"
    );
    assert_eq!(percent, "\"a%20b\"");
    assert!(spaced.starts_with("\"rpl-") && spaced.ends_with('"'));

    // Empty, quote, and backslash IDs are hashed into valid RFC 9110 strong ETags
    for raw in ["", "bad\"quote", "back\\slash", "line\nbreak"] {
        let tag = replay_etag(raw);
        assert!(tag.starts_with("\"rpl-") && tag.ends_with('"'));
    }
}

struct CountingModelStore {
    inner: InMemoryStore,
    has_calls: Cell<usize>,
    get_bytes_calls: Cell<usize>,
}

impl DeckStore for CountingModelStore {
    fn list_decks(&self) -> WorkerResult<Vec<StoredDeckSummary>> {
        self.inner.list_decks()
    }
    fn get_deck(
        &self,
        seed: &str,
        spec_hash: &str,
    ) -> WorkerResult<Option<lablife_core::GeneratedDeck>> {
        self.inner.get_deck(seed, spec_hash)
    }
    fn put_deck(
        &mut self,
        deck: &lablife_core::GeneratedDeck,
        created_at: &str,
    ) -> WorkerResult<()> {
        self.inner.put_deck(deck, created_at)
    }
}

impl ModelStore for CountingModelStore {
    fn manifest(&self) -> Option<&lablife_core::ModelManifest> {
        self.inner.manifest()
    }
    fn has_model(&self, r2_key: &str) -> WorkerResult<bool> {
        self.has_calls.set(self.has_calls.get() + 1);
        self.inner.has_model(r2_key)
    }
    fn get_model_bytes(&self, r2_key: &str) -> WorkerResult<Option<Vec<u8>>> {
        self.get_bytes_calls.set(self.get_bytes_calls.get() + 1);
        self.inner.get_model_bytes(r2_key)
    }
}

impl ReplayStore for CountingModelStore {
    fn get_replay(&self, id: &str) -> WorkerResult<Option<StoredReplayRecord>> {
        self.inner.get_replay(id)
    }
    fn put_replay(&mut self, record: StoredReplayRecord) -> WorkerResult<()> {
        self.inner.put_replay(record)
    }
}

#[test]
fn model_if_none_match_304_skips_loading_full_model_bytes() {
    let manifest = canonical_model_manifest()
        .expect("canonical manifest")
        .clone();
    let v13 = manifest
        .get("mp.alphazero.v13")
        .expect("mp.alphazero.v13")
        .clone();
    let mut inner = InMemoryStore::with_manifest(manifest);
    inner
        .models
        .insert(v13.path.clone(), b"HEAVY-MODEL-BYTES".to_vec());

    let mut store = CountingModelStore {
        inner,
        has_calls: Cell::new(0),
        get_bytes_calls: Cell::new(0),
    };
    let etag = format!("\"{}\"", v13.sha256);

    // 304 Not Modified must check metadata via has_model() without reading full bytes
    let res_304 = handle_request(
        &req_with_if_none_match("/api/models/mp.alphazero.v13", &etag),
        &mut store,
    );
    assert_eq!(res_304.status, 304);
    assert_eq!(store.has_calls.get(), 1);
    assert_eq!(store.get_bytes_calls.get(), 0);

    // 200 OK reads full model bytes once
    let res_200 = handle_request(
        &req("GET", "/api/models/mp.alphazero.v13", Vec::new()),
        &mut store,
    );
    assert_eq!(res_200.status, 200);
    assert_eq!(res_200.body, b"HEAVY-MODEL-BYTES");
    assert_eq!(store.get_bytes_calls.get(), 1);
}

#[test]
fn parse_room_ruleset_and_validator_accept_void_keep_goal_hand() {
    let mut raw = sample_v4_wire_ruleset("open", "hijack3");
    raw["goalSwap"] = json!("keep-goal-hand");
    let parsed = parse_room_ruleset(Some(raw)).expect("parse keep-goal-hand ruleset");
    assert_eq!(parsed.goal_swap, GoalSwapMode::KeepGoalHand);

    let room = RoomMeta::new_with_rules("kgh-room-1", "kgh-seed", 2, 20, parsed).expect("room");
    assert_eq!(room.ruleset.goal_swap, GoalSwapMode::KeepGoalHand);

    let validator = RoomGameValidator::new(
        room.seed.as_str(),
        room.max_players,
        room.target_points,
        &room.ruleset,
        &[],
    )
    .expect("validator with keep-goal-hand");
    assert_eq!(validator.action_seq(), 0);
}
