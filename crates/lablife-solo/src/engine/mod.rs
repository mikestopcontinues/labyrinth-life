mod apply;
mod connectivity;
mod legal_actions;
mod movement;
mod placement;
mod power_targets;
mod powers;
mod turn_flow;

pub use apply::{apply_action, apply_action_mut};
pub use legal_actions::{get_all_legal_actions, get_legal_actions, is_power_live};

use crate::cards::prepare_initial_pool;
use crate::config::{ClockCoupling, SoloArchetypeConfig, SoloConfig, UsurperObsession};
use crate::error::SoloError;
use crate::modes::setup_archetype;
use crate::types::{ArchetypeState, SoloActor, SoloState, SoloTelemetry, SplitMix64};
use lablife_core::{Seed, hash_seed_64};
use lablife_rules::types::{CardDef, CardId, ExplorerState};
use std::sync::Arc;

/// Creates a fresh 1P solo game state from `seed`, `config`, and the canonical 120-card deck.
pub fn create_solo_game(
    seed: &str,
    config: SoloConfig,
    cards: Arc<[CardDef]>,
) -> Result<SoloState, SoloError> {
    config.validate()?;
    let seed = Seed::new(seed).map_err(SoloError::InvalidSeed)?;
    let mut rng = SplitMix64::new(hash_seed_64(&format!("solo:{}", seed.as_str())));
    let (mut pool, stripped_reserve) =
        prepare_initial_pool(&cards, config.common.charm_command, &mut rng);

    let (board, explorer, mode, phase) = setup_archetype(&config, &cards, &mut pool)?;

    // Hand size 3 (standard solo brief).
    let hand_n = 3usize.min(pool.len());
    let hand: Vec<CardId> = pool.drain(0..hand_n).collect();

    // Crossroads3 reserve for Void optional swaps (only when deck has room).
    let crossroads_n = 3usize.min(pool.len().saturating_sub(12));
    let crossroads_cards: Vec<CardId> = pool.drain(0..crossroads_n).collect();

    // Split remaining pool into draw_pile (+ optional clock_pile) + unseen_reserve!
    let (draw_pile, clock_pile, mut unseen_reserve) = match config.common.clock {
        ClockCoupling::DeckAsClock { deck_size } => {
            let dn = (deck_size as usize).min(pool.len());
            let draw = pool.drain(0..dn).collect();
            (draw, Vec::new(), pool)
        }
        ClockCoupling::SeparateClock { clock_turns } => {
            let cn = (clock_turns as usize).min(pool.len());
            let clock = pool.drain(0..cn).collect();
            (pool, clock, Vec::new())
        }
    };

    // Wave-2 CRN hygiene: ALWAYS draw face-up Persona cards and Rival head-start handicap cards
    // from the BACK of the unused box reserve AFTER dealing flower, goals, market, hand,
    // crossroads, draw_pile, and clock_pile so Controls & Treatments share 100% identical deals!
    let mut mode = mode;
    match (&config.archetype, &mut mode) {
        (
            SoloArchetypeConfig::UsurpersWake {
                obsession,
                rival_starting_claims,
                ..
            },
            ArchetypeState::UsurpersWake(uw),
        ) => {
            if *obsession != UsurperObsession::None
                && let Some(p) = unseen_reserve.pop()
            {
                uw.usurper_persona = Some(p);
            }
            for _ in 0..*rival_starting_claims {
                if let Some(c) = unseen_reserve.pop() {
                    uw.rival_claimed.push(c);
                }
            }
        }
        (
            SoloArchetypeConfig::ShadowHunt {
                stalker_signature,
                stalker_stun_on_match,
                open_goal_count,
                ..
            },
            ArchetypeState::ShadowHunt(sh),
        ) if *stalker_signature || *stalker_stun_on_match => {
            let pick_idx = if *open_goal_count == 1
                && let Some(Some(goal_id)) = sh.goals.first()
            {
                unseen_reserve
                    .iter()
                    .rposition(|&c| !crate::cards::shares_any_power(&cards, c, *goal_id))
                    .or_else(|| unseen_reserve.len().checked_sub(1))
            } else {
                unseen_reserve.len().checked_sub(1)
            };
            if let Some(idx) = pick_idx {
                sh.stalker_persona = Some(unseen_reserve.remove(idx));
            }
        }
        (
            SoloArchetypeConfig::PatronTour {
                taste_persona: true,
                ..
            },
            ArchetypeState::PatronTour(pt),
        ) => {
            pt.taste_persona = unseen_reserve.pop();
        }
        (
            SoloArchetypeConfig::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                ..
            },
            ArchetypeState::OtherYou(oy),
        ) if *mentor_persona || *muse_on_bank => {
            oy.mentor_persona = unseen_reserve.pop();
        }
        _ => {}
    }

    let peak_board = board.len() as u16;
    let state = SoloState {
        rng,
        config: Arc::new(config),
        cards,
        board,
        explorer,
        hand,
        draw_pile,
        clock_pile,
        discard_pile: Vec::new(),
        crossroads_cards,
        stripped_reserve,
        unseen_reserve: Arc::from(unseen_reserve),
        known_top_deck_count: 0,
        known_bottom_deck_count: 0,
        turn: 1,
        turn_played_card: false,
        turn_moved: false,
        turn_chain_powers_mask: 0,
        turn_loud: false,
        turn_score_gained: 0,
        turn_scored_coords: Vec::new(),
        last_placed_coord: None,
        primary_triggered_hex: None,
        pending_collapse_coords: Vec::new(),
        primary_idle_turns: 0,
        partner_idle_turns: 0,
        primary_last_idle_coord: None,
        partner_last_idle_coord: None,
        sanctuary_active_turn: None,
        sanctuary_last_turn: None,
        phase,
        mode,
        telemetry: SoloTelemetry {
            turns: 1,
            peak_board_cards: peak_board,
            ..SoloTelemetry::default()
        },
    };
    Ok(state)
}

pub fn get_actor_explorer(state: &SoloState, actor: SoloActor) -> ExplorerState {
    match actor {
        SoloActor::Primary => state.explorer,
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &state.mode {
                oy.partner
            } else {
                state.explorer
            }
        }
        SoloActor::Hunter(i) => {
            if let ArchetypeState::ShadowHunt(sh) = &state.mode {
                sh.hunters.get(i as usize).map_or(state.explorer, |h| h.pos)
            } else {
                state.explorer
            }
        }
        SoloActor::Rival => {
            if let ArchetypeState::UsurpersWake(uw) = &state.mode {
                uw.rival_pawn.unwrap_or(state.explorer)
            } else {
                state.explorer
            }
        }
        SoloActor::Patron => {
            if let ArchetypeState::PatronTour(pt) = &state.mode {
                pt.patron
            } else {
                state.explorer
            }
        }
    }
}

pub(super) fn get_actor_explorer_mut(
    state: &mut SoloState,
    actor: SoloActor,
) -> &mut ExplorerState {
    match actor {
        SoloActor::Primary => &mut state.explorer,
        SoloActor::Partner => {
            if let ArchetypeState::OtherYou(oy) = &mut state.mode {
                &mut oy.partner
            } else {
                &mut state.explorer
            }
        }
        SoloActor::Hunter(i) => {
            if let ArchetypeState::ShadowHunt(sh) = &mut state.mode {
                sh.hunters
                    .get_mut(i as usize)
                    .map_or(&mut state.explorer, |h| &mut h.pos)
            } else {
                &mut state.explorer
            }
        }
        SoloActor::Rival => match &mut state.mode {
            ArchetypeState::UsurpersWake(uw) => {
                uw.rival_pawn.as_mut().unwrap_or(&mut state.explorer)
            }
            ArchetypeState::OtherYou(_)
            | ArchetypeState::ShadowHunt(_)
            | ArchetypeState::PatronTour(_) => &mut state.explorer,
        },
        SoloActor::Patron => {
            if let ArchetypeState::PatronTour(pt) = &mut state.mode {
                &mut pt.patron
            } else {
                &mut state.explorer
            }
        }
    }
}

pub(super) fn reset_actor_idle(state: &mut SoloState, actor: SoloActor) {
    match actor {
        SoloActor::Primary => {
            state.primary_idle_turns = 0;
            state.primary_last_idle_coord = None;
        }
        SoloActor::Partner => {
            state.partner_idle_turns = 0;
            state.partner_last_idle_coord = None;
        }
        SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {}
    }
}

#[cfg(test)]
mod tests {
    use super::create_solo_game;
    use crate::config::SoloConfig;
    use lablife_core::{DeckGenerationConfig, MAX_SEED_LEN, default_canonical_deck};
    use lablife_rules::types::CardDef;
    use std::sync::Arc;

    fn test_deck() -> Arc<[CardDef]> {
        default_canonical_deck("solo-seed-tests", DeckGenerationConfig::default())
            .expect("canonical deck")
            .0
    }

    #[test]
    fn create_solo_game_rejects_empty_and_whitespace_seeds() {
        let deck = test_deck();
        for bad in ["", " ", "\t\n\r  "] {
            let err = create_solo_game(bad, SoloConfig::patron_tour_baseline(), deck.clone())
                .expect_err("empty/whitespace seed must be rejected");
            assert!(
                err.to_string().contains("Seed"),
                "expected Seed validation error for {bad:?}, got {err}"
            );
        }
    }

    #[test]
    fn create_solo_game_rejects_seeds_over_max_len() {
        let deck = test_deck();
        let ok_128 = "a".repeat(MAX_SEED_LEN);
        create_solo_game(&ok_128, SoloConfig::patron_tour_baseline(), deck.clone())
            .expect("exact MAX_SEED_LEN seed must succeed");

        let too_long_ascii = "a".repeat(MAX_SEED_LEN + 1);
        let err = create_solo_game(
            &too_long_ascii,
            SoloConfig::patron_tour_baseline(),
            deck.clone(),
        )
        .expect_err(">128 ASCII chars must be rejected");
        assert!(
            err.to_string().contains("128"),
            "expected length error, got {err}"
        );

        let too_long_unicode = "λ".repeat(MAX_SEED_LEN + 1);
        let err_u = create_solo_game(&too_long_unicode, SoloConfig::patron_tour_baseline(), deck)
            .expect_err(">128 unicode chars must be rejected");
        assert!(
            err_u.to_string().contains("128"),
            "expected length error, got {err_u}"
        );
    }

    #[test]
    fn create_solo_game_trims_seed_equivalently() {
        let deck = test_deck();
        let cfg = SoloConfig::other_you_baseline();
        let a = create_solo_game("solo-seed-42", cfg.clone(), deck.clone()).expect("trimmed");
        let b = create_solo_game("  \t solo-seed-42 \n ", cfg.clone(), deck.clone())
            .expect("padded seed");
        assert_eq!(a.explorer, b.explorer);
        assert_eq!(a.hand, b.hand);
        assert_eq!(a.draw_pile, b.draw_pile);
        assert_eq!(a.crossroads_cards, b.crossroads_cards);
        assert_eq!(a.board.len(), b.board.len());
        for (coord, placed_a) in &a.board {
            let placed_b = b.board.get(coord).expect("matching board coord");
            assert_eq!(placed_a.card_id, placed_b.card_id);
            assert_eq!(placed_a.rotation, placed_b.rotation);
        }

        // Exact MAX_SEED_LEN with surrounding whitespace trims cleanly and matches unpadded.
        let exact = "x".repeat(MAX_SEED_LEN);
        let padded_exact = format!("  {exact}\t ");
        let c = create_solo_game(&exact, cfg.clone(), deck.clone()).expect("exact 128");
        let d = create_solo_game(&padded_exact, cfg, deck).expect("padded exact 128");
        assert_eq!(c.hand, d.hand);
        assert_eq!(c.draw_pile, d.draw_pile);
    }
}
