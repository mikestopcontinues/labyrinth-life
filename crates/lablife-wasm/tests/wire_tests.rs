use lablife_rules::types::{GameOverReason, GamePhase, OverdriveMode, RulesetConfig};
use lablife_wasm::wire::{
    WireCardDef, WireGameState, WireRulesetConfig, core_state_to_wire, wire_state_to_core,
};
use std::collections::BTreeMap;

fn sample_wire_state(overdrive_mode: OverdriveMode, reshuffles: u32) -> WireGameState {
    let mut core_rs = RulesetConfig::canonical();
    core_rs.overdrive_mode = overdrive_mode;
    let mut core = lablife_rules::engine::create_game("wire-test-seed", 2, 10, core_rs, None)
        .expect("create_game");
    core.telemetry.reshuffles = reshuffles;
    let cards_by_id: BTreeMap<String, WireCardDef> = core
        .cards
        .iter()
        .map(|c| (c.id.to_string(), WireCardDef::from(c)))
        .collect();
    let player_meta = vec![
        ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
        ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
    ];
    let mut wire_rs: WireRulesetConfig = serde_json::from_str(
        r#"{
          "id": "test",
          "name": "Test",
          "description": "Test",
          "commandSteps": 5,
          "matchPoints": 2,
          "mismatchPoints": -1,
          "deadEndPenalty": -1,
          "allowNegativeScores": false,
          "initialHandSize": 5,
          "targetPointsByPlayerCount": { "2": 10 },
          "connectivityMode": "touched-only",
          "reorientMustFlip": true,
          "powerChainMode": "no-repeat-power",
          "commandCanWinOnOtherTurn": true,
          "stealthScoring": "all-entered",
          "stealthAllowRevisitCard": true,
          "deckExhaustionMode": "reshuffle-then-sudden-death",
          "voidOnEmptyDeck": "keep-goal",
          "deadlockMode": "draw-tie",
          "placementOverflowMode": "replace-to-discard",
          "infinitePlaymat": false,
          "disabledPowers": []
        }"#,
    )
    .expect("wire ruleset json");
    wire_rs.overdrive_mode = overdrive_mode;
    core_state_to_wire(
        &core,
        "seed".to_owned(),
        wire_rs,
        &player_meta,
        cards_by_id,
        Vec::new(),
    )
}

#[test]
fn wire_round_trip_preserves_reshuffles_for_overdrive_mode() {
    let ws = sample_wire_state(OverdriveMode::BonusMatchPoint, 1);
    assert_eq!(ws.reshuffles, 1);
    let json = serde_json::to_string(&ws).expect("serialize");
    let parsed: WireGameState = serde_json::from_str(&json).expect("deserialize");
    let core = wire_state_to_core(&parsed).expect("to_core");
    assert_eq!(core.telemetry.reshuffles, 1);
    assert!(core.is_overdrive_active());
    assert_eq!(core.effective_match_points(), 3);

    let ws_lower = sample_wire_state(OverdriveMode::LowerTargetByTwo, 2);
    let core_lower = wire_state_to_core(&ws_lower).expect("to_core");
    assert!(core_lower.is_overdrive_active());
    assert_eq!(core_lower.effective_target_points(), 8);
}

#[test]
fn wire_round_trip_preserves_game_over_reason_kind() {
    for reason in [
        GameOverReason::TargetReached,
        GameOverReason::SuddenDeathEnded,
        GameOverReason::DrawExhausted,
        GameOverReason::DeadlockTie,
    ] {
        let mut ws = sample_wire_state(OverdriveMode::None, 0);
        let mut core = wire_state_to_core(&ws).expect("to_core");
        core.phase = GamePhase::GameOver {
            winner_ids: vec![0],
            reason,
        };
        let player_meta = vec![
            ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
            ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
        ];
        ws = core_state_to_wire(
            &core,
            ws.seed,
            ws.ruleset,
            &player_meta,
            ws.cards_by_id,
            Vec::new(),
        );
        let restored = wire_state_to_core(&ws).expect("restore");
        assert_eq!(
            restored.phase,
            GamePhase::GameOver {
                winner_ids: vec![0],
                reason,
            }
        );
    }
}
