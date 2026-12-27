#![allow(clippy::unwrap_used)]

use lablife_labd::{LabdConfig, LabdState, build_router, ensure_pq_tls_provider};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::net::TcpListener;

#[test]
fn pq_tls_provider_prefers_x25519_mlkem768() {
    ensure_pq_tls_provider();
    let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
    assert_eq!(
        provider.kx_groups[0].name(),
        rustls::NamedGroup::X25519MLKEM768
    );
}

async fn spawn_test_server(data_dir: PathBuf) -> (String, tokio::task::JoinHandle<()>) {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = LabdConfig::from_env(Some(data_dir), repo_root, None);
    let state = LabdState::init(cfg).await.unwrap();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn labd_serves_manifest_priority_sweep_rater_and_jobs_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("lablife-labd-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("audience")).unwrap();
    std::fs::create_dir_all(tmp.join("pages")).unwrap();
    std::fs::write(
        tmp.join("pages/sample-note.json"),
        r#"{"slug":"sample-note","title":"Sample Note","section":"rules","body":"ok"}"#,
    )
    .unwrap();

    let (base, handle) = spawn_test_server(tmp.clone()).await;
    ensure_pq_tls_provider();
    let client = reqwest::Client::new();

    // 1. Health & Manifest
    let health: Value = client
        .get(format!("{base}/api/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["ok"], true);

    let manifest: Value = client
        .get(format!("{base}/api/manifest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(manifest["screens"]["rules"].is_string());
    assert!(manifest["pages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["slug"] == "sample-note"));

    // 2. Dynamic page lookup
    let page: Value = client
        .get(format!("{base}/api/pages/sample-note"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page["spec"]["title"], "Sample Note");

    // 3. Priority queue persistence + deduplication
    let prio_item = json!({
        "axes": {
            "board": "pm18",
            "turn_order": "choice",
            "hazards": "physical-only",
            "void_rule": "optional-swap",
            "hazard_move": "ricochet",
            "luck": "draw2-keep3",
            "sanctuary_slot": "none",
            "sanctuary_mode": "none",
            "command": "hijack3",
            "rules_weight": 5,
            "move_steps": "5",
            "power_use": "optional",
            "fresh_hex": "once-per-turn",
            "goal_swap": "crossroads3",
            "deck_exhaustion": "reshuffle"
        },
        "players": 4,
        "target": 18,
        "minGames": 16
    });
    let added: Value = client
        .post(format!("{base}/api/priority"))
        .json(&prio_item)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(added["deduplicated"], false);
    assert_eq!(added["pendingCount"], 1);

    let dedup: Value = client
        .post(format!("{base}/api/priority"))
        .json(&prio_item)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dedup["deduplicated"], true);
    assert_eq!(dedup["pendingCount"], 1);

    // Reject 6P and incoherent rulesets (e.g. OpenMarket + Crossroads3) with HTTP 400
    let bad_6p = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": prio_item["axes"],
            "players": 6,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_6p.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bad_axes = prio_item["axes"].clone();
    bad_axes["market_mode"] = json!("open-3");
    let bad_combo = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_axes,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_combo.status(), reqwest::StatusCode::BAD_REQUEST);

    // Reject Creativity=board-or-market without OpenMarket and unknown Wave-A/B strings (no silent coercion)
    let mut bad_creat = prio_item["axes"].clone();
    bad_creat["market_mode"] = json!("blind-deck");
    bad_creat["creativity_mode"] = json!("board-or-market");
    let resp_creat = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_creat,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_creat.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bogus_mkt = prio_item["axes"].clone();
    bogus_mkt["market_mode"] = json!("bogus-market");
    let resp_bogus = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bogus_mkt,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_bogus.status(), reqwest::StatusCode::BAD_REQUEST);

    let mut bad_sanc = prio_item["axes"].clone();
    bad_sanc["sanctuary_slot"] = json!("none");
    bad_sanc["sanctuary_mode"] = json!("self-only");
    let resp_sanc = client
        .post(format!("{base}/api/priority"))
        .json(&json!({
            "axes": bad_sanc,
            "players": 4,
            "target": 18,
            "minGames": 16
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_sanc.status(), reqwest::StatusCode::BAD_REQUEST);

    // 4. Sweep config atomic save
    let sweep_get: Value = client
        .get(format!("{base}/api/sweep"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sweep_save: Value = client
        .post(format!("{base}/api/sweep"))
        .json(&sweep_get["config"])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sweep_save["ok"], true);
    assert!(tmp.join("sweep-config.json").exists());

    // 5. Human role rater upsert + undo
    let rated: Value = client
        .post(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::a trapped solipsist",
            "cardId": "base-001",
            "flatName": "a trapped solipsist",
            "rating1To5": 5
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rated["store"]["ratings"].as_array().unwrap().len(), 1);

    let undone: Value = client
        .delete(format!("{base}/api/roles/rater"))
        .json(&json!({
            "raterName": "Mike",
            "roleKey": "base-001::a trapped solipsist"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(undone["store"]["ratings"].as_array().unwrap().len(), 0);

    // 6. Role jobs snapshot
    let jobs: Value = client
        .get(format!("{base}/api/roles/jobs"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(jobs["worker"]["alive"], true);

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
