#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use lablife_core::Power;
use lablife_jury::provider::{
    AGENCY_RUBRIC, DECISION2_AGENCY_INSTRUCTIONS, DECISION2_INPUT_PREAMBLE,
    DECISION2_VOICE_INSTRUCTIONS, DecisionRequest, VOICE_RUBRIC, build_decision2_request_body,
};
use lablife_jury::{SINGLE_ROLE_BIBLE, build_single_critic_prompt};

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
    for forbidden in [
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
    ] {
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
}
