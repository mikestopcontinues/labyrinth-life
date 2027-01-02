#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::Power;
use lablife_jury::provider::{
    AGENCY_RUBRIC, DECISION2_AGENCY_INSTRUCTIONS, DECISION2_INPUT_PREAMBLE,
    DECISION2_VOICE_INSTRUCTIONS, DecisionRequest, VOICE_RUBRIC, build_decision2_request_body,
};
use lablife_jury::{
    QueuedCardPromptSpec, SINGLE_CRITIC_SYSTEM_PROMPT, SINGLE_ROLE_BIBLE,
    build_queued_writer_pod_prompt, build_single_critic_prompt, compute_rescore_prompt_fnv1a64,
    hash_rescore_prompt_components, single_critic_json_schema,
};

const FORBIDDEN_POOL_TITLES: [&str; 17] = [
    "the maze pope",
    "maze pope",
    "minotaur jackson",
    "mata hari seldon",
    "sole parishioner of st. near miss",
    "bursar of the windfall viaduct",
    "cupid, licensed and bonded",
    "one really determined mailman",
    "a sentient can of whipped cream",
    "the creator of labyrinth life",
    "a sugar daddy who splits the check",
    "a mentor who charges by the epiphany",
    "sisyphus, on a winning streak",
    "the goalpost mover, night shift",
    "a tooth fairy with pliers",
    "a generic scientist",
    "a landscape photographer",
];

#[test]
fn prompt_v2_excludes_calibration_pool_anchors_and_enforces_anti_slop_rubric() {
    let mut all_prompt_text = String::new();
    all_prompt_text.push_str(SINGLE_ROLE_BIBLE);
    all_prompt_text.push('\n');
    all_prompt_text.push_str(DECISION2_INPUT_PREAMBLE);
    all_prompt_text.push('\n');
    all_prompt_text.push_str(DECISION2_VOICE_INSTRUCTIONS);
    all_prompt_text.push('\n');
    all_prompt_text.push_str(DECISION2_AGENCY_INSTRUCTIONS);
    for line in VOICE_RUBRIC.iter().chain(AGENCY_RUBRIC.iter()) {
        all_prompt_text.push('\n');
        all_prompt_text.push_str(line);
    }
    let lower = all_prompt_text.to_ascii_lowercase();

    // Must never leak calibration-pool titles into prompt templates.
    for forbidden in FORBIDDEN_POOL_TITLES {
        assert!(
            !lower.contains(forbidden),
            "Prompt-v2 leaked calibration pool role `{forbidden}`"
        );
    }

    // Verified non-pool canonical anchors must appear in both text-critic and Decision2 voice rubrics.
    for anchor in [
        "the adventure capitalist",
        "a pacifist conquistador",
        "the mayor (by default)",
        "a truly original elvis impersonator",
        "a cleaning lady with something to hide",
        "a stealer of candy from babies",
    ] {
        assert!(
            SINGLE_ROLE_BIBLE.contains(anchor),
            "SINGLE_ROLE_BIBLE missing non-pool anchor `{anchor}`"
        );
        assert!(
            VOICE_RUBRIC[4].contains(anchor),
            "VOICE_RUBRIC[4] missing non-pool anchor `{anchor}`"
        );
    }

    // Live builders must pass zero-rule-blurb checks and frame attributes as loose flavor.
    let critic_prompt =
        build_single_critic_prompt([Power::Logic, Power::Wit], "a synthetic placeholder role")
            .unwrap();
    assert!(critic_prompt.contains("Table-Read Laugh & Playable Identity First"));
    assert!(critic_prompt.contains("NOT a literal crossword checklist"));
    assert!(critic_prompt.contains("Anti-AI-Slop Penalties"));

    let d2_body = build_decision2_request_body(&DecisionRequest {
        model: "gemini-decision-2".to_owned(),
        powers: [Power::Logic, Power::Wit],
        flat_name: "a synthetic placeholder role".to_owned(),
        timeout_secs: 60,
    })
    .unwrap();
    let d2_input = d2_body["input"][0]["text"].as_str().unwrap();
    assert!(d2_input.contains("NOT a literal checklist"));

    // Queued writer-pod prompt must also pass zero-rule-blurb & zero-pool-anchor checks.
    let pod_prompt = build_queued_writer_pod_prompt(
        &[QueuedCardPromptSpec {
            card_id: "base-001".to_owned(),
            powers: [Power::Logic, Power::Wit],
            current_active_flat_name: "a synthetic placeholder role".to_owned(),
            existing_option_flats: Vec::new(),
        }],
        &["a synthetic placeholder role".to_owned()],
        "pilot-check",
        3,
    )
    .unwrap();
    let pod_lower = pod_prompt.to_ascii_lowercase();
    for forbidden in FORBIDDEN_POOL_TITLES {
        assert!(
            !pod_lower.contains(forbidden),
            "writer-pod prompt leaked calibration pool role `{forbidden}`"
        );
    }
}

#[test]
fn prompt_hash_is_deterministic_and_sensitive_to_every_template_component() {
    let h1 = compute_rescore_prompt_fnv1a64().unwrap();
    let h2 = compute_rescore_prompt_fnv1a64().unwrap();
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 16);

    let critic =
        build_single_critic_prompt([Power::Logic, Power::Wit], "__PROMPT_HASH_PLACEHOLDER__")
            .unwrap();
    let schema = serde_json::to_string(&single_critic_json_schema()).unwrap();
    let d2 = serde_json::to_string(
        &build_decision2_request_body(&DecisionRequest {
            model: String::new(),
            powers: [Power::Logic, Power::Wit],
            flat_name: "__PROMPT_HASH_PLACEHOLDER__".to_owned(),
            timeout_secs: 0,
        })
        .unwrap(),
    )
    .unwrap();

    let base = hash_rescore_prompt_components(SINGLE_CRITIC_SYSTEM_PROMPT, &critic, &schema, &d2);
    assert_eq!(base, h1);

    // Mutating ANY single wrapper/system/schema/decision2 component changes the hash.
    assert_ne!(
        base,
        hash_rescore_prompt_components(
            &format!("{SINGLE_CRITIC_SYSTEM_PROMPT}!"),
            &critic,
            &schema,
            &d2
        )
    );
    assert_ne!(
        base,
        hash_rescore_prompt_components(
            SINGLE_CRITIC_SYSTEM_PROMPT,
            &format!("{critic} "),
            &schema,
            &d2
        )
    );
    assert_ne!(
        base,
        hash_rescore_prompt_components(
            SINGLE_CRITIC_SYSTEM_PROMPT,
            &critic,
            &format!("{schema} "),
            &d2
        )
    );
    assert_ne!(
        base,
        hash_rescore_prompt_components(
            SINGLE_CRITIC_SYSTEM_PROMPT,
            &critic,
            &schema,
            &format!("{d2} ")
        )
    );
}

#[test]
fn unified_set_fit_applies_agency_gate_symmetrically_at_low_agency() {
    use lablife_jury::{
        RawModelScores10, RoleComedicDevice, RoleOntology, RoleRegister, SetFitScoreInput,
        compute_unified_set_fit_score_100,
    };

    let raw10 = RawModelScores10 {
        grok: Some(6.0),
        fable: 7.0,
        astra: 6.8,
        carbon: Some(5.5),
        decision2: 6.9,
    };
    for ontology in RoleOntology::ALL {
        let low_canon = compute_unified_set_fit_score_100(&SetFitScoreInput {
            flat_name: "low agency role",
            raw10,
            powers: [Power::Logic, Power::Wit],
            inhabitable_agency10: 4.0,
            ontology: Some(ontology),
            register: Some(RoleRegister::DeadpanMetaRestraint),
            comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
            is_canonical_original: true,
            set_harmony_pts: 0.0,
            plackett_luce_log_worth: 0.0,
            pooled_stats: None,
        });
        let low_ai = compute_unified_set_fit_score_100(&SetFitScoreInput {
            flat_name: "low agency role",
            raw10,
            powers: [Power::Logic, Power::Wit],
            inhabitable_agency10: 4.0,
            ontology: Some(ontology),
            register: Some(RoleRegister::DeadpanMetaRestraint),
            comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
            is_canonical_original: false,
            set_harmony_pts: 0.0,
            plackett_luce_log_worth: 0.0,
            pooled_stats: None,
        });
        let high = compute_unified_set_fit_score_100(&SetFitScoreInput {
            flat_name: "high agency role",
            raw10,
            powers: [Power::Logic, Power::Wit],
            inhabitable_agency10: 9.0,
            ontology: Some(ontology),
            register: Some(RoleRegister::DeadpanMetaRestraint),
            comedic_device: Some(RoleComedicDevice::SelfDetonatingOxymoron),
            is_canonical_original: true,
            set_harmony_pts: 0.0,
            plackett_luce_log_worth: 0.0,
            pooled_stats: None,
        });
        assert_eq!(
            low_canon, low_ai,
            "agency gate must not exempt canonical originals for {ontology:?}"
        );
        assert!(
            high > low_canon + 5.0,
            "low agency (4.0) must be penalized relative to high agency (9.0) for {ontology:?}: high={high} vs low={low_canon}"
        );
    }
}
