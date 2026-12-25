#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod agents;
pub mod encoder;
pub mod eval;

pub use agents::{
    choose_action_with_policy, evaluate_state_lexicographic, is_progress_value, SoloAgentConfig,
    SoloAgentTier,
};
pub use encoder::{
    encode_solo_action_features, encode_solo_rule_features, encode_solo_state_features, ACTION_DIM,
    MAX_CANDIDATE_ACTIONS, RULE_DIM, STATE_DIM,
};
pub use eval::{
    compute_policy_jsd, compute_solo_score, measure_paired_crn_policy_jsd, play_solo_game,
    summarize_results, SoloEvalSummary, SoloGameResult, SoloScoreBreakdown,
};

#[cfg(test)]
mod tests {
    use super::*;
    use labyrinth_deck::DeckGenerationConfig;
    use labyrinth_rules::types::default_canonical_deck;
    use labyrinth_solo::config::SoloConfig;

    #[test]
    fn ismcts32_plays_all_7_archetypes_without_errors() {
        let (cards, _) =
            default_canonical_deck("solo-ai-smoke", DeckGenerationConfig::default())
                .expect("deck");
        let configs = [
            SoloConfig::other_you_baseline(),
            SoloConfig::shadow_hunt_baseline(),
            SoloConfig::devils_arithmetic_baseline(),
            SoloConfig::no_honor_baseline(),
            SoloConfig::usurpers_wake_baseline(),
            SoloConfig::ferryman_baseline(),
            SoloConfig::ouroboros_baseline(),
        ];
        for cfg in configs {
            let res = play_solo_game(
                "smoke-0",
                cfg.clone(),
                cards.clone(),
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32),
                12345,
            )
            .expect("ismcts32 game");
            assert!(res.turns >= 1, "{} had 0 turns", cfg.label);
        }
    }

    #[test]
    fn encoder_dimensions_and_observability_invariant() {
        let (cards, _) =
            default_canonical_deck("solo-enc-smoke", DeckGenerationConfig::default())
                .expect("deck");
        let cfg = SoloConfig::no_honor_baseline();
        let mut s1 = labyrinth_solo::create_solo_game("enc-0", cfg.clone(), cards.clone())
            .expect("state 1");
        let mut s2 = s1.clone();
        // Permuting unseen middle draw_pile MUST produce identical state encoding!
        let mid_end = s2.draw_pile.len() - s2.known_bottom_deck_count;
        if mid_end > s2.known_top_deck_count + 1 {
            s2.draw_pile.swap(s2.known_top_deck_count, mid_end - 1);
        }
        let e1 = encode_solo_state_features(&s1);
        let e2 = encode_solo_state_features(&s2);
        assert_eq!(e1, e2, "encoder leaked hidden draw_pile order!");
        assert_eq!(encode_solo_rule_features(&cfg).len(), RULE_DIM);
        // Verify upgraded local 7-hex neighborhood [208..348] and 5-step lookahead [348..384] are populated!
        assert!(
            e1[208..348].iter().any(|&v| v.abs() > 0.0),
            "local 7-hex neighborhood features must be populated"
        );
        assert!(
            e1[348..364].iter().any(|&v| v.abs() > 0.0),
            "5-step lookahead features must be populated"
        );
        let legal = labyrinth_solo::get_legal_actions(&s1, 4);
        let a_feat = encode_solo_action_features(&s1, legal[0]);
        assert_eq!(a_feat.len(), ACTION_DIM);
        assert!(
            a_feat[80..112].iter().any(|&v| v.abs() > 0.0),
            "BoardOverlay2 action outlook features must be populated"
        );
        let _ = &mut s1;
    }

    #[test]
    fn encoder_distinguishes_creativity_rotations_stealth_edges_and_partner_moves() {
        use labyrinth_rules::types::{Facing, HexCoord, Portal, TilePos};
        use labyrinth_solo::types::{AfterSoloMove, MoveKind, SoloAction, SoloActor, SoloPhase};

        let (cards, _) =
            default_canonical_deck("solo-enc-col", DeckGenerationConfig::default()).expect("deck");
        let cfg = SoloConfig::other_you_baseline();
        let mut state = labyrinth_solo::create_solo_game("col-0", cfg, cards).expect("state");

        // 1. PowerCreativity rotations must NOT collide!
        let hc = state.hand[0];
        let f0 = encode_solo_action_features(
            &state,
            SoloAction::PowerCreativity {
                hand_card_id: hc,
                target: HexCoord::ORIGIN,
                rotation: 0,
            },
        );
        let f1 = encode_solo_action_features(
            &state,
            SoloAction::PowerCreativity {
                hand_card_id: hc,
                target: HexCoord::ORIGIN,
                rotation: 3,
            },
        );
        assert_ne!(f0, f1, "PowerCreativity distinct rotations collided");

        // 2. PowerStealth distinct edges on same hex must NOT collide!
        let st0 = encode_solo_action_features(
            &state,
            SoloAction::PowerStealth {
                dest: TilePos {
                    coord: HexCoord::ORIGIN,
                    world_edge: 0,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            },
        );
        let st1 = encode_solo_action_features(
            &state,
            SoloAction::PowerStealth {
                dest: TilePos {
                    coord: HexCoord::ORIGIN,
                    world_edge: 3,
                    portal: Portal::Outer,
                },
                facing: Facing::In,
            },
        );
        assert_ne!(st0, st1, "PowerStealth distinct edges collided");

        // 3. SoloPhase::Move must distinguish Primary vs Partner actor in both state and action encodings!
        state.phase = SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: MoveKind::Normal,
            after: AfterSoloMove::EndTurn,
            start_coord: state.explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
        let s_primary = encode_solo_state_features(&state);
        let a_primary = encode_solo_action_features(&state, SoloAction::StepMove { branch: None });

        state.phase = SoloPhase::Move {
            actor: SoloActor::Partner,
            steps_remaining: 5,
            kind: MoveKind::Normal,
            after: AfterSoloMove::EndTurn,
            start_coord: state.explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
        let s_partner = encode_solo_state_features(&state);
        let a_partner = encode_solo_action_features(&state, SoloAction::StepMove { branch: None });
        assert_ne!(s_primary, s_partner, "Move phase state must distinguish Primary vs Partner");
        assert_ne!(a_primary, a_partner, "StepMove action must distinguish Primary vs Partner");
    }
}
