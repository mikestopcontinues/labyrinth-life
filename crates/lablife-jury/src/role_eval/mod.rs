//! N-judge critic panel aggregation (active 3-model `fable + astra + decision2` or legacy
//! 5-model checkpoints), Writers' Room round-trip upserts, writer-seed interleaving, and
//! crash-safe atomic JSON I/O.

mod aggregate;
mod scoring;
mod types;

pub use aggregate::{
    CRITIC_PRIORITY_ORDER, PanelAggregation, PanelSoftShares, aggregate_panel, majority_vote_slice,
    validate_critic_eval_scores, validate_panel_scores,
};
pub use scoring::{
    PeerStemIndex, SetFitScoreInput, compute_peer_set_harmony_pts,
    compute_unified_set_fit_score_100,
};
pub use types::{
    All120Audit, All120AuditRow, CriticNotes, Decision2SingleEvaluation,
    EvaluatedWritersRoomOption, FiveModelPanelResult, ModelStatPair,
    PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS, PROMPT_V2_SCORING_WEIGHTS, PanelModelIds, PooledModelStats,
    QueuedGenRequest, QueuedGenStatus, RawModelScores10, RawWriterSeed, SingleCriticEvaluation,
    UNIFIED_191_PROMPT_V2_STATS, WritersRoomCardEntry, WritersRoomPayload,
};

use crate::clearance::FormattedCustomRoleText;
use crate::error::{JuryError, JuryResult};
use crate::linguistics::classify_role_syntactic_frame;
use crate::provider::{
    DecisionJudgeProvider, DecisionRequest, JudgeProvider, JudgeRequest, MIN_FRONTIER_MAX_TOKENS,
};
use crate::role_prompts::{
    SINGLE_CRITIC_SYSTEM_PROMPT, build_single_critic_prompt, single_critic_json_schema,
};
use lablife_core::Power;
use scoring::round2;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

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

/// Combines any active 3-model or legacy 5-model panel evaluation + formatting + peer harmony
/// into a canonical option via the single shared [`aggregate_panel`] kernel.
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
    let agg = aggregate_panel(panel);
    let syntactic_frame = classify_role_syntactic_frame(&formatted.flat_name);
    let harmony =
        compute_peer_set_harmony_pts(&formatted.flat_name, agg.world_layer, peer_flat_names);

    let composite100 = compute_unified_set_fit_score_100(&SetFitScoreInput {
        flat_name: &formatted.flat_name,
        raw10: agg.raw10,
        powers,
        inhabitable_agency10: agg.inhabitable_agency10,
        ontology: Some(agg.ontology),
        register: Some(agg.register),
        comedic_device: Some(agg.comedic_device),
        is_canonical_original: false,
        set_harmony_pts: harmony,
        plackett_luce_log_worth: 0.0,
        pooled_stats,
    });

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
        ontology: Some(agg.ontology),
        world_layer: Some(agg.world_layer),
        register: Some(agg.register),
        human_domain: Some(agg.human_domain),
        comedic_device: Some(agg.comedic_device),
        syntactic_frame: Some(syntactic_frame),
        inhabitable_agency10: Some(agg.inhabitable_agency10),
        composite100,
        delta_vs_original100: round2(composite100 - original_composite100),
        mean_punch10: agg.mean_punch10,
        mean_appeal10: agg.mean_appeal10,
        raw10: Some(agg.raw10),
        notes: Some(agg.notes),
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

/// Evaluates one candidate role across the pruned active 3-model live panel concurrently
/// (`claude-fable-5-2`, `openai/gpt-6.3-astra`, and `gemini-decision-2` PMF), validating all
/// numeric scores are finite and in range. Dead `grok-4.7` and `gemini-4-helium` calls are omitted.
pub async fn evaluate_active_panel_with_providers(
    powers: [Power; 2],
    flat_name: &str,
    fable: (&dyn JudgeProvider, &str),
    astra: (&dyn JudgeProvider, &str),
    decision2: (&dyn DecisionJudgeProvider, &str),
) -> JuryResult<FiveModelPanelResult> {
    let prompt = build_single_critic_prompt(powers, flat_name)?;
    let schema = single_critic_json_schema();
    let make_req = |model: &str| JudgeRequest {
        model: model.to_owned(),
        system_prompt: SINGLE_CRITIC_SYSTEM_PROMPT.to_owned(),
        user_prompt: prompt.clone(),
        json_schema: Some(schema.clone()),
        max_tokens: MIN_FRONTIER_MAX_TOKENS,
        timeout_secs: 180,
    };
    let decision_req = DecisionRequest {
        model: decision2.1.to_owned(),
        powers,
        flat_name: flat_name.to_owned(),
        timeout_secs: 90,
    };

    let (r_f, r_a) = (make_req(fable.1), make_req(astra.1));
    let (v_f, v_a, ev_d2) = tokio::try_join!(
        fable.0.judge_json(&r_f),
        astra.0.judge_json(&r_a),
        decision2.0.evaluate_decision(&decision_req),
    )?;

    let ev_f: SingleCriticEvaluation = serde_json::from_value(v_f)?;
    let ev_a: SingleCriticEvaluation = serde_json::from_value(v_a)?;
    let panel = FiveModelPanelResult {
        grok: None,
        fable: ev_f,
        astra: ev_a,
        carbon: None,
        decision2: ev_d2,
        panel_models: Some(PanelModelIds {
            grok: None,
            fable: fable.1.to_owned(),
            astra: astra.1.to_owned(),
            carbon: None,
            decision2: decision2.1.to_owned(),
        }),
    };
    validate_panel_scores(&panel)?;
    Ok(panel)
}

/// Evaluates one candidate role across all 5 providers concurrently (retained for legacy
/// 5-model calibration replays & tests), validating all numeric scores are finite and in range.
pub async fn evaluate_single_role_with_providers(
    powers: [Power; 2],
    flat_name: &str,
    grok: (&dyn JudgeProvider, &str),
    fable: (&dyn JudgeProvider, &str),
    astra: (&dyn JudgeProvider, &str),
    carbon: (&dyn JudgeProvider, &str),
    decision2: (&dyn DecisionJudgeProvider, &str),
) -> JuryResult<FiveModelPanelResult> {
    let prompt = build_single_critic_prompt(powers, flat_name)?;
    let schema = single_critic_json_schema();
    let make_req = |model: &str| JudgeRequest {
        model: model.to_owned(),
        system_prompt: SINGLE_CRITIC_SYSTEM_PROMPT.to_owned(),
        user_prompt: prompt.clone(),
        json_schema: Some(schema.clone()),
        max_tokens: MIN_FRONTIER_MAX_TOKENS,
        timeout_secs: 180,
    };
    let decision_req = DecisionRequest {
        model: decision2.1.to_owned(),
        powers,
        flat_name: flat_name.to_owned(),
        timeout_secs: 90,
    };

    let (r_g, r_f, r_a, r_c) = (
        make_req(grok.1),
        make_req(fable.1),
        make_req(astra.1),
        make_req(carbon.1),
    );
    let (v_g, v_f, v_a, v_c, ev_d2) = tokio::try_join!(
        grok.0.judge_json(&r_g),
        fable.0.judge_json(&r_f),
        astra.0.judge_json(&r_a),
        carbon.0.judge_json(&r_c),
        decision2.0.evaluate_decision(&decision_req),
    )?;

    let ev_g: SingleCriticEvaluation = serde_json::from_value(v_g)?;
    let ev_f: SingleCriticEvaluation = serde_json::from_value(v_f)?;
    let ev_a: SingleCriticEvaluation = serde_json::from_value(v_a)?;
    let ev_c: SingleCriticEvaluation = serde_json::from_value(v_c)?;
    let panel = FiveModelPanelResult {
        grok: Some(ev_g),
        fable: ev_f,
        astra: ev_a,
        carbon: Some(ev_c),
        decision2: ev_d2,
        panel_models: Some(PanelModelIds {
            grok: Some(grok.1.to_owned()),
            fable: fable.1.to_owned(),
            astra: astra.1.to_owned(),
            carbon: Some(carbon.1.to_owned()),
            decision2: decision2.1.to_owned(),
        }),
    };
    validate_panel_scores(&panel)?;
    Ok(panel)
}

/// Atomically writes pretty-printed JSON to disk via `lablife_store::io::write_json_atomic`
/// (unique sibling temp file + fsync + rename, cleaning up the temp file on any error).
pub fn write_json_atomically<T: Serialize>(target: &Path, value: &T) -> JuryResult<()> {
    lablife_store::io::write_json_atomic(target, value, true).map_err(|err| match err {
        lablife_store::StoreError::Io { path, source, .. } => JuryError::Io { path, source },
        lablife_store::StoreError::Json(source) => JuryError::Json(source),
        other @ (lablife_store::StoreError::Sqlx(_)
        | lablife_store::StoreError::Validation(_)
        | lablife_store::StoreError::MissingData(_)
        | lablife_store::StoreError::InvalidData(_)
        | lablife_store::StoreError::Signal(_)
        | lablife_store::StoreError::WriteCallback { .. }
        | lablife_store::StoreError::GpuBusy { .. }) => JuryError::Store(other),
    })
}
