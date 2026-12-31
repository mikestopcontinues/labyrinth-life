//! Solo confirmation bundle, `per_seed.jsonl` defeat-reason, and Bayes status sidecar
//! (`solo-bayes-wave6-status.json`, falling back to `solo-bayes-status.json`) loader for
//! Release Convergence (`GET /api/overview` and `liveSync` stamps).

use crate::cache::{FileStamp, LabdCache, read_json_value_blocking, stat_file};
use crate::config::{LabdConfig, safe_resolve};
use lablife_audience::{MAX_SOLO_VOTER_SHARE, SoloConvergenceInput};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const CONFIRM_DIRS: [&str; 2] = ["solo-confirm-v1-per-seed", "solo-confirm-v1"];
const BAYES_STATUS_FILES: [&str; 3] = [
    "solo-bayes-wave65-status.json",
    "solo-bayes-wave6-status.json",
    "solo-bayes-status.json",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConvergenceSoloStamps {
    pub confirm_summary: Option<(PathBuf, FileStamp)>,
    pub confirm_per_seed: Option<(PathBuf, FileStamp)>,
    pub bayes_status: Option<(PathBuf, FileStamp)>,
}

pub(super) fn f64_at(val: &Value, key: &str) -> Option<f64> {
    val.get(key)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
}

fn solo_roots(cfg: &LabdConfig) -> Vec<&Path> {
    if cfg.solo_dir == cfg.data_dir {
        vec![cfg.solo_dir.as_path()]
    } else {
        vec![cfg.solo_dir.as_path(), cfg.data_dir.as_path()]
    }
}

fn resolve_confirm_summary(cfg: &LabdConfig) -> Option<(PathBuf, FileStamp)> {
    for dir in CONFIRM_DIRS {
        for root in solo_roots(cfg) {
            if let Some(path) = safe_resolve(root, &format!("{dir}/summary.json"))
                && let Some((stamp, _)) = stat_file(&path)
            {
                return Some((path, stamp));
            }
        }
    }
    None
}

fn resolve_bayes_status(cfg: &LabdConfig) -> Option<(PathBuf, FileStamp)> {
    for file in BAYES_STATUS_FILES {
        for root in solo_roots(cfg) {
            if let Some(path) = safe_resolve(root, file)
                && let Some((stamp, _)) = stat_file(&path)
            {
                return Some((path, stamp));
            }
        }
    }
    None
}

/// Probes solo confirmation & bayes-status file stamps for `OverviewCacheKey` and `liveSync`.
#[must_use]
pub(crate) fn probe_solo_stamps(cfg: &LabdConfig) -> ConvergenceSoloStamps {
    let confirm_summary = resolve_confirm_summary(cfg);
    let confirm_per_seed = confirm_summary.as_ref().and_then(|(summary_path, _)| {
        let per_seed = summary_path.parent()?.join("per_seed.jsonl");
        stat_file(&per_seed).map(|(stamp, _)| (per_seed, stamp))
    });
    ConvergenceSoloStamps {
        confirm_summary,
        confirm_per_seed,
        bayes_status: resolve_bayes_status(cfg),
    }
}

fn proxy_not_rec_pct(solo_bgg: f64) -> f64 {
    let approval = ((solo_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    ((1.0 - approval) * 90.0).clamp(2.0, 92.0)
}

fn read_rival_beat_target_share(per_seed_path: &Path, target_entry_id: &str) -> Option<f64> {
    let file = std::fs::File::open(per_seed_path).ok()?;
    let reader = BufReader::new(file);
    let mut defeats = 0usize;
    let mut rival_wins = 0usize;
    for line in reader.lines().map_while(Result::ok) {
        if !line.contains(target_entry_id) || !line.contains("\"exp128\"") {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if row.get("entryId").and_then(Value::as_str) != Some(target_entry_id)
            || row.get("tier").and_then(Value::as_str) != Some("exp128")
            || row.get("ablation").is_some_and(|v| !v.is_null())
            || row.get("won").and_then(Value::as_bool) != Some(false)
        {
            continue;
        }
        defeats += 1;
        if row.get("defeatReason").and_then(Value::as_str) == Some("RivalBeatTarget") {
            rival_wins += 1;
        }
    }
    (defeats > 0).then_some(rival_wins as f64 / defeats as f64)
}

fn extract_pair_fields(
    bayes_status: Option<&Value>,
    selected_cfg_id: &str,
    default_overhead: f64,
) -> (Option<String>, Option<f64>, f64) {
    let Some(portfolio) = bayes_status.and_then(|b| b.get("portfolio")) else {
        return (None, None, default_overhead);
    };
    let overhead = f64_at(portfolio, "pairRulesOverheadBgg")
        .filter(|v| *v >= 0.0)
        .unwrap_or(default_overhead);
    let Some(pair) = portfolio.get("bestPair") else {
        return (None, None, overhead);
    };
    let env = f64_at(pair, "envelopeSoloBgg");
    let first_id = pair.get("firstConfigId").and_then(Value::as_str);
    let second_id = pair.get("secondConfigId").and_then(Value::as_str);
    let first_arch = pair.get("firstArchetype").and_then(Value::as_str);
    let second_arch = pair.get("secondArchetype").and_then(Value::as_str);
    let second_label = if first_id == Some(selected_cfg_id) {
        second_arch
    } else if second_id == Some(selected_cfg_id) {
        first_arch
    } else {
        second_arch.or(first_arch)
    };
    (second_label.map(str::to_owned), env, overhead)
}

pub(super) async fn load_solo_input(
    cache: &LabdCache,
    stamps: &ConvergenceSoloStamps,
    default_overhead: f64,
) -> Option<SoloConvergenceInput> {
    let bayes_status = match &stamps.bayes_status {
        Some((path, _)) => cache
            .json_files
            .get_or_load_path(path, read_json_value_blocking)
            .await
            .map(|(v, _)| v),
        None => None,
    };

    if let Some((summary_path, _)) = &stamps.confirm_summary
        && let Some((summary, _)) = cache
            .json_files
            .get_or_load_path(summary_path, read_json_value_blocking)
            .await
        && summary.get("complete").and_then(Value::as_bool) == Some(true)
        && let Some(entries) = summary.get("entries").and_then(Value::as_array)
    {
        let finalists: Vec<&Value> = entries
            .iter()
            .filter(|e| e.get("group").and_then(Value::as_str) == Some("finalist"))
            .collect();
        let passing: Vec<&Value> = finalists
            .iter()
            .copied()
            .filter(|e| e.get("passPhase0").and_then(Value::as_bool) == Some(true))
            .collect();
        let pool = if passing.is_empty() {
            &finalists
        } else {
            &passing
        };
        if let Some(best) = pool
            .iter()
            .filter_map(|e| f64_at(e, "soloBgg").map(|bgg| (*e, bgg)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _)| e)
        {
            let config_id = best
                .get("configId")
                .and_then(Value::as_str)
                .unwrap_or("confirmed-solo");
            let entry_id = best.get("entryId").and_then(Value::as_str).unwrap_or("");
            let archetype = best
                .get("archetype")
                .and_then(Value::as_str)
                .unwrap_or("solo");
            let solo_bgg = f64_at(best, "soloBgg")?;
            let confirmed_deals = summary
                .get("gamesPerTier")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let solo_voter_share = f64_at(&summary, "soloVoterShare")
                .unwrap_or(0.22)
                .clamp(0.0, MAX_SOLO_VOTER_SHARE);

            let best_single = bayes_status
                .as_deref()
                .and_then(|b| b.get("portfolio"))
                .and_then(|p| p.get("bestSingle"));
            let solo_not_rec_pct = best_single
                .filter(|bs| bs.get("configId").and_then(Value::as_str) == Some(config_id))
                .and_then(|bs| bs.get("audience"))
                .and_then(|a| f64_at(a, "soloNotRecPct"))
                .unwrap_or_else(|| proxy_not_rec_pct(solo_bgg))
                .clamp(0.0, 100.0);

            let rival_beat_target_share = if archetype == "usurpers-wake"
                && !entry_id.is_empty()
                && let Some((per_seed_path, _)) = &stamps.confirm_per_seed
            {
                let path_owned = per_seed_path.clone();
                let entry_owned = entry_id.to_owned();
                tokio::task::spawn_blocking(move || {
                    read_rival_beat_target_share(&path_owned, &entry_owned)
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            let (pair_second_mode_id, pair_raw_envelope_bgg, pair_rules_overhead_bgg) =
                extract_pair_fields(bayes_status.as_deref(), config_id, default_overhead);

            return Some(SoloConvergenceInput {
                mode_id: config_id.to_owned(),
                archetype: archetype.to_owned(),
                solo_bgg,
                solo_not_rec_pct,
                solo_voter_share,
                pair_second_mode_id,
                pair_raw_envelope_bgg,
                pair_rules_overhead_bgg,
                rival_beat_target_share,
                confirmed_fresh_deals: confirmed_deals,
            });
        }
    }

    let bs_doc = bayes_status?;
    let portfolio = bs_doc.get("portfolio")?;
    let best = portfolio.get("bestSingle")?;
    let aud = best.get("audience")?;
    let config_id = best.get("configId").and_then(Value::as_str)?;
    let archetype = best
        .get("archetype")
        .and_then(Value::as_str)
        .unwrap_or("solo");
    let solo_bgg = f64_at(aud, "soloBgg")?;
    let solo_not_rec_pct = f64_at(aud, "soloNotRecPct")
        .unwrap_or_else(|| proxy_not_rec_pct(solo_bgg))
        .clamp(0.0, 100.0);
    let solo_voter_share = f64_at(portfolio, "soloVoterShare")
        .unwrap_or(0.22)
        .clamp(0.0, MAX_SOLO_VOTER_SHARE);
    let (pair_second_mode_id, pair_raw_envelope_bgg, pair_rules_overhead_bgg) =
        extract_pair_fields(Some(&bs_doc), config_id, default_overhead);

    Some(SoloConvergenceInput {
        mode_id: config_id.to_owned(),
        archetype: archetype.to_owned(),
        solo_bgg,
        solo_not_rec_pct,
        solo_voter_share,
        pair_second_mode_id,
        pair_raw_envelope_bgg,
        pair_rules_overhead_bgg,
        rival_beat_target_share: None,
        confirmed_fresh_deals: 0,
    })
}
