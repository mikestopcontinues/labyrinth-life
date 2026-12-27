//! Subprocess command resolution, argument preparation, and row projection for `RoleJobManager`.

use crate::config::{LabdConfig, write_json_atomic};
use crate::error::LabdResult;
use serde_json::{Value, json};
use sqlx::Row;
use std::path::PathBuf;

#[must_use]
pub fn is_valid_card_id(id: &str) -> bool {
    id.len() == 8 && id.starts_with("base-") && id[5..].bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn job_row_to_json(r: &sqlx::sqlite::SqliteRow) -> Option<Value> {
    let id: String = r.try_get("id").ok()?;
    let kind: String = r.try_get("kind").ok()?;
    let status: String = r.try_get("status").ok()?;
    let priority: i64 = r.try_get("priority").ok()?;
    let payload_json: String = r.try_get("payload_json").ok()?;
    let progress_json: Option<String> = r.try_get("progress_json").ok().flatten();
    let result_json: Option<String> = r.try_get("result_json").ok().flatten();
    let error: Option<String> = r.try_get("error").ok().flatten();
    let worker_pid: Option<i64> = r.try_get("worker_pid").ok().flatten();
    let created_at: String = r.try_get("created_at").ok()?;
    let started_at: Option<String> = r.try_get("started_at").ok().flatten();
    let updated_at: String = r.try_get("updated_at").ok()?;
    let finished_at: Option<String> = r.try_get("finished_at").ok().flatten();

    let payload: Value = serde_json::from_str(&payload_json).ok()?;
    let progress = progress_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let result = result_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());

    Some(json!({
        "id": id,
        "kind": kind,
        "status": status,
        "priority": priority,
        "payload": payload,
        "progress": progress,
        "result": result,
        "error": error,
        "workerPid": worker_pid,
        "createdAt": created_at,
        "startedAt": started_at,
        "updatedAt": updated_at,
        "finishedAt": finished_at,
    }))
}

pub(crate) fn resolve_jury_command(cfg: &LabdConfig, sub_args: &[String]) -> (PathBuf, Vec<String>) {
    if let Ok(bin) = std::env::var("LABLIFE_JURY_BIN")
        && !bin.trim().is_empty()
    {
        return (PathBuf::from(bin.trim()), sub_args.to_vec());
    }
    for rel in ["target/release/lablife-jury", "target/debug/lablife-jury"] {
        let p = cfg.repo_root.join(rel);
        if p.exists() {
            return (p, sub_args.to_vec());
        }
    }
    let mut args = vec![
        "run".to_owned(),
        "--release".to_owned(),
        "--bin".to_owned(),
        "lablife-jury".to_owned(),
        "--".to_owned(),
    ];
    args.extend_from_slice(sub_args);
    (PathBuf::from("cargo"), args)
}

pub(crate) fn prepare_jury_args(
    job_id: &str,
    kind: &str,
    payload: &Value,
) -> LabdResult<(Vec<String>, Option<PathBuf>, Option<PathBuf>)> {
    if kind == "evaluate_custom_role" {
        let card = payload["cardId"].as_str().unwrap_or("");
        let text = payload["customText"].as_str().unwrap_or("");
        return Ok((
            vec![
                "eval-role".to_owned(),
                "--card".to_owned(),
                card.to_owned(),
                format!("--text={text}"),
            ],
            None,
            None,
        ));
    }

    let tmp_dir = std::env::temp_dir();
    let req_path = tmp_dir.join(format!("lablife-gen-req-{job_id}.json"));
    let status_path = tmp_dir.join(format!("lablife-gen-status-{job_id}.json"));
    let req_body = json!({
        "jobId": job_id,
        "cardIds": payload.get("cardIds").cloned().unwrap_or_else(|| json!([])),
        "ideasPerCard": payload.get("ideasPerCard").cloned().unwrap_or_else(|| json!(6)),
        "activeFlatNamesByCard": payload
            .get("activeFlatNamesByCard")
            .cloned()
            .unwrap_or_else(|| json!({})),
    });
    write_json_atomic(&req_path, &req_body)?;
    Ok((
        vec![
            "gen-roles".to_owned(),
            "--request".to_owned(),
            req_path.display().to_string(),
            "--status".to_owned(),
            status_path.display().to_string(),
        ],
        Some(req_path),
        Some(status_path),
    ))
}
