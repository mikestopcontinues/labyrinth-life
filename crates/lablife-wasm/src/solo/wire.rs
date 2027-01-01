pub use super::wire_action::{WireSoloAction, WireSoloActor};
use crate::wire::{WireCardDef, WireExplorerState, WirePlacedCard, coord_key};
use lablife_core::{CardId, EdgeIdx, HexCoord};
use lablife_rules::types::Power;
use lablife_solo::board::trace_sightline_coords;
use lablife_solo::config::SoloArchetypeConfig;
use lablife_solo::modes::{cumulative_score, shadow_hunt_end_of_turn_danger_coords};
use lablife_solo::session::{SoloEvent, solo_target_points};
use lablife_solo::types::{
    AfterSoloMove, ArchetypeState, HunterPawn, MoveKind, SoloDefeatReason, SoloOutcome, SoloPhase,
    SoloState,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloDefeatReason {
    DeckExhausted,
    ClockExpired,
    OutOfLives,
    OutOfTorches,
    HunterCapture,
    RivalBeatTarget,
    MazeSealed,
    StepBudgetExceeded,
}

impl WireSoloDefeatReason {
    pub const fn from_core(r: SoloDefeatReason) -> Self {
        match r {
            SoloDefeatReason::DeckExhausted => Self::DeckExhausted,
            SoloDefeatReason::ClockExpired => Self::ClockExpired,
            SoloDefeatReason::OutOfLives => Self::OutOfLives,
            SoloDefeatReason::OutOfTorches => Self::OutOfTorches,
            SoloDefeatReason::HunterCapture => Self::HunterCapture,
            SoloDefeatReason::RivalBeatTarget => Self::RivalBeatTarget,
            SoloDefeatReason::MazeSealed => Self::MazeSealed,
            SoloDefeatReason::StepBudgetExceeded => Self::StepBudgetExceeded,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloOutcome {
    Victory,
    Defeat { reason: WireSoloDefeatReason },
}

impl WireSoloOutcome {
    pub const fn from_core(o: SoloOutcome) -> Self {
        match o {
            SoloOutcome::Victory => Self::Victory,
            SoloOutcome::Defeat(r) => Self::Defeat {
                reason: WireSoloDefeatReason::from_core(r),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloMoveKind {
    Normal,
    Gusto,
    #[serde(rename_all = "camelCase")]
    Command {
        ignore_hazards: bool,
    },
    CursedMarch,
}

impl WireSoloMoveKind {
    pub const fn from_core(k: MoveKind) -> Self {
        match k {
            MoveKind::Normal => Self::Normal,
            MoveKind::Gusto => Self::Gusto,
            MoveKind::Command { ignore_hazards } => Self::Command { ignore_hazards },
            MoveKind::CursedMarch => Self::CursedMarch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloAfterMove {
    PlayCard,
    #[serde(rename_all = "camelCase")]
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    FinishPower {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    SecondExplorerMove {
        actor: WireSoloActor,
        steps: u8,
        then_play_card: bool,
    },
    EndTurn,
}

impl WireSoloAfterMove {
    pub const fn from_core(a: AfterSoloMove) -> Self {
        match a {
            AfterSoloMove::PlayCard => Self::PlayCard,
            AfterSoloMove::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            } => Self::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            },
            AfterSoloMove::FinishPower {
                is_greed_bonus,
                greed_depth,
            } => Self::FinishPower {
                is_greed_bonus,
                greed_depth,
            },
            AfterSoloMove::SecondExplorerMove {
                actor,
                steps,
                then_play_card,
            } => Self::SecondExplorerMove {
                actor: WireSoloActor::from_core(actor),
                steps,
                then_play_card,
            },
            AfterSoloMove::EndTurn => Self::EndTurn,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloPhase {
    ChooseLead,
    ChooseTurnOrder,
    #[serde(rename_all = "camelCase")]
    PlayCard {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    ResolvePower {
        power: Power,
        source_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    Move {
        actor: WireSoloActor,
        steps_remaining: u8,
        move_kind: WireSoloMoveKind,
        after: WireSoloAfterMove,
        start_coord: HexCoord,
        hit_hazard_this_move: bool,
        entered_other_hex_this_move: bool,
    },
    #[serde(rename_all = "camelCase")]
    ChooseSwapGoal {
        actor: WireSoloActor,
        after: WireSoloAfterMove,
    },
    #[serde(rename_all = "camelCase")]
    ChooseLuckDiscard {
        discard_remaining: u8,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    GameOver {
        outcome: WireSoloOutcome,
    },
}

impl WireSoloPhase {
    pub const fn from_core(p: &SoloPhase) -> Self {
        match *p {
            SoloPhase::ChooseLead => Self::ChooseLead,
            SoloPhase::ChooseTurnOrder => Self::ChooseTurnOrder,
            SoloPhase::PlayCard {
                is_greed_bonus,
                greed_depth,
            } => Self::PlayCard {
                is_greed_bonus,
                greed_depth,
            },
            SoloPhase::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            } => Self::ChoosePower {
                played_card_id,
                is_greed_bonus,
                greed_depth,
            },
            SoloPhase::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            } => Self::ResolvePower {
                power,
                source_card_id,
                is_greed_bonus,
                greed_depth,
            },
            SoloPhase::Move {
                actor,
                steps_remaining,
                kind,
                after,
                start_coord,
                hit_hazard_this_move,
                entered_other_hex_this_move,
            } => Self::Move {
                actor: WireSoloActor::from_core(actor),
                steps_remaining,
                move_kind: WireSoloMoveKind::from_core(kind),
                after: WireSoloAfterMove::from_core(after),
                start_coord,
                hit_hazard_this_move,
                entered_other_hex_this_move,
            },
            SoloPhase::ChooseSwapGoal { actor, after } => Self::ChooseSwapGoal {
                actor: WireSoloActor::from_core(actor),
                after: WireSoloAfterMove::from_core(after),
            },
            SoloPhase::ChooseLuckDiscard {
                discard_remaining,
                is_greed_bonus,
                greed_depth,
            } => Self::ChooseLuckDiscard {
                discard_remaining,
                is_greed_bonus,
                greed_depth,
            },
            SoloPhase::GameOver { outcome } => Self::GameOver {
                outcome: WireSoloOutcome::from_core(outcome),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireSoloEvent {
    pub seq: u32,
    pub turn: u32,
    pub actor: WireSoloActor,
    pub kind: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub power: Option<Power>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fizzled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub points_delta: Option<i16>,
}

impl From<&SoloEvent> for WireSoloEvent {
    fn from(ev: &SoloEvent) -> Self {
        Self {
            seq: ev.seq,
            turn: ev.turn,
            actor: WireSoloActor::from_core(ev.actor),
            kind: ev.kind.clone(),
            summary: ev.summary.clone(),
            power: ev.power,
            fizzled: ev.fizzled,
            points_delta: ev.points_delta,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireSoloHunterPawn {
    pub pos: WireExplorerState,
    pub gaze_edge: EdgeIdx,
    pub gaze_locked_this_turn: bool,
    pub command_moved_this_turn: bool,
    pub stunned: bool,
    pub sightline_coords: Vec<HexCoord>,
}

impl WireSoloHunterPawn {
    fn from_core(h: &HunterPawn, state: &SoloState) -> Self {
        let playmat = state.config.common.board.playmat_spec();
        Self {
            pos: WireExplorerState::from_core(h.pos),
            gaze_edge: h.gaze_edge,
            gaze_locked_this_turn: h.gaze_locked_this_turn,
            command_moved_this_turn: h.command_moved_this_turn,
            stunned: h.stunned,
            sightline_coords: trace_sightline_coords(
                &state.board,
                h.pos.pos.coord,
                h.gaze_edge,
                playmat,
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "archetype", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireSoloModeState {
    #[serde(rename_all = "camelCase")]
    ShadowHunt {
        hunters: Vec<WireSoloHunterPawn>,
        goals: Vec<Option<CardId>>,
        goal_hits: Vec<u8>,
        banked_goals: Vec<CardId>,
        points: i16,
        torches: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        stalker_persona: Option<CardId>,
        dares_scored: u32,
        bounties_scored: u32,
        gaze_strikes: u32,
        blood_scent_strikes: u32,
        dared_this_turn: bool,
        banked_this_turn: bool,
        end_of_turn_danger_coords: Vec<HexCoord>,
    },
    #[serde(rename_all = "camelCase")]
    UsurpersWake {
        slots: Vec<Option<CardId>>,
        protected_this_turn: Vec<bool>,
        pending_refill: Vec<bool>,
        rival_slot: u8,
        rival_dir_right: bool,
        player_claimed: Vec<CardId>,
        rival_claimed: Vec<CardId>,
        hazard_debt: i16,
        claims_this_turn: u8,
        rival_frozen_this_turn: bool,
        rival_embargoed_this_turn: bool,
        rival_stunned: bool,
        rival_steals: u32,
        rival_denials: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        usurper_persona: Option<CardId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        rival_pawn: Option<WireExplorerState>,
        rival_edge: EdgeIdx,
        rival_edge_locked_this_turn: bool,
        sightline_coords: Vec<HexCoord>,
        score_points: i16,
        spotlight_heists: u32,
        spotlight_catches: u32,
    },
    #[serde(rename_all = "camelCase")]
    PatronTour {
        patron: WireExplorerState,
        patron_edge: EdgeIdx,
        patron_locked_this_turn: bool,
        sightline_coords: Vec<HexCoord>,
        commissions: Vec<Option<CardId>>,
        banked_commissions: Vec<CardId>,
        banked_this_turn: bool,
        points: i16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        taste_persona: Option<CardId>,
        vistas_scored: u32,
        dual_lens_scored: u32,
        taste_bonuses: u32,
        diva_selfies: u32,
    },
    #[serde(rename_all = "camelCase")]
    TheOtherYou {
        partner: WireExplorerState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        goal_a: Option<CardId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        goal_b: Option<CardId>,
        hits_a: u8,
        hits_b: u8,
        banked_a: Vec<CardId>,
        banked_b: Vec<CardId>,
        lead_is_a: bool,
        lives: u8,
        goal_quota_each: u8,
        spent_a: bool,
        spent_b: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        mentor_persona: Option<CardId>,
        synergy_triggers: u32,
        goal_swaps: u32,
        eye_contact_triggers: u32,
    },
}

impl WireSoloModeState {
    pub fn from_core(state: &SoloState) -> Self {
        let playmat = state.config.common.board.playmat_spec();
        match &state.mode {
            ArchetypeState::ShadowHunt(sh) => Self::ShadowHunt {
                hunters: sh
                    .hunters
                    .iter()
                    .map(|h| WireSoloHunterPawn::from_core(h, state))
                    .collect(),
                goals: sh.goals.clone(),
                goal_hits: sh.goal_hits.clone(),
                banked_goals: sh.banked_goals.clone(),
                points: sh.points,
                torches: sh.torches,
                stalker_persona: sh.stalker_persona,
                dares_scored: sh.dares_scored,
                bounties_scored: sh.bounties_scored,
                gaze_strikes: sh.gaze_strikes,
                blood_scent_strikes: sh.blood_scent_strikes,
                dared_this_turn: sh.dared_this_turn,
                banked_this_turn: sh.banked_this_turn,
                end_of_turn_danger_coords: shadow_hunt_end_of_turn_danger_coords(state),
            },
            ArchetypeState::UsurpersWake(uw) => Self::UsurpersWake {
                slots: uw.slots.clone(),
                protected_this_turn: uw.protected_this_turn.clone(),
                pending_refill: uw.pending_refill.clone(),
                rival_slot: uw.rival_slot,
                rival_dir_right: uw.rival_dir_right,
                player_claimed: uw.player_claimed.clone(),
                rival_claimed: uw.rival_claimed.clone(),
                hazard_debt: uw.hazard_debt,
                claims_this_turn: uw.claims_this_turn,
                rival_frozen_this_turn: uw.rival_frozen_this_turn,
                rival_embargoed_this_turn: uw.rival_embargoed_this_turn,
                rival_stunned: uw.rival_stunned,
                rival_steals: uw.rival_steals,
                rival_denials: uw.rival_denials,
                usurper_persona: uw.usurper_persona,
                rival_pawn: uw.rival_pawn.map(WireExplorerState::from_core),
                rival_edge: uw.rival_edge,
                rival_edge_locked_this_turn: uw.rival_edge_locked_this_turn,
                sightline_coords: uw.rival_pawn.map_or_else(Vec::new, |rp| {
                    trace_sightline_coords(&state.board, rp.pos.coord, uw.rival_edge, playmat)
                }),
                score_points: uw.score_points,
                spotlight_heists: uw.spotlight_heists,
                spotlight_catches: uw.spotlight_catches,
            },
            ArchetypeState::PatronTour(pt) => Self::PatronTour {
                patron: WireExplorerState::from_core(pt.patron),
                patron_edge: pt.patron_edge,
                patron_locked_this_turn: pt.patron_locked_this_turn,
                sightline_coords: trace_sightline_coords(
                    &state.board,
                    pt.patron.pos.coord,
                    pt.patron_edge,
                    playmat,
                ),
                commissions: pt.commissions.clone(),
                banked_commissions: pt.banked_commissions.clone(),
                banked_this_turn: pt.banked_this_turn,
                points: pt.points,
                taste_persona: pt.taste_persona,
                vistas_scored: pt.vistas_scored,
                dual_lens_scored: pt.dual_lens_scored,
                taste_bonuses: pt.taste_bonuses,
                diva_selfies: pt.diva_selfies,
            },
            ArchetypeState::OtherYou(oy) => {
                let goal_quota_each = match state.config.archetype {
                    SoloArchetypeConfig::TheOtherYou {
                        goal_quota_each, ..
                    } => goal_quota_each,
                    SoloArchetypeConfig::ShadowHunt { .. }
                    | SoloArchetypeConfig::UsurpersWake { .. }
                    | SoloArchetypeConfig::PatronTour { .. } => 0,
                };
                Self::TheOtherYou {
                    partner: WireExplorerState::from_core(oy.partner),
                    goal_a: oy.goal_a,
                    goal_b: oy.goal_b,
                    hits_a: oy.hits_a,
                    hits_b: oy.hits_b,
                    banked_a: oy.banked_a.clone(),
                    banked_b: oy.banked_b.clone(),
                    lead_is_a: oy.lead_is_a,
                    lives: oy.lives,
                    goal_quota_each,
                    spent_a: oy.spent_a,
                    spent_b: oy.spent_b,
                    mentor_persona: oy.mentor_persona,
                    synergy_triggers: oy.synergy_triggers,
                    goal_swaps: oy.goal_swaps,
                    eye_contact_triggers: oy.eye_contact_triggers,
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[allow(clippy::struct_excessive_bools)]
pub struct WireSoloState {
    pub preset_id: String,
    pub config_label: String,
    pub seed: String,
    pub turn: u32,
    pub score: i32,
    pub target_points: i16,
    pub remaining_clock: usize,
    pub board: BTreeMap<String, WirePlacedCard>,
    pub cards_by_id: BTreeMap<String, WireCardDef>,
    pub explorer: WireExplorerState,
    pub hand: Vec<CardId>,
    pub draw_pile_count: usize,
    pub clock_pile_count: usize,
    pub discard_pile_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub discard_top: Option<CardId>,
    pub crossroads_cards: Vec<CardId>,
    pub turn_played_card: bool,
    pub turn_moved: bool,
    pub sanctuary_active: bool,
    pub sanctuary_on_cooldown: bool,
    pub phase: WireSoloPhase,
    pub mode: WireSoloModeState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outcome: Option<WireSoloOutcome>,
    pub events: Vec<WireSoloEvent>,
    pub action_count: usize,
}

#[must_use]
pub fn core_solo_state_to_wire(
    state: &SoloState,
    preset_id: &str,
    seed: &str,
    cards_by_id: BTreeMap<String, WireCardDef>,
    events: Vec<WireSoloEvent>,
    action_count: usize,
) -> WireSoloState {
    let board = state
        .board
        .iter()
        .map(|(&coord, placed)| (coord_key(coord), WirePlacedCard::from_core(placed)))
        .collect();
    let outcome = match state.phase {
        SoloPhase::GameOver { outcome } => Some(WireSoloOutcome::from_core(outcome)),
        SoloPhase::ChooseLead
        | SoloPhase::ChooseTurnOrder
        | SoloPhase::PlayCard { .. }
        | SoloPhase::ChoosePower { .. }
        | SoloPhase::ResolvePower { .. }
        | SoloPhase::Move { .. }
        | SoloPhase::ChooseSwapGoal { .. }
        | SoloPhase::ChooseLuckDiscard { .. } => None,
    };
    WireSoloState {
        preset_id: preset_id.to_owned(),
        config_label: state.config.label.clone(),
        seed: seed.to_owned(),
        turn: state.turn,
        score: cumulative_score(state),
        target_points: solo_target_points(&state.config),
        remaining_clock: state.remaining_clock(),
        board,
        cards_by_id,
        explorer: WireExplorerState::from_core(state.explorer),
        hand: state.hand.clone(),
        draw_pile_count: state.draw_pile.len(),
        clock_pile_count: state.clock_pile.len(),
        discard_pile_count: state.discard_pile.len(),
        discard_top: state.discard_pile.last().copied(),
        crossroads_cards: state.crossroads_cards.clone(),
        turn_played_card: state.turn_played_card,
        turn_moved: state.turn_moved,
        sanctuary_active: state.is_sanctuary_active(),
        sanctuary_on_cooldown: state.is_sanctuary_on_cooldown(),
        phase: WireSoloPhase::from_core(&state.phase),
        mode: WireSoloModeState::from_core(state),
        outcome,
        events,
        action_count,
    }
}
