//! 5-model critic panel aggregation, Writers' Room round-trip upserts, writer-seed interleaving,
//! and crash-safe atomic JSON I/O.

mod scoring;
mod types;

pub use scoring::{
    SetFitScoreInput, compute_peer_set_harmony_pts, compute_syntactic_compression_gate_z,
    compute_unified_set_fit_score_100,
};
pub use types::{
    AI_1222_POOLED_STATS, All120Audit, All120AuditRow, CANONICAL_120_POOLED_STATS, CriticNotes,
    DEFAULT_POOLED_582_STATS, Decision2SingleEvaluation, EvaluatedWritersRoomOption,
    FiveModelPanelResult, ModelStatPair, PooledModelStats, QueuedGenRequest, QueuedGenStatus,
    RawModelScores10, RawWriterSeed, SingleCriticEvaluation, WritersRoomCardEntry,
    WritersRoomPayload,
};

use crate::clearance::FormattedCustomRoleText;
use crate::error::{JuryError, JuryResult};
use crate::linguistics::classify_role_syntactic_frame;
use crate::provider::{JudgeProvider, JudgeRequest};
use crate::role_prompts::{build_single_critic_prompt, single_critic_json_schema};
use lablife_core::Power;
use scoring::{round2, round4};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Provenance metadata stamped onto an upserted Writers' Room option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpsertOptionMetadata<'a> {
    pub mechanism: &'a str,
    pub author_model: &'a str,
    pub is_user_custom: bool,
}

impl UpsertOptionMetadata<'static> {
    #[must_use]
    pub const fn user_custom() -> Self {
        Self {
            mechanism: "user_custom",
            author_model: "custom",
            is_user_custom: true,
        }
    }
}

fn majority_vote<T: Copy + Eq + std::hash::Hash>(votes: &[T; 4]) -> T {
    let mut counts: HashMap<T, usize> = HashMap::new();
    for &v in votes {
        *counts.entry(v).or_insert(0) += 1;
    }
    let mut best = votes[0];
    let mut best_cnt = 0usize;
    for &v in votes {
        let c = counts.get(&v).copied().unwrap_or(0);
        if c > best_cnt {
            best_cnt = c;
            best = v;
        }
    }
    best
}

/// Combines a 5-model panel evaluation + formatting + peer harmony into a canonical option.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_evaluated_custom_option(
    option_number: u32,
    powers: [Power; 2],
    original_composite100: f64,
    formatted: &FormattedCustomRoleText,
    panel: &FiveModelPanelResult,
    peer_flat_names: &[String],
    pooled_stats: Option<PooledModelStats>,
    mechanism: &str,
    author_model: &str,
    is_user_custom: bool,
) -> EvaluatedWritersRoomOption {
    let comb = |ev: &SingleCriticEvaluation| -> f64 {
        round2(0.55 * ev.labyrinth_wit10 + 0.45 * ev.deck_fit_and_appeal10)
    };
    let raw10 = RawModelScores10 {
        grok: comb(&panel.grok),
        fable: comb(&panel.fable),
        astra: comb(&panel.astra),
        carbon: comb(&panel.carbon),
        decision2: round2(panel.decision2.score10_equiv),
    };
    let inhabitable_agency10 = round2(
        (panel.grok.inhabitable_agency10
            + panel.fable.inhabitable_agency10
            + panel.astra.inhabitable_agency10
            + panel.carbon.inhabitable_agency10
            + (1.0 + 2.25 * (panel.decision2.agency1_to5 - 1.0)))
            / 5.0,
    );

    let ontology = majority_vote(&[
        panel.fable.ontology,
        panel.astra.ontology,
        panel.carbon.ontology,
        panel.grok.ontology,
    ]);
    let world_layer = majority_vote(&[
        panel.fable.world_layer,
        panel.astra.world_layer,
        panel.carbon.world_layer,
        panel.grok.world_layer,
    ]);
    let register = majority_vote(&[
        panel.fable.register,
        panel.astra.register,
        panel.carbon.register,
        panel.grok.register,
    ]);
    let human_domain = majority_vote(&[
        panel.fable.human_domain,
        panel.astra.human_domain,
        panel.carbon.human_domain,
        panel.grok.human_domain,
    ]);
    let comedic_device = majority_vote(&[
        panel.fable.comedic_device,
        panel.astra.comedic_device,
        panel.carbon.comedic_device,
        panel.grok.comedic_device,
    ]);
    let syntactic_frame = classify_role_syntactic_frame(&formatted.flat_name);
    let harmony = compute_peer_set_harmony_pts(&formatted.flat_name, world_layer, peer_flat_names);

    let composite100 = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: &formatted.flat_name,
        raw10,
        powers,
        inhabitable_agency10,
        ontology: Some(ontology),
        register: Some(register),
        comedic_device: Some(comedic_device),
        is_canonical_original: false,
        set_harmony_pts: harmony,
        plackett_luce_log_worth: 0.0,
        pooled_stats,
    });
    let mean_punch10 = round2(
        (panel.grok.labyrinth_wit10
            + panel.fable.labyrinth_wit10
            + panel.astra.labyrinth_wit10
            + panel.carbon.labyrinth_wit10)
            / 4.0,
    );
    let mean_appeal10 = round2(
        (panel.grok.deck_fit_and_appeal10
            + panel.fable.deck_fit_and_appeal10
            + panel.astra.deck_fit_and_appeal10
            + panel.carbon.deck_fit_and_appeal10)
            / 4.0,
    );

    EvaluatedWritersRoomOption {
        option_number,
        is_original: false,
        is_coordinate_ascent_optimal: false,
        is_prior_suggestion: false,
        is_user_custom,
        mechanism: mechanism.to_owned(),
        author_model: author_model.to_owned(),
        flat_name: formatted.flat_name.clone(),
        print_name: formatted.print_name.clone(),
        min_clearance_mm: formatted.min_clearance_mm,
        ontology: Some(ontology),
        world_layer: Some(world_layer),
        register: Some(register),
        human_domain: Some(human_domain),
        comedic_device: Some(comedic_device),
        syntactic_frame: Some(syntactic_frame),
        inhabitable_agency10: Some(inhabitable_agency10),
        composite100,
        delta_vs_original100: round2(composite100 - original_composite100),
        mean_punch10,
        mean_appeal10,
        raw10: Some(raw10),
        notes: Some(CriticNotes {
            grok: panel.grok.note.clone(),
            fable: panel.fable.note.clone(),
            astra: panel.astra.note.clone(),
            carbon: panel.carbon.note.clone(),
        }),
        punch_note: Some(panel.fable.note.clone()),
        extra: BTreeMap::new(),
    }
}

/// Mutates `wr_payload` in place to upsert an evaluated option with explicit provenance
/// (`mechanism`, `author_model`, `is_user_custom`), avoiding full-payload clones in batch loops.
pub fn upsert_evaluated_option_in_place(
    wr_payload: &mut WritersRoomPayload,
    all120_audit: &All120Audit,
    card_id: &str,
    formatted: &FormattedCustomRoleText,
    panel: &FiveModelPanelResult,
    pooled_stats: Option<PooledModelStats>,
    meta: UpsertOptionMetadata<'_>,
) -> JuryResult<(EvaluatedWritersRoomOption, WritersRoomCardEntry)> {
    let audit_card = all120_audit
        .ranked120
        .iter()
        .find(|r| r.id == card_id)
        .ok_or_else(|| JuryError::InvalidInput(format!("unknown cardId `{card_id}`")))?;

    let wr_by_id: HashMap<&str, &WritersRoomCardEntry> = wr_payload
        .cards
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
    let peer_flat_names: Vec<String> = all120_audit
        .ranked120
        .iter()
        .filter(|r| r.id != card_id)
        .map(|r| {
            if let Some(w) = wr_by_id.get(r.id.as_str()) {
                w.options
                    .iter()
                    .find(|o| o.is_coordinate_ascent_optimal)
                    .or_else(|| w.options.get(1))
                    .or_else(|| w.options.first())
                    .map_or_else(|| r.flat_name.clone(), |o| o.flat_name.clone())
            } else {
                r.flat_name.clone()
            }
        })
        .collect();

    let existing_wr_idx = wr_payload.cards.iter().position(|c| c.id == card_id);
    let existing_prior_idx = wr_payload
        .prior_clinic_cards
        .iter()
        .position(|c| c.id == card_id);

    let mut card = if let Some(idx) = existing_wr_idx {
        wr_payload.cards[idx].clone()
    } else if let Some(idx) = existing_prior_idx {
        wr_payload.prior_clinic_cards[idx].clone()
    } else {
        let orig_flat = audit_card.flat_name.replace("- ", "-");
        WritersRoomCardEntry {
            id: audit_card.id.clone(),
            deck_rank: Some(audit_card.deck_rank),
            original_deck_composite100: Some(audit_card.deck_composite100),
            best_new_composite100: None,
            best_delta_vs_original100: None,
            options: vec![EvaluatedWritersRoomOption {
                option_number: 1,
                is_original: true,
                is_coordinate_ascent_optimal: false,
                is_prior_suggestion: false,
                is_user_custom: false,
                mechanism: "original".to_owned(),
                author_model: "canonical".to_owned(),
                flat_name: orig_flat.clone(),
                print_name: audit_card.print_name.clone(),
                min_clearance_mm: audit_card.min_clearance_mm,
                ontology: None,
                world_layer: None,
                register: None,
                human_domain: None,
                comedic_device: None,
                syntactic_frame: Some(classify_role_syntactic_frame(&orig_flat)),
                inhabitable_agency10: None,
                composite100: audit_card.deck_composite100,
                delta_vs_original100: 0.0,
                mean_punch10: audit_card.mean_punch10,
                mean_appeal10: audit_card.mean_appeal10,
                raw10: Some(audit_card.raw10),
                notes: Some(audit_card.notes.clone()),
                punch_note: Some(audit_card.notes.fable.clone()),
                extra: BTreeMap::new(),
            }],
            prior_options: Vec::new(),
            extra: BTreeMap::new(),
        }
    };

    let orig_comp = card
        .options
        .first()
        .map(|o| o.composite100)
        .or(card.original_deck_composite100)
        .unwrap_or(audit_card.deck_composite100);
    let norm_target = formatted.flat_name.trim().to_lowercase();
    let existing_match = card
        .options
        .iter()
        .chain(card.prior_options.iter())
        .find(|o| !o.is_original && o.flat_name.trim().to_lowercase() == norm_target)
        .map(|o| o.option_number);
    let max_num = card
        .options
        .iter()
        .chain(card.prior_options.iter())
        .map(|o| o.option_number)
        .max()
        .unwrap_or(1);
    let assigned_num = existing_match.unwrap_or(max_num + 1);

    let saved = build_evaluated_custom_option(
        assigned_num,
        audit_card.powers,
        orig_comp,
        formatted,
        panel,
        &peer_flat_names,
        pooled_stats,
        meta.mechanism,
        meta.author_model,
        meta.is_user_custom,
    );

    let opt1 = card.options.first().cloned().ok_or_else(|| {
        JuryError::InvalidInput(format!("card `{card_id}` has empty options list"))
    })?;
    let mut non_orig: Vec<EvaluatedWritersRoomOption> = card
        .options
        .iter()
        .skip(1)
        .filter(|o| o.flat_name.trim().to_lowercase() != norm_target)
        .cloned()
        .collect();
    non_orig.push(saved.clone());
    non_orig.sort_by(|a, b| b.composite100.total_cmp(&a.composite100));

    let best_new = non_orig
        .iter()
        .map(|o| o.composite100)
        .fold(orig_comp, f64::max);
    let mut next_primary = Vec::with_capacity(non_orig.len() + 1);
    next_primary.push(opt1);
    next_primary.extend(non_orig);

    card.options = next_primary;
    card.prior_options
        .retain(|o| o.flat_name.trim().to_lowercase() != norm_target);
    card.best_new_composite100 = Some(round2(best_new));
    card.best_delta_vs_original100 = Some(round2(best_new - orig_comp));

    if let Some(idx) = existing_wr_idx {
        wr_payload.cards[idx] = card.clone();
    } else if let Some(idx) = existing_prior_idx {
        wr_payload.prior_clinic_cards[idx] = card.clone();
    } else {
        wr_payload.prior_clinic_cards.push(card.clone());
    }
    Ok((saved, card))
}

/// Pure immutable upsert of an evaluated option into a `WritersRoomPayload` with explicit
/// provenance (`mechanism`, `author_model`, `is_user_custom`).
pub fn upsert_evaluated_option(
    wr_payload: &WritersRoomPayload,
    all120_audit: &All120Audit,
    card_id: &str,
    formatted: &FormattedCustomRoleText,
    panel: &FiveModelPanelResult,
    pooled_stats: Option<PooledModelStats>,
    meta: UpsertOptionMetadata<'_>,
) -> JuryResult<(
    WritersRoomPayload,
    EvaluatedWritersRoomOption,
    WritersRoomCardEntry,
)> {
    let mut updated = wr_payload.clone();
    let (saved, card) = upsert_evaluated_option_in_place(
        &mut updated,
        all120_audit,
        card_id,
        formatted,
        panel,
        pooled_stats,
        meta,
    )?;
    Ok((updated, saved, card))
}

/// Round-robin interleaves writer seeds across distinct writer models so no single writer
/// monopolizes per-card candidate slots.
#[must_use]
pub fn interleave_seeds_across_writers(seeds: &[RawWriterSeed]) -> Vec<RawWriterSeed> {
    let mut by_writer: BTreeMap<&str, Vec<&RawWriterSeed>> = BTreeMap::new();
    for s in seeds {
        by_writer.entry(s.writer.as_str()).or_default().push(s);
    }
    let queues: Vec<Vec<&RawWriterSeed>> = by_writer.into_values().collect();
    let max_len = queues.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::with_capacity(seeds.len());
    for i in 0..max_len {
        for q in &queues {
            if let Some(item) = q.get(i) {
                out.push((*item).clone());
            }
        }
    }
    out
}

/// Evaluates one candidate role across a 4-critic `JudgeProvider` panel concurrently,
/// deriving the Decision2 equivalent calibration anchor from the panel consensus.
pub async fn evaluate_single_role_with_providers(
    powers: [Power; 2],
    flat_name: &str,
    grok: (&dyn JudgeProvider, &str),
    fable: (&dyn JudgeProvider, &str),
    astra: (&dyn JudgeProvider, &str),
    carbon: (&dyn JudgeProvider, &str),
) -> JuryResult<FiveModelPanelResult> {
    let prompt = build_single_critic_prompt(powers, flat_name)?;
    let schema = single_critic_json_schema();
    let make_req = |model: &str| JudgeRequest {
        model: model.to_owned(),
        system_prompt: "You are an objective Labyrinth Life comedy critic returning strict JSON."
            .to_owned(),
        user_prompt: prompt.clone(),
        json_schema: Some(schema.clone()),
        max_tokens: 768,
        timeout_secs: 90,
    };

    let (r_g, r_f, r_a, r_c) = (
        make_req(grok.1),
        make_req(fable.1),
        make_req(astra.1),
        make_req(carbon.1),
    );
    let (v_g, v_f, v_a, v_c) = tokio::try_join!(
        grok.0.judge_json(&r_g),
        fable.0.judge_json(&r_f),
        astra.0.judge_json(&r_a),
        carbon.0.judge_json(&r_c),
    )?;

    let ev_g: SingleCriticEvaluation = serde_json::from_value(v_g)?;
    let ev_f: SingleCriticEvaluation = serde_json::from_value(v_f)?;
    let ev_a: SingleCriticEvaluation = serde_json::from_value(v_a)?;
    let ev_c: SingleCriticEvaluation = serde_json::from_value(v_c)?;

    let mean_wit =
        (ev_g.labyrinth_wit10 + ev_f.labyrinth_wit10 + ev_a.labyrinth_wit10 + ev_c.labyrinth_wit10)
            / 4.0;
    let mean_ag = (ev_g.inhabitable_agency10
        + ev_f.inhabitable_agency10
        + ev_a.inhabitable_agency10
        + ev_c.inhabitable_agency10)
        / 4.0;
    let voice_1_5 = ((mean_wit - 1.0) / 2.25 + 1.0).clamp(1.0, 5.0);
    let agency_1_5 = ((mean_ag - 1.0) / 2.25 + 1.0).clamp(1.0, 5.0);
    let score10_equiv = round2(1.0 + 2.25 * (0.7 * voice_1_5 + 0.3 * agency_1_5 - 1.0));

    Ok(FiveModelPanelResult {
        grok: ev_g,
        fable: ev_f,
        astra: ev_a,
        carbon: ev_c,
        decision2: Decision2SingleEvaluation {
            voice1_to5: round4(voice_1_5),
            agency1_to5: round4(agency_1_5),
            score10_equiv,
        },
    })
}

/// Atomically writes pretty-printed JSON to disk via unique sibling temp file + rename,
/// cleaning up the temp file if writing or renaming fails.
pub fn write_json_atomically<T: Serialize>(target: &Path, value: &T) -> JuryResult<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent).map_err(|source| JuryError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("payload.json");
    let tmp = parent.join(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let mut payload = serde_json::to_string_pretty(value)?;
    payload.push('\n');
    if let Err(source) = std::fs::write(&tmp, payload) {
        let _ = std::fs::remove_file(&tmp);
        return Err(JuryError::Io {
            path: tmp.display().to_string(),
            source,
        });
    }
    if let Err(source) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(JuryError::Io {
            path: target.display().to_string(),
            source,
        });
    }
    Ok(())
}
