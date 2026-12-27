//! Icon Studio & Overview icon summary endpoints.

use crate::audience_api::{load_audience_file, pick_fields};
use crate::config::LabdConfig;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn project_icon_candidate(raw: &Value) -> Option<Value> {
    let obj = raw.as_object()?;
    let out = pick_fields(
        obj,
        &[
            "id",
            "power",
            "title",
            "svgPathD",
            "totalScore100",
            "rankWithinPower",
            "balancedSvgPathD",
        ],
    );
    out.get("id")?;
    Some(Value::Object(out))
}

type IconIndex = (Value, String, HashMap<String, Vec<Value>>, Vec<Value>);

fn build_icon_index(cfg: &LabdConfig) -> Option<IconIndex> {
    let (perm, _, mtime) = load_audience_file(cfg, "icon-permutation-study.json")?;
    let mut by_power: HashMap<String, Vec<Value>> = HashMap::new();
    let mut by_id: HashMap<String, Value> = HashMap::new();

    if let Some(cands) = perm.get("candidates").and_then(Value::as_array) {
        for raw in cands {
            if let Some(proj) = project_icon_candidate(raw) {
                if let Some(id) = proj.get("id").and_then(Value::as_str) {
                    by_id.insert(id.to_owned(), proj.clone());
                }
                if let Some(p) = proj.get("power").and_then(Value::as_str) {
                    by_power.entry(p.to_owned()).or_default().push(proj);
                }
            }
        }
    }

    let mut ref_ids = HashSet::new();
    if let Some(sel) = perm.get("mikeWorkingSelection").and_then(Value::as_object) {
        for v in sel.values().filter_map(Value::as_str) {
            ref_ids.insert(v.to_owned());
        }
    }
    if let Some(sets) = perm.get("rankedSets").and_then(Value::as_array) {
        for s in sets {
            if let Some(ibp) = s.get("iconsByPower").and_then(Value::as_object) {
                for v in ibp.values().filter_map(Value::as_str) {
                    ref_ids.insert(v.to_owned());
                }
            }
        }
    }
    let set_referenced: Vec<Value> = ref_ids
        .into_iter()
        .filter_map(|id| by_id.get(&id).cloned())
        .collect();
    Some((perm, mtime, by_power, set_referenced))
}

/// `GET /api/icons/studio`
#[must_use]
pub fn load_icon_studio_data(cfg: &LabdConfig, initial_power: Option<&str>) -> Value {
    let icon_audit = load_audience_file(cfg, "icon-system-audit.json").map(|(v, _, _)| v);
    let legibility = load_audience_file(cfg, "visual-legibility-audit.json").map(|(v, _, _)| v);
    let icon_studies = json!({
        "iconAudit": icon_audit,
        "legibilityAudit": legibility,
    });

    let Some((perm, mtime, by_power, set_ref)) = build_icon_index(cfg) else {
        return json!({
            "permutations": null,
            "permutationsMtime": null,
            "iconStudies": icon_studies,
        });
    };

    let active_power = initial_power
        .filter(|p| by_power.contains_key(*p))
        .or_else(|| by_power.contains_key("lust").then_some("lust"))
        .or_else(|| by_power.keys().next().map(String::as_str))
        .unwrap_or("lust")
        .to_owned();

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for c in set_ref
        .into_iter()
        .chain(by_power.get(&active_power).cloned().unwrap_or_default())
    {
        if let Some(id) = c.get("id").and_then(Value::as_str)
            && seen.insert(id.to_owned())
        {
            candidates.push(c);
        }
    }

    json!({
        "permutations": {
            "generatedAt": perm.get("generatedAt").cloned(),
            "totalCandidates": perm.get("totalCandidates").cloned(),
            "candidatesPerPower": perm.get("candidatesPerPower").cloned(),
            "mikeWorkingSelection": perm.get("mikeWorkingSelection").cloned(),
            "rankedSets": perm.get("rankedSets").cloned(),
            "loadedPowers": [active_power],
            "candidates": candidates,
        },
        "permutationsMtime": mtime,
        "iconStudies": icon_studies,
    })
}

/// `GET /api/icons/candidates/:power`
#[must_use]
pub fn load_icon_candidates_for_power(cfg: &LabdConfig, power: &str) -> Value {
    let candidates = build_icon_index(cfg)
        .and_then(|(_, _, mut by_power, _)| by_power.remove(power))
        .unwrap_or_default();
    json!({
        "power": power,
        "candidates": candidates,
    })
}

/// Icon summary slice embedded inside `load_overview_audience_summary`.
#[must_use]
pub fn load_overview_icon_summary(cfg: &LabdConfig) -> Option<Value> {
    build_icon_index(cfg).map(|(perm, _, _, set_ref)| {
        json!({
            "totalCandidates": perm.get("totalCandidates").cloned(),
            "mikeWorkingSelection": perm.get("mikeWorkingSelection").cloned(),
            "rankedSets": perm.get("rankedSets").cloned(),
            "setReferenced": set_ref,
        })
    })
}
