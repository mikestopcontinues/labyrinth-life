//! Axum HTTP router mounting all `/api/*` `LLLab` endpoints + optional SPA static assets.

use crate::audience_api::{
    delete_human_role_rating, load_human_role_rater_bundle, load_role_studio_data,
    load_rules_calibration_data, save_human_role_rating, save_role_browser_state,
};
use crate::config::{FileLockMap, LabdConfig};
use crate::error::{LabdError, LabdResult};
use crate::icon_api::{load_icon_candidates_for_power, load_icon_studio_data};
use crate::jobs::RoleJobManager;
use crate::manifest::{load_dynamic_page, load_manifest};
use crate::overview::{
    PRIORITY_REQUESTS_FILENAME, enqueue_priority_batch, load_ablations_data, load_loops_data,
    load_overview_data, load_priority_requests, load_sweep_data, save_sweep_config,
};
use crate::rules::{load_config_details, load_rules_payload, load_tuner_neighborhood};
use crate::solo::{load_solo_dataset, load_solo_rules_report};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderValue, Method, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use lablife_audience::{BggCqrModelV3, parse_and_validate_cqr_model_v3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

pub struct LabdState {
    pub cfg: LabdConfig,
    pub cqr_model: Option<BggCqrModelV3>,
    pub jobs: Arc<RoleJobManager>,
    pub file_locks: FileLockMap,
}

impl LabdState {
    pub async fn init(cfg: LabdConfig) -> LabdResult<Arc<Self>> {
        crate::ensure_pq_tls_provider();
        let cqr_model = load_cqr_model(&cfg);
        let jobs = RoleJobManager::open(cfg.clone()).await?;
        Ok(Arc::new(Self {
            cfg,
            cqr_model,
            jobs,
            file_locks: FileLockMap::new(),
        }))
    }
}

fn load_cqr_model(cfg: &LabdConfig) -> Option<BggCqrModelV3> {
    let candidates = [
        cfg.data_dir.join("audience/bgg-cqr-runtime-model.json"),
        cfg.audience_dir.join("bgg-cqr-runtime-model.json"),
        cfg.repo_audience_dir().join("bgg-cqr-runtime-model.json"),
    ];
    for p in candidates {
        if let Ok(raw) = std::fs::read_to_string(&p)
            && let Ok(model) = parse_and_validate_cqr_model_v3(&raw)
        {
            return Some(model);
        }
    }
    None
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

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "service": "lablife-labd" }))
}

async fn get_manifest(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_manifest(&st.cfg, st.cqr_model.is_some()))
}

async fn get_overview(State(st): State<Arc<LabdState>>) -> LabdResult<Json<Value>> {
    Ok(Json(load_overview_data(&st.cfg, st.cqr_model.as_ref()).await?))
}

async fn get_rules(State(st): State<Arc<LabdState>>) -> LabdResult<Json<Value>> {
    Ok(Json(load_rules_payload(&st.cfg, st.cqr_model.as_ref()).await?))
}

async fn get_rules_calibration(State(st): State<Arc<LabdState>>) -> LabdResult<Json<Value>> {
    let rules = load_rules_payload(&st.cfg, st.cqr_model.as_ref()).await?;
    let model = rules
        .get("model")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let generated_at = rules
        .get("generatedAt")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Ok(Json(load_rules_calibration_data(
        &st.cfg,
        st.cqr_model.as_ref(),
        model.as_deref(),
        generated_at,
    )))
}

async fn post_rules_details(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<KeysReq>,
) -> LabdResult<Json<Value>> {
    Ok(Json(
        load_config_details(&st.cfg, &req.keys, st.cqr_model.as_ref()).await?,
    ))
}

async fn post_rules_tuner(
    State(st): State<Arc<LabdState>>,
    Json(req): Json<FocusKeysReq>,
) -> LabdResult<Json<Value>> {
    Ok(Json(
        load_tuner_neighborhood(&st.cfg, &req.focus_keys, st.cqr_model.as_ref()).await?,
    ))
}

async fn get_priority(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(Value::Array(load_priority_requests(&st.cfg)))
}

async fn post_priority(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.data_dir.join(PRIORITY_REQUESTS_FILENAME);
    let _guard = st.file_locks.lock(&lock_path).await;
    let batch = enqueue_priority_batch(&st.cfg, &[input])?;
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
    let lock_path = st.cfg.data_dir.join(PRIORITY_REQUESTS_FILENAME);
    let _guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(enqueue_priority_batch(&st.cfg, &inputs)?))
}

async fn get_loops(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_loops_data(&st.cfg, st.cqr_model.is_some()))
}

async fn get_ablations(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_ablations_data(&st.cfg))
}

async fn get_sweep(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_sweep_data(&st.cfg))
}

async fn post_sweep(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.data_dir.join("sweep-config.json");
    let _guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(save_sweep_config(&st.cfg, input)?))
}

async fn get_roles_studio(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_role_studio_data(&st.cfg))
}

async fn post_roles_browser_state(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st
        .cfg
        .data_dir
        .join("audience/user-role-selections-live.json");
    let _guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(save_role_browser_state(&st.cfg, &input)?))
}

async fn get_roles_rater(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_human_role_rater_bundle(&st.cfg))
}

async fn post_roles_rater(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.ratings_store_path();
    let _guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(save_human_role_rating(&st.cfg, &input)?))
}

async fn delete_roles_rater(
    State(st): State<Arc<LabdState>>,
    Json(input): Json<Value>,
) -> LabdResult<Json<Value>> {
    let lock_path = st.cfg.ratings_store_path();
    let _guard = st.file_locks.lock(&lock_path).await;
    Ok(Json(delete_human_role_rating(&st.cfg, &input)?))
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
    Json(load_icon_studio_data(&st.cfg, q.power.as_deref()))
}

async fn get_icons_candidates(
    State(st): State<Arc<LabdState>>,
    AxumPath(power): AxumPath<String>,
) -> Json<Value> {
    Json(load_icon_candidates_for_power(&st.cfg, &power))
}

async fn get_page(
    State(st): State<Arc<LabdState>>,
    AxumPath(slug): AxumPath<String>,
) -> Json<Value> {
    let spec = load_dynamic_page(&st.cfg, &slug, st.cqr_model.is_some());
    Json(json!({ "spec": spec }))
}

async fn get_solo(
    State(st): State<Arc<LabdState>>,
    Query(q): Query<SoloQuery>,
) -> LabdResult<Json<Value>> {
    Ok(Json(load_solo_dataset(&st.cfg, q.dataset.as_deref()).await?))
}

async fn get_solo_rules_report(State(st): State<Arc<LabdState>>) -> Json<Value> {
    Json(load_solo_rules_report(&st.cfg).unwrap_or(Value::Null))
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
        .route("/priority", get(get_priority).post(post_priority))
        .route("/priority/batch", post(post_priority_batch))
        .route("/loops", get(get_loops))
        .route("/ablations", get(get_ablations))
        .route("/sweep", get(get_sweep).post(post_sweep))
        .route("/roles/studio", get(get_roles_studio))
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
        .route("/solo/rules-report", get(get_solo_rules_report))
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
        .layer(cors)
        .with_state(state);

    if let Some(dir) = static_dir {
        let index = dir.join("index.html");
        let service = ServeDir::new(&dir).fallback(ServeFile::new(index));
        router = router.fallback_service(service);
    }
    router
}
