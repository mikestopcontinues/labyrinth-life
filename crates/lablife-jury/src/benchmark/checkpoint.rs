//! Checkpoint loading, prompt-hash/model/vendor resume validation, and partial-failure flushing
//! for `benchmark-panel`.

use super::types::{
    BENCHMARK_RAW10_FORMULA, BENCHMARK_SCHEMA_VERSION, BenchmarkCardEntry, BenchmarkCheckpoint,
    BenchmarkPanelInput, CriticVendor,
};
use crate::error::{JuryError, JuryResult};
use crate::provider::DEFAULT_DECISION2_MODEL;
use crate::rescore::RescoreTargetRole;
use crate::role_eval::write_json_atomically;
use jiff::Timestamp;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn resolve_d2_model_name(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        DEFAULT_DECISION2_MODEL.to_owned()
    } else {
        t.to_owned()
    }
}

fn validate_and_record_models(
    cp: &mut BenchmarkCheckpoint,
    input: &BenchmarkPanelInput,
    d2_model: &str,
) -> JuryResult<()> {
    if input.run_decision2_exp {
        let recorded_d2 = cp.decision2_model.as_deref().or_else(|| {
            cp.cards
                .values()
                .find_map(|c| c.decision2_expanded.as_ref().map(|d| d.model.as_str()))
        });
        if let Some(prev) = recorded_d2
            && prev != d2_model
        {
            return Err(JuryError::InvalidInput(format!(
                "decision2 model mismatch on resume (`{prev}` != `{d2_model}`); use a fresh --out path"
            )));
        }
        cp.decision2_model = Some(d2_model.to_owned());
    }

    for (vendor, model) in &input.extra_critics {
        let expected = vendor.label();
        let recorded_vendor = cp
            .extra_critic_vendors
            .get(model)
            .map(String::as_str)
            .or_else(|| {
                cp.cards
                    .values()
                    .find_map(|c| c.extra_critics.get(model).map(|e| e.provider.as_str()))
            });
        if let Some(prev_vendor) = recorded_vendor
            && prev_vendor != expected
        {
            return Err(JuryError::InvalidInput(format!(
                "critic vendor mismatch on resume for `{model}` (`{prev_vendor}` != `{expected}`); use a fresh --out path"
            )));
        }
        cp.extra_critic_vendors
            .insert(model.clone(), expected.to_owned());
    }
    Ok(())
}

pub(super) fn load_or_init_checkpoint(
    input: &BenchmarkPanelInput,
    pool_hash: &str,
    d2_model: &str,
    d2_hash: Option<&str>,
    critic_hash: Option<&str>,
    pool_len: usize,
) -> JuryResult<BenchmarkCheckpoint> {
    let pool_str = input.pool_path.display().to_string();
    if !input.out_path.exists() {
        let now = Timestamp::now().to_string();
        let mut extra_critic_vendors = BTreeMap::new();
        for (vendor, model) in &input.extra_critics {
            extra_critic_vendors.insert(model.clone(), vendor.label().to_owned());
        }
        return Ok(BenchmarkCheckpoint {
            schema_version: BENCHMARK_SCHEMA_VERSION,
            generated_at: now.clone(),
            updated_at: now,
            pool_path: pool_str,
            pool_fnv1a64: pool_hash.to_owned(),
            decision2_model: input.run_decision2_exp.then(|| d2_model.to_owned()),
            extra_critic_vendors,
            decision2_exp_prompt_fnv1a64: d2_hash.map(ToOwned::to_owned),
            critic_prompt_fnv1a64: critic_hash.map(ToOwned::to_owned),
            raw10_formula: BENCHMARK_RAW10_FORMULA.to_owned(),
            is_mock: false,
            total_pool_cards: pool_len,
            failed_tasks: BTreeMap::new(),
            cards: BTreeMap::new(),
        });
    }
    let raw = std::fs::read_to_string(&input.out_path).map_err(|source| JuryError::Io {
        path: input.out_path.display().to_string(),
        source,
    })?;
    let mut cp: BenchmarkCheckpoint = serde_json::from_str(&raw)?;
    if cp.schema_version != BENCHMARK_SCHEMA_VERSION {
        return Err(JuryError::InvalidInput(format!(
            "benchmark checkpoint `{}` schema mismatch: {} vs {BENCHMARK_SCHEMA_VERSION}",
            input.out_path.display(),
            cp.schema_version
        )));
    }
    if cp.pool_fnv1a64 != pool_hash {
        return Err(JuryError::InvalidInput(format!(
            "benchmark checkpoint `{}` pool hash mismatch; use a fresh --out path",
            input.out_path.display()
        )));
    }
    if let Some(h) = d2_hash {
        let has_d2 = cp.cards.values().any(|c| c.decision2_expanded.is_some());
        if let Some(prev) = &cp.decision2_exp_prompt_fnv1a64 {
            if prev != h {
                return Err(JuryError::InvalidInput(format!(
                    "decision2-exp prompt hash mismatch ({prev} != {h}); use a fresh --out path"
                )));
            }
        } else if has_d2 {
            return Err(JuryError::InvalidInput(
                "checkpoint contains decision2Expanded entries without stored decision2ExpPromptFnv1a64; use a fresh --out path".to_owned(),
            ));
        }
        cp.decision2_exp_prompt_fnv1a64 = Some(h.to_owned());
    }
    if let Some(h) = critic_hash {
        let has_critics = cp.cards.values().any(|c| !c.extra_critics.is_empty());
        if let Some(prev) = &cp.critic_prompt_fnv1a64 {
            if prev != h {
                return Err(JuryError::InvalidInput(format!(
                    "critic prompt hash mismatch ({prev} != {h}); use a fresh --out path"
                )));
            }
        } else if has_critics {
            return Err(JuryError::InvalidInput(
                "checkpoint contains extraCritics entries without stored criticPromptFnv1a64; use a fresh --out path".to_owned(),
            ));
        }
        cp.critic_prompt_fnv1a64 = Some(h.to_owned());
    }
    validate_and_record_models(&mut cp, input, d2_model)?;
    cp.total_pool_cards = pool_len;
    Ok(cp)
}

pub(super) fn ensure_card_entry<'a>(
    cards: &'a mut BTreeMap<String, BenchmarkCardEntry>,
    target: &RescoreTargetRole,
) -> &'a mut BenchmarkCardEntry {
    cards
        .entry(target.role_key.clone())
        .or_insert_with(|| BenchmarkCardEntry {
            id: target.id.clone(),
            role_key: target.role_key.clone(),
            powers: target.powers,
            flat_name: target.flat_name.clone(),
            print_name: target.print_name.clone(),
            decision2_expanded: None,
            extra_critics: BTreeMap::new(),
        })
}

pub(super) fn summarize_counts(
    cp: &BenchmarkCheckpoint,
    extra_models: &[(CriticVendor, String)],
) -> (usize, BTreeMap<String, usize>) {
    let d2_done = cp
        .cards
        .values()
        .filter(|c| c.decision2_expanded.is_some())
        .count();
    let mut extras = BTreeMap::new();
    for (_, m) in extra_models {
        let cnt = cp
            .cards
            .values()
            .filter(|c| c.extra_critics.contains_key(m))
            .count();
        extras.insert(m.clone(), cnt);
    }
    (d2_done, extras)
}

pub(super) fn flush_checkpoint_on_err(
    path: &Path,
    cp: &BenchmarkCheckpoint,
    dirty: usize,
) -> String {
    if dirty == 0 {
        return String::new();
    }
    match write_json_atomically(path, cp) {
        Ok(()) => String::new(),
        Err(err) => format!(" (checkpoint flush also failed: {err})"),
    }
}
