use super::dispatch::setup_mode;
use crate::board::{best_connected_explorer_on, find_connecting_rotation, place_setup_card};
use crate::cards::shares_any_power;
use crate::config::{SoloArchetypeConfig, SoloConfig};
use crate::error::SoloError;
use crate::types::{
    AfterSoloMove, ArchetypeState, HunterPawn, OtherYouState, ShadowHuntState, SoloActor,
    SoloPhase, UsurpersWakeState,
};
use lablife_rules::hex::{ALL_EDGES, neighbor_coord};
use lablife_rules::types::{BoardMap, CardDef, CardId, ExplorerState, HexCoord, PlaymatSpec};

/// Sets up the starting board, Explorer, and archetype-specific state from a shuffled `pool`.
pub fn setup_archetype(
    config: &SoloConfig,
    cards: &[CardDef],
    pool: &mut Vec<CardId>,
) -> Result<(BoardMap, ExplorerState, ArchetypeState, SoloPhase), SoloError> {
    let mut board = BoardMap::new();
    let playmat = config.common.board.playmat_spec();

    // Place center card at (0,0).
    let center_id = take_card(pool, "setup")?;
    place_setup_card(&mut board, center_id, HexCoord::ORIGIN, 0);

    // Starting 7-card flower (or 3-card line if starting_flower == false).
    if config.common.starting_flower {
        for edge in ALL_EDGES {
            let cid = take_card(pool, "setup")?;
            let coord = neighbor_coord(HexCoord::ORIGIN, edge);
            let rot = find_connecting_rotation(&board, cards, cid, coord, playmat);
            place_setup_card(&mut board, cid, coord, rot);
        }
    } else {
        for edge in [0u8, 3u8] {
            let cid = take_card(pool, "setup")?;
            let coord = neighbor_coord(HexCoord::ORIGIN, edge);
            let rot = find_connecting_rotation(&board, cards, cid, coord, playmat);
            place_setup_card(&mut board, cid, coord, rot);
        }
    }

    let default_explorer = best_connected_explorer_on(&board, cards, HexCoord::ORIGIN, playmat)
        .ok_or(SoloError::InvalidSetupPosition(
            "center card has no valid explorer position",
        ))?;

    let mut initial_phase = match config.common.turn_order {
        lablife_rules::types::TurnOrderMode::MoveThenPlay => SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: 5,
            kind: crate::types::MoveKind::Normal,
            after: AfterSoloMove::PlayCard,
            start_coord: default_explorer.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        },
        lablife_rules::types::TurnOrderMode::PlayThenMove => SoloPhase::PlayCard {
            is_greed_bonus: false,
            greed_depth: 0,
        },
        lablife_rules::types::TurnOrderMode::ChoicePerTurn => SoloPhase::ChooseTurnOrder,
    };

    let (explorer, mode) = setup_mode(
        config,
        &board,
        cards,
        playmat,
        pool,
        default_explorer,
        &mut initial_phase,
    )?;
    Ok((board, explorer, mode, initial_phase))
}

pub(super) fn setup_other_you(
    config: &SoloConfig,
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    default_explorer: ExplorerState,
    initial_phase: &mut SoloPhase,
) -> Result<(ExplorerState, ArchetypeState), SoloError> {
    let SoloArchetypeConfig::TheOtherYou {
        cadence,
        lives,
        choose_lead,
        follow_steps,
        ..
    } = &config.archetype
    else {
        return Err(SoloError::InvalidSetupPosition(
            "mismatched TheOtherYou config",
        ));
    };
    let c_a = neighbor_coord(HexCoord::ORIGIN, 0);
    let c_b = neighbor_coord(HexCoord::ORIGIN, 3);
    let exp_a = best_connected_explorer_on(board, cards, c_a, playmat).unwrap_or(default_explorer);
    let exp_b = best_connected_explorer_on(board, cards, c_b, playmat).unwrap_or(default_explorer);
    let goal_a = take_card(pool, "setup")?;
    let goal_b = match take_disjoint_card(cards, pool, goal_a) {
        Some(c) => c,
        None => take_card(pool, "setup")?,
    };
    let lead_steps = if *cadence == crate::config::DualCadence::Both4 {
        4
    } else {
        5
    };
    let shadow_steps = (*follow_steps).min(lead_steps);
    if *choose_lead {
        *initial_phase = SoloPhase::ChooseLead;
    } else if matches!(initial_phase, SoloPhase::Move { .. }) {
        *initial_phase = SoloPhase::Move {
            actor: SoloActor::Primary,
            steps_remaining: lead_steps,
            kind: crate::types::MoveKind::Normal,
            after: match cadence {
                crate::config::DualCadence::Alternate => AfterSoloMove::PlayCard,
                crate::config::DualCadence::Both4 | crate::config::DualCadence::Both5 => {
                    AfterSoloMove::SecondExplorerMove {
                        actor: SoloActor::Partner,
                        steps: shadow_steps,
                        then_play_card: true,
                    }
                }
            },
            start_coord: exp_a.pos.coord,
            hit_hazard_this_move: false,
            entered_other_hex_this_move: false,
        };
    }
    Ok((
        exp_a,
        ArchetypeState::OtherYou(OtherYouState {
            partner: exp_b,
            goal_a: Some(goal_a),
            goal_b: Some(goal_b),
            hits_a: 0,
            hits_b: 0,
            banked_a: Vec::new(),
            banked_b: Vec::new(),
            pending_bank_a: false,
            pending_bank_b: false,
            lead_is_a: true,
            lives: *lives,
            partner_triggered_hex: None,
            hit_a_this_turn: false,
            hit_b_this_turn: false,
            used_cc_this_turn: false,
            swapped_goals_this_turn: false,
            synergy_triggers: 0,
            goal_swaps: 0,
            spent_a: false,
            spent_b: false,
            mentor_persona: None,
            mentor_triggered_this_turn: false,
            mentor_triggers: 0,
            eye_contact_triggered_this_turn: false,
            eye_contact_triggers: 0,
        }),
    ))
}

pub(super) fn setup_shadow_hunt(
    config: &SoloConfig,
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    default_explorer: ExplorerState,
) -> Result<(ExplorerState, ArchetypeState), SoloError> {
    let SoloArchetypeConfig::ShadowHunt {
        hunter_count,
        torches,
        open_goal_count,
        ..
    } = &config.archetype
    else {
        return Err(SoloError::InvalidSetupPosition(
            "mismatched ShadowHunt config",
        ));
    };
    let n_goals = (*open_goal_count as usize).max(1);
    let mut goals = Vec::with_capacity(n_goals);
    for _ in 0..n_goals {
        goals.push(Some(take_card(pool, "setup")?));
    }
    let mut hunters = Vec::with_capacity(*hunter_count as usize);
    let h0_coord = neighbor_coord(HexCoord::ORIGIN, 0);
    let h0_pos = best_connected_explorer_on(board, cards, h0_coord, playmat).ok_or(
        SoloError::InvalidSetupPosition("no valid hunter 0 position"),
    )?;
    hunters.push(HunterPawn {
        pos: h0_pos,
        triggered_devour: false,
        moved_last_turn: false,
        idle_turns: 0,
        mislead_edge: None,
        command_moved_this_turn: false,
        gaze_edge: 3, // Starts at neighbor(0), facing toward (0,0) along edge 3.
        gaze_locked_this_turn: false,
        stunned: false,
    });
    if *hunter_count >= 2 {
        let h1_coord = neighbor_coord(HexCoord::ORIGIN, 3);
        let h1_pos = best_connected_explorer_on(board, cards, h1_coord, playmat).ok_or(
            SoloError::InvalidSetupPosition("no valid hunter 1 position"),
        )?;
        hunters.push(HunterPawn {
            pos: h1_pos,
            triggered_devour: false,
            moved_last_turn: false,
            idle_turns: 0,
            mislead_edge: None,
            command_moved_this_turn: false,
            gaze_edge: 0, // Starts at neighbor(3), facing toward (0,0) along edge 0.
            gaze_locked_this_turn: false,
            stunned: false,
        });
    }
    Ok((
        default_explorer,
        ArchetypeState::ShadowHunt(ShadowHuntState {
            hunters,
            goals,
            goal_hits: vec![0; n_goals],
            banked_goals: Vec::new(),
            points: 0,
            torches: *torches,
            wall_phase_parity: false,
            stalker_persona: None,
            dares_scored: 0,
            dared_this_turn: false,
            dared_bounty_this_turn: false,
            pending_dares: Vec::new(),
            dare_bounty_paid_goals: Vec::new(),
            banked_this_turn: false,
            bounties_scored: 0,
            gaze_strikes: 0,
            blood_scent_strikes: 0,
        }),
    ))
}

pub(super) fn setup_usurpers_offboard(
    market_width: u8,
    pool: &mut Vec<CardId>,
    default_explorer: ExplorerState,
) -> Result<(ExplorerState, ArchetypeState), SoloError> {
    let w = market_width as usize;
    let mut slots = Vec::with_capacity(w);
    for _ in 0..w {
        slots.push(Some(take_card(pool, "setup")?));
    }
    Ok((
        default_explorer,
        ArchetypeState::UsurpersWake(UsurpersWakeState {
            slots,
            protected_this_turn: vec![false; w],
            pending_refill: vec![false; w],
            rival_slot: 0,
            rival_dir_right: true,
            player_claimed: Vec::new(),
            rival_claimed: Vec::new(),
            hazard_debt: 0,
            claims_this_turn: 0,
            rival_frozen_this_turn: false,
            rival_embargoed_this_turn: false,
            rival_steals: 0,
            rival_denials: 0,
            usurper_persona: None,
            rival_stunned: false,
            rival_stunned_pending: false,
            denied_rival_this_turn: false,
            lead_streak: 0,
            obsession_triggers: 0,
            ended_by_coup: false,
            rival_pawn: None,
            rival_edge: 0,
            rival_edge_locked_this_turn: false,
            rival_command_moved_this_turn: false,
            score_points: 0,
            spotlight_heists: 0,
            spotlight_catches: 0,
        }),
    ))
}

fn take_card(pool: &mut Vec<CardId>, context: &'static str) -> Result<CardId, SoloError> {
    if pool.is_empty() {
        return Err(SoloError::SetupPoolExhausted { context });
    }
    Ok(pool.remove(0))
}

fn take_disjoint_card(cards: &[CardDef], pool: &mut Vec<CardId>, avoid: CardId) -> Option<CardId> {
    let idx = pool
        .iter()
        .position(|&c| !shares_any_power(cards, c, avoid))?;
    Some(pool.remove(idx))
}
