//! Axum HTTP router mounting all `/api/*` `LLLab` endpoints + optional SPA static assets.

use crate::api::audience::{
    delete_human_role_rating_cached, load_human_role_rater_bundle_cached,
    load_role_studio_bytes_cached, load_rules_calibration_data_cached,
    save_human_role_rating_cached, save_role_browser_state,
};
use crate::api::icon::{load_icon_candidates_bytes_cached, load_icon_studio_data_cached};
use crate::api::overview::{
    enqueue_priority_batch, load_ablations_data_cached, load_loops_data_cached,
    load_overview_bytes_for_key_arc_cached, load_priority_requests_cached, load_sweep_data_cached,
    save_sweep_config,
};
use crate::api::role_health::{RoleHealthRequest, evaluate_role_deck_health_cached};
use crate::cache::LabdCache;
use crate::config::{FileLockMap, LabdConfig};
use crate::error::{LabdError, LabdResult};
use crate::jobs::RoleJobManager;
use crate::manifest::{load_dynamic_page_cached, load_manifest_cached_with_auto_sync};
use crate::rules::{
    TargetOverridesRequest, evaluate_target_overrides_cached, load_config_details_bytes_arc_cached,
    load_rules_meta_header_cached, load_rules_snapshot_arc_cached,
    load_tuner_neighborhood_bytes_arc_cached,
};
use crate::solo::auto_sync::{
    AutoSoloSyncTracker, DEFAULT_POLL_INTERVAL, DEFAULT_PROBE_TIMEOUT, run_cosmo_probe,
    should_enable_auto_solo_sync,
};
use crate::solo::sweep::{
    load_solo_sweep_config_response_with_auto_sync, save_solo_sweep_config_locked,
    sync_solo_from_cosmo_stem,
};
use crate::solo::tuner::{SoloTunerRequest, evaluate_solo_tuner_cached};
use crate::solo::{
    load_solo_config_details_cached, load_solo_dataset_bytes_cached, load_solo_rules_report_cached,
};
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

pub struct LabdState {
    pub cfg: LabdConfig,
    pub jobs: Arc<RoleJobManager>,
    pub file_locks: FileLockMap,
    pub solo_sync_lock: Arc<tokio::sync::Mutex<()>>,
    pub auto_solo_sync: Arc<AutoSoloSyncTracker>,
    pub cache: Arc<LabdCache>,
}

impl LabdState {
    pub async fn init(cfg: LabdConfig) -> LabdResult<Arc<Self>> {
        let jobs = RoleJobManager::open(cfg.clone()).await?;
        let auto_sync_enabled = should_enable_auto_solo_sync(&cfg);
        let auto_solo_sync = Arc::new(AutoSoloSyncTracker::open_from_dir(
            &cfg.data_dir,
            auto_sync_enabled,
            DEFAULT_POLL_INTERVAL.as_secs(),
        ));
        Ok(Arc::new(Self {
            cfg,
            jobs,
            file_locks: FileLockMap::new(),
            solo_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
            auto_solo_sync,
            cache: Arc::new(LabdCache::new()),
        }))
    }
}

type JsonBytesResponse = ([(HeaderName, HeaderValue); 1], Bytes);

fn json_bytes_response(bytes: Bytes) -> JsonBytesResponse {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        bytes,
    )
}

#[derive(Debug, Deserialize)]
struct KeysReq {
    keys: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct FocusKeysReq {
    #[serde(rename = "focusKeys")]
    focus_keys: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct PowerQuery {
    power: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JobsQuery {
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SoloQuery {
    dataset: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SoloConfigDetailsQuery {
    dataset: Option<String>,
    #[serde(rename = "configId")]
    config_id: String,
}

#[derive(Debug, Deserialize)]
struct OverviewQuery {
    #[serde(rename = "configKey")]
    config_key: Option<String>,
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "service": "lablife-labd" }))
}

async fn get_manifest(State(st): State<Arc<LabdState>>) -> Json<Value> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let auto_sync_fp = st.auto_solo_sync.fingerprint_part();
    Json(
        load_manifest_cached_with_auto_sync(&st.cfg, &st.cache, cqr.is_some(), Some(auto_sync_fp))
            .await,
    )
}

async fn get_overview(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<OverviewQuery>,
) -> LabdResult<JsonBytesResponse> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let bytes =
        load_overview_bytes_for_key_arc_cached(&st.cfg, &st.cache, cqr, q.config_key.as_deref())
            .await?;
    Ok(json_bytes_response(bytes))
}

async fn get_rules(State(st): State<Arc<LabdState>>) -> LabdResult<JsonBytesResponse> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let snap = load_rules_snapshot_arc_cached(&st.cfg, &st.cache, cqr).await?;
    Ok(json_bytes_response(snap.raw_json.clone()))
}

async fn get_rules_calibration(State(st): State<Arc<LabdState>>) -> LabdResult<Json<Value>> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let header = load_rules_meta_header_cached(&st.cfg, &st.cache).await?;
    Ok(Json(
        load_rules_calibration_data_cached(
            &st.cfg,
            &st.cache,
            cqr.as_deref(),
            header.model.as_deref(),
            header.generated_at,
        )
        .await,
    ))
}

async fn post_rules_details(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<KeysReq>,
) -> LabdResult<JsonBytesResponse> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let bytes = load_config_details_bytes_arc_cached(&st.cfg, &st.cache, &req.keys, cqr).await?;
    Ok(json_bytes_response(bytes))
}

async fn post_rules_tuner(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<FocusKeysReq>,
) -> LabdResult<JsonBytesResponse> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let bytes =
        load_tuner_neighborhood_bytes_arc_cached(&st.cfg, &st.cache, &req.focus_keys, cqr).await?;
    Ok(json_bytes_response(bytes))
}

async fn post_rules_target_overrides(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<TargetOverridesRequest>,
) -> LabdResult<Json<Value>> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let applied = evaluate_target_overrides_cached(&st.cfg, &st.cache, &req, cqr).await?;
    Ok(Json(serde_json::to_value(applied)?))
}

async fn get_priority(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(Value::Array(
        load_priority_requests_cached(&st.cfg, &st.cache).await,
    ))
}

async fn post_priority(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.priority_requests_path();
    let guard = st.file_locks.lock(&lock_path).await;
    let cfg = st.cfg.clone();
    let batch = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        enqueue_priority_batch(&cfg, &[input])
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("priority task failed: {e}")))??;
    let req = batch
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let dedup = batch
        .get("deduplicatedCount")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        > 0;
    Ok(Json(json!({
        "request": req,
        "deduplicated": dedup,
        "pendingCount": batch.get("pendingCount").cloned().unwrap_or(json!(0)),
    })))
}

async fn post_priority_batch(
    State(st): State<Arc<LabdState>>,
    Json(inputs): Json<Vec<Value>>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.priority_requests_path();
    let guard = st.file_locks.lock(&lock_path).await;
    let cfg = st.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        enqueue_priority_batch(&cfg, &inputs)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("priority batch task failed: {e}")))??;
    Ok(Json(res))
}

async fn get_loops(State(st): State<Arc<LabdState>>) -> Json<Value> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    Json(load_loops_data_cached(&st.cfg, &st.cache, cqr.is_some()).await)
}

async fn get_ablations(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_ablations_data_cached(&st.cfg, &st.cache).await)
}

async fn get_sweep(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_sweep_data_cached(&st.cfg, &st.cache).await)
}

async fn post_sweep(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.sweep_config_path();
    let guard = st.file_locks.lock(&lock_path).await;
    let cfg = st.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        save_sweep_config(&cfg, input)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("save sweep task failed: {e}")))??;
    Ok(Json(res))
}

async fn get_roles_studio(State(st): State<Arc<LabdState>>) -> JsonBytesResponse {
    json_bytes_response(load_role_studio_bytes_cached(&st.cfg, &st.cache).await)
}

async fn post_roles_health(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<RoleHealthRequest>,
) -> LabdResult<Json<Value>> {
    let health = evaluate_role_deck_health_cached(&st.cfg, &st.cache, req).await;
    Ok(Json(serde_json::to_value(health)?))
}

async fn post_roles_browser_state(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.role_browser_state_path();
    let guard = st.file_locks.lock(&lock_path).await;
    let cfg = st.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        save_role_browser_state(&cfg, &input)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("role browser state task failed: {e}")))??;
    Ok(Json(res))
}

async fn get_roles_rater(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_human_role_rater_bundle_cached(&st.cfg, &st.cache).await)
}

async fn post_roles_rater(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.ratings_store_path();
    let guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(
        save_human_role_rating_cached(&st.cfg, &st.cache, &input, guard).await?,
    ))
}

async fn delete_roles_rater(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.ratings_store_path();
    let guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(
        delete_human_role_rating_cached(&st.cfg, &st.cache, &input, guard).await?,
    ))
}

async fn get_roles_jobs(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<JobsQuery>,
) -> LabdResult<Json<Value>> {
    Ok(Json(st.jobs.list_snapshot(q.limit.unwrap_or(40)).await?))
}

async fn post_roles_jobs_eval(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    Ok(Json(st.jobs.enqueue_eval(&input).await?))
}

async fn post_roles_jobs_generate(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    Ok(Json(st.jobs.enqueue_generate(&input).await?))
}

async fn post_roles_jobs_cancel(
    State(st): State<Arc<LabdState>>,
    AxumPath(id): AxumPath<String>,
) -> LabdResult<Json<Value>> {
    Ok(Json(st.jobs.cancel_job(&id).await?))
}

async fn get_icons_studio(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<PowerQuery>,
) -> Json<Value> {
    Json(load_icon_studio_data_cached(&st.cfg, &st.cache, q.power.as_deref()).await)
}

async fn get_icons_candidates(
    State(st): State<Arc<LabdState>>,
    AxumPath(power): AxumPath<String>,
) -> JsonBytesResponse {
    json_bytes_response(load_icon_candidates_bytes_cached(&st.cfg, &st.cache, &power).await)
}

async fn get_page(
    State(st): State<Arc<LabdState>>,
    AxumPath(slug): AxumPath<String>,
) -> Json<Value> {
    let cqr = st.cache.load_cqr_model_cached(&st.cfg).await;
    let spec = load_dynamic_page_cached(&st.cfg, &st.cache, &slug, cqr.is_some()).await;
    Json(json!({ "spec": spec }))
}

async fn get_solo(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<SoloQuery>,
) -> LabdResult<JsonBytesResponse> {
    let bytes = load_solo_dataset_bytes_cached(&st.cfg, &st.cache, q.dataset.as_deref()).await?;
    Ok(json_bytes_response(bytes))
}

async fn get_solo_config_details(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<SoloConfigDetailsQuery>,
) -> LabdResult<Json<Value>> {
    Ok(Json(
        load_solo_config_details_cached(&st.cfg, &st.cache, q.dataset.as_deref(), &q.config_id)
            .await?,
    ))
}

async fn get_solo_rules_report(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(
        load_solo_rules_report_cached(&st.cfg, &st.cache)
            .await
            .unwrap_or(Value::Null),
    )
}

async fn post_solo_tuner(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<SoloTunerRequest>,
) -> LabdResult<Json<Value>> {
    Ok(Json(
        evaluate_solo_tuner_cached(&st.cfg, &st.cache, &req).await?,
    ))
}

async fn get_solo_sweep_config(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<SoloQuery>,
) -> LabdResult<Json<Value>> {
    Ok(Json(
        load_solo_sweep_config_response_with_auto_sync(
            &st.cfg,
            &st.cache,
            q.dataset.as_deref(),
            Some(st.auto_solo_sync.snapshot()),
        )
        .await?,
    ))
}

async fn post_solo_sweep_config(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.solo_sweep_config_path();
    let guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(
        save_solo_sweep_config_locked(&st.cfg, input, Some(guard)).await?,
    ))
}

async fn post_solo_sync_cosmo(State(st): State<Arc<LabdState>>) -> LabdResult<Json<Value>> {
    let guard = Arc::clone(&st.solo_sync_lock).lock_owned().await;
    // Capture the pre-sync remote probe before streaming the backup so a newer mid-batch WAL
    // written during the pull is never misclassified as already synced.
    let pre_sync_probe = match st.cfg.solo_cosmo_host.as_deref() {
        Some(host) => run_cosmo_probe(host, DEFAULT_PROBE_TIMEOUT).await.ok(),
        None => None,
    };
    let stem = pre_sync_probe.as_ref().and_then(|p| p.stem.as_deref());
    let res = sync_solo_from_cosmo_stem(&st.cfg, guard, stem).await?;
    if let Some(synced_at) = res.get("syncedAt").and_then(Value::as_str) {
        st.auto_solo_sync.record_manual_sync_success(
            &st.cfg.data_dir,
            synced_at.to_owned(),
            pre_sync_probe,
        );
    }
    Ok(Json(res))
}

async fn api_not_found() -> LabdError {
    LabdError::NotFound("API endpoint not found".to_owned())
}

/// Builds the complete Axum router with all `/api/*` endpoints and optional SPA static serving.
pub fn build_router(state: Arc<LabdState>) -> Router {
    let static_dir = state.cfg.static_dir.clone();
    let api = Router::new()
        .route("/health", get(health))
        .route("/manifest", get(get_manifest))
        .route("/overview", get(get_overview))
        .route("/rules", get(get_rules))
        .route("/rules/calibration", get(get_rules_calibration))
        .route("/rules/details", post(post_rules_details))
        .route("/rules/tuner", post(post_rules_tuner))
        .route("/rules/target-overrides", post(post_rules_target_overrides))
        .route("/priority", get(get_priority).post(post_priority))
        .route("/priority/batch", post(post_priority_batch))
        .route("/loops", get(get_loops))
        .route("/ablations", get(get_ablations))
        .route("/sweep", get(get_sweep).post(post_sweep))
        .route("/roles/studio", get(get_roles_studio))
        .route("/roles/health", post(post_roles_health))
        .route("/roles/browser-state", post(post_roles_browser_state))
        .route(
            "/roles/rater",
            get(get_roles_rater)
                .post(post_roles_rater)
                .delete(delete_roles_rater),
        )
        .route("/roles/jobs", get(get_roles_jobs))
        .route("/roles/jobs/eval", post(post_roles_jobs_eval))
        .route("/roles/jobs/generate", post(post_roles_jobs_generate))
        .route("/roles/jobs/{id}/cancel", post(post_roles_jobs_cancel))
        .route("/icons/studio", get(get_icons_studio))
        .route("/icons/candidates/{power}", get(get_icons_candidates))
        .route("/pages/{slug}", get(get_page))
        .route("/solo", get(get_solo))
        .route("/solo/config-details", get(get_solo_config_details))
        .route("/solo/rules-report", get(get_solo_rules_report))
        .route("/solo/tuner", post(post_solo_tuner))
        .route(
            "/solo/sweep-config",
            get(get_solo_sweep_config).post(post_solo_sweep_config),
        )
        .route("/solo/sync-cosmo", post(post_solo_sync_cosmo))
        .fallback(api_not_found);

    let allowed_origins = [
        HeaderValue::from_static("http://localhost:4174"),
        HeaderValue::from_static("http://127.0.0.1:4174"),
        HeaderValue::from_static("http://localhost:4173"),
        HeaderValue::from_static("http://127.0.0.1:4173"),
    ];
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::ACCEPT, header::AUTHORIZATION]);

    let mut router = Router::new()
        .nest("/api", api)
        .layer(CompressionLayer::new().gzip(true))
        .layer(cors)
        .with_state(state);

    if let Some(dir) = static_dir {
        let index = dir.join("index.html");
        let service = ServeDir::new(&dir).fallback(ServeFile::new(index));
        router = router.fallback_service(service);
    }
    router
}
