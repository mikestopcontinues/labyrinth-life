//! Human Role Rater (via `lablife-jury`) and Role Browser State persistence endpoints.

use super::audience::{load_audience_file, load_audience_file_cached};
use super::rater_stats::compute_rater_calibration_summary;
use crate::cache::LabdCache;
use crate::config::{LabdConfig, read_optional_json_strict, write_json_atomic_with_backup};
use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use lablife_jury::{
    HumanRoleRatingsStore, UpsertHumanRatingInput, normalize_rater_slug, remove_human_role_rating,
    upsert_human_role_rating,
};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::Arc;

/// `POST /api/roles/browser-state`
pub fn save_role_browser_state(cfg: &LabdConfig, payload: &Value) -> LabdResult<Value> {
    let Some(obj) = payload.as_object() else {
        return Err(LabdError::BadRequest(
            "invalid browser state payload".to_owned(),
        ));
    };
    let get_map = |k: &str| {
        obj.get(k)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let chosen_option = get_map("chosenOption");
    let chosen_flat = get_map("chosenFlatName");
    let custom_print = get_map("customPrint");
    let queued_map = get_map("queuedMap");

    let incoming_chosen = chosen_option.len();
    if incoming_chosen + chosen_flat.len() + custom_print.len() + queued_map.len() == 0 {
        return Ok(json!({ "ok": true, "skippedEmpty": true }));
    }

    let target = cfg.role_browser_state_path();
    let backup = cfg.role_browser_state_backup_path();
    if let Some(existing) = read_optional_json_strict::<Map<String, Value>>(&target)? {
        let existing_count = existing
            .get("chosenOption")
            .and_then(Value::as_object)
            .map_or(0, Map::len);
        if existing_count >= 6 && incoming_chosen <= (existing_count * 3) / 10 {
            return Ok(
                json!({ "ok": true, "skippedClobber": true, "path": target.display().to_string() }),
            );
        }
    }

    let doc = json!({
        "savedAt": Timestamp::now().to_string(),
        "filter": obj.get("filter").and_then(Value::as_str),
        "sort": obj.get("sort").and_then(Value::as_str),
        "query": obj.get("query").and_then(Value::as_str),
        "viewMode": obj.get("viewMode").and_then(Value::as_str),
        "chosenOption": chosen_option,
        "chosenFlatName": chosen_flat,
        "customPrint": custom_print,
        "queuedMap": queued_map,
    });
    write_json_atomic_with_backup(&target, &backup, &doc)?;
    Ok(json!({ "ok": true, "path": target.display().to_string() }))
}

fn load_ratings_store_strict(cfg: &LabdConfig) -> LabdResult<HumanRoleRatingsStore> {
    Ok(
        read_optional_json_strict::<HumanRoleRatingsStore>(&cfg.ratings_store_path())?
            .unwrap_or_default(),
    )
}

fn load_ratings_store(cfg: &LabdConfig) -> HumanRoleRatingsStore {
    match load_ratings_store_strict(cfg) {
        Ok(store) => store,
        Err(err) => {
            tracing::warn!(error = %err, "human-role-ratings.json unreadable or corrupt on read");
            HumanRoleRatingsStore::default()
        }
    }
}

fn parse_ratings_store_blocking(path: &Path) -> Option<HumanRoleRatingsStore> {
    match read_optional_json_strict::<HumanRoleRatingsStore>(path) {
        Ok(Some(store)) => Some(store),
        Ok(None) => None,
        Err(err) => {
            tracing::warn!(error = %err, "human-role-ratings.json unreadable or corrupt on read");
            None
        }
    }
}

async fn load_ratings_store_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Option<Arc<HumanRoleRatingsStore>> {
    let path = cfg.ratings_store_path();
    cache
        .ratings_store
        .get_or_load_path(&path, parse_ratings_store_blocking)
        .await
        .map(|(store, _)| store)
}

/// Zero-clone rater summary stats for `/api/overview`.
pub async fn load_rater_overview_stats_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let (pool, store_opt) = tokio::join!(
        load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json"),
        load_ratings_store_cached(cfg, cache),
    );
    let default_store = HumanRoleRatingsStore::default();
    let store = store_opt.as_deref().unwrap_or(&default_store);
    let raters: std::collections::HashSet<&str> = store
        .ratings
        .iter()
        .map(|r| r.rater_slug.as_str())
        .collect();
    let pool_size = pool
        .as_ref()
        .and_then(|(p, _, _)| p.get("roles"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "poolSize": pool_size,
        "totalRatings": store.ratings.len(),
        "ratersCount": raters.len(),
        "updatedAt": store.updated_at,
    })
}

/// `GET /api/roles/rater` (cached calibration pool & ratings store via `LabdCache`).
pub async fn load_human_role_rater_bundle_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let (pool, store_opt, tile_loops) = tokio::join!(
        load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json"),
        load_ratings_store_cached(cfg, cache),
        super::deck_tiles::load_canonical_tile_loops_async(cfg),
    );
    tokio::task::spawn_blocking(move || {
        let default_store = HumanRoleRatingsStore::default();
        let store = store_opt.as_deref().unwrap_or(&default_store);
        let pool_ref = pool.as_ref().map(|(v, _, _)| v.as_ref());
        let summary = compute_rater_calibration_summary(pool_ref, store);
        json!({
            "pool": pool_ref,
            "store": store,
            "summary": summary,
            "canonicalTileLoops": tile_loops.as_deref(),
        })
    })
    .await
    .unwrap_or_else(|_| json!({}))
}

/// `GET /api/roles/rater`
#[must_use]
pub fn load_human_role_rater_bundle(cfg: &LabdConfig) -> Value {
    let pool = load_audience_file(cfg, "human-role-calibration-pool.json").map(|(v, _, _)| v);
    let store = load_ratings_store(cfg);
    let summary = compute_rater_calibration_summary(pool.as_ref(), &store);
    let tile_loops = super::deck_tiles::load_canonical_tile_loops(cfg);
    json!({
        "pool": pool,
        "store": store,
        "summary": summary,
        "canonicalTileLoops": tile_loops.as_deref(),
    })
}

fn save_human_role_rating_inner(
    cfg: &LabdConfig,
    input: &Value,
) -> LabdResult<(
    HumanRoleRatingsStore,
    Option<lablife_jury::HumanRoleRatingEntry>,
)> {
    let rater_name = input
        .get("raterName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing raterName".to_owned()))?;
    let role_key = input
        .get("roleKey")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing roleKey".to_owned()))?;
    let card_id = input
        .get("cardId")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing cardId".to_owned()))?;
    let flat_name = input
        .get("flatName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing flatName".to_owned()))?;
    let rating = input
        .get("rating1To5")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(|| LabdError::BadRequest("rating1To5 must be 1..=5".to_owned()))?;
    let response_ms = input.get("responseMs").and_then(Value::as_u64);
    let now_iso = Timestamp::now().to_string();

    let current = load_ratings_store_strict(cfg)?;
    let next = upsert_human_role_rating(
        &current,
        &UpsertHumanRatingInput {
            rater_name,
            role_key,
            card_id,
            flat_name,
            rating1_to5: rating,
            response_ms,
            now_iso: &now_iso,
        },
    )
    .map_err(|e| LabdError::BadRequest(e.to_string()))?;

    write_json_atomic_with_backup(&cfg.ratings_store_path(), &cfg.ratings_backup_path(), &next)?;

    let slug = normalize_rater_slug(rater_name);
    let entry = next
        .ratings
        .iter()
        .find(|r| r.rater_slug == slug && r.role_key == role_key)
        .cloned();
    Ok((next, entry))
}

/// `POST /api/roles/rater` (cached pool lookup for summary, blocking write + stats offloaded).
/// Owns `guard` inside the blocking write task so HTTP cancellation cannot release the file lock
/// while a read-modify-write mutation is still in flight.
pub async fn save_human_role_rating_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    input: &Value,
    guard: tokio::sync::OwnedMutexGuard<()>,
) -> LabdResult<Value> {
    let cfg_owned = cfg.clone();
    let input_owned = input.clone();
    let (next, entry) = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        save_human_role_rating_inner(&cfg_owned, &input_owned)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("save rater task failed: {e}")))??;
    let pool = load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json").await;
    tokio::task::spawn_blocking(move || {
        let summary =
            compute_rater_calibration_summary(pool.as_ref().map(|(v, _, _)| v.as_ref()), &next);
        json!({ "store": next, "entry": entry, "summary": summary })
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("rater summary task failed: {e}")))
}

/// `POST /api/roles/rater`
pub fn save_human_role_rating(cfg: &LabdConfig, input: &Value) -> LabdResult<Value> {
    let (next, entry) = save_human_role_rating_inner(cfg, input)?;
    let pool = load_audience_file(cfg, "human-role-calibration-pool.json").map(|(v, _, _)| v);
    let summary = compute_rater_calibration_summary(pool.as_ref(), &next);
    Ok(json!({ "store": next, "entry": entry, "summary": summary }))
}

fn delete_human_role_rating_inner(
    cfg: &LabdConfig,
    input: &Value,
) -> LabdResult<HumanRoleRatingsStore> {
    let rater_name = input
        .get("raterName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing raterName".to_owned()))?;
    let role_key = input
        .get("roleKey")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing roleKey".to_owned()))?;
    let now_iso = Timestamp::now().to_string();

    let current = load_ratings_store_strict(cfg)?;
    let next = remove_human_role_rating(&current, rater_name, role_key, &now_iso);
    write_json_atomic_with_backup(&cfg.ratings_store_path(), &cfg.ratings_backup_path(), &next)?;
    Ok(next)
}

/// `DELETE /api/roles/rater` (cached pool lookup for summary, blocking write + stats offloaded).
/// Owns `guard` inside the blocking write task so HTTP cancellation cannot release the file lock
/// while a read-modify-write mutation is still in flight.
pub async fn delete_human_role_rating_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    input: &Value,
    guard: tokio::sync::OwnedMutexGuard<()>,
) -> LabdResult<Value> {
    let cfg_owned = cfg.clone();
    let input_owned = input.clone();
    let next = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        delete_human_role_rating_inner(&cfg_owned, &input_owned)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("delete rater task failed: {e}")))??;
    let pool = load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json").await;
    tokio::task::spawn_blocking(move || {
        let summary =
            compute_rater_calibration_summary(pool.as_ref().map(|(v, _, _)| v.as_ref()), &next);
        json!({ "store": next, "summary": summary })
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("rater summary task failed: {e}")))
}

/// `DELETE /api/roles/rater`
pub fn delete_human_role_rating(cfg: &LabdConfig, input: &Value) -> LabdResult<Value> {
    let next = delete_human_role_rating_inner(cfg, input)?;
    let pool = load_audience_file(cfg, "human-role-calibration-pool.json").map(|(v, _, _)| v);
    let summary = compute_rater_calibration_summary(pool.as_ref(), &next);
    Ok(json!({ "store": next, "summary": summary }))
}
