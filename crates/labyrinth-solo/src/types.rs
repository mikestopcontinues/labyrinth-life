use crate::config::SoloConfig;
use labyrinth_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, Facing, HexCoord, Portal, Power, TilePos,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Pure-Rust wasm32-safe `SplitMix64` PRNG (zero `rand`/`getrandom` dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn gen_range_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % upper
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.gen_range_usize(i + 1);
            slice.swap(i, j);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoloActor {
    Primary,
    Partner,
    Hunter(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoveKind {
    Normal,
    Gusto,
    Command {
        ignore_hazards: bool,
        split_pivot_available: bool,
    },
    /// Deterministic CW-first forward push for `CursedSelf` control (no screen chirality!).
    CursedMarch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AfterSoloMove {
    PlayCard,
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    FinishPower {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    SecondExplorerMove {
        actor: SoloActor,
        steps: u8,
        then_play_card: bool,
    },
    EndTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoloDefeatReason {
    DeckExhausted,
    ClockExpired,
    OutOfLives,
    OutOfTorches,
    OutOfEscapes,
    OutOfAllowance,
    OverpaymentPoison,
    TabooStrike,
    HunterCapture,
    RivalBeatTarget,
    MazeSealed,
    StepBudgetExceeded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoloOutcome {
    Victory,
    Defeat(SoloDefeatReason),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoloPhase {
    SetupAssignTributes,
    ChooseTurnOrder,
    PlayCard {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    ResolvePower {
        power: Power,
        source_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    Move {
        actor: SoloActor,
        steps_remaining: u8,
        kind: MoveKind,
        after: AfterSoloMove,
        start_coord: HexCoord,
        hit_hazard_this_move: bool,
        entered_other_hex_this_move: bool,
    },
    ChooseSwapGoal {
        actor: SoloActor,
        after: AfterSoloMove,
    },
    ChooseLuckDiscard {
        discard_remaining: u8,
        is_greed_bonus: bool,
        greed_depth: u8,
        is_ouroboros_reward: bool,
    },
    ChooseOuroborosRewardRotate,
    ChooseCasingTheft {
        options: [CardId; 2],
    },
    ChoosePeekOrder {
        top_two: [CardId; 2],
    },
    GameOver {
        outcome: SoloOutcome,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarketTarget {
    Passenger,
    Destination,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoloAction {
    AssignTributes {
        counts: [u8; 3],
    },
    ChooseTurnOrder {
        play_first: bool,
    },
    PlayCard {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    PassSealedPlacement,
    ChoosePower {
        power: Power,
    },
    DeclinePower,
    PowerFizzle,
    StepMove {
        branch: Option<Portal>,
    },
    /// For `Command` split-move (Devil's Arithmetic): flip facing and continue remaining steps.
    SplitPivot {
        facing: Facing,
    },
    ChooseSwapGoal {
        swap: bool,
        card_id: Option<CardId>,
    },
    DiscardLuckCard {
        card_id: CardId,
    },
    ChooseCasingTheft {
        keep_index: u8,
    },
    ChoosePeekOrder {
        swap_top_two: bool,
    },
    OuroborosFreeRotate {
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    OuroborosSkipRotate,
    // ---- Power resolutions ----
    PowerCuriosity {
        facing: Facing,
    },
    PowerCharmPawn {
        target: SoloActor,
        facing: Facing,
    },
    /// For 1-hex stalker Hunters (`WallPhaseHalfPerTurn` / `LoudTriggeredOneHex`): redirects the
    /// Hunter's next 1-hex slide toward the occupied neighbor across `edge` (`CHARM: reorient other`).
    PowerCharmHunterDir {
        hunter_idx: u8,
        edge: EdgeIdx,
    },
    PowerCharmSwapTributes {
        slot_a: u8,
        slot_b: u8,
    },
    PowerCharmRotateContracts {
        delta: i8,
    },
    PowerCharmConcealPower {
        power: Power,
    },
    PowerCharmRivalBounce,
    PowerCharmFerryMove {
        target: MarketTarget,
        coord: HexCoord,
    },
    PowerCharmRotateGate {
        gate_idx: u8,
        delta: i8,
    },
    PowerCharmPeekTop2,
    PowerGusto,
    PowerCommandPawn {
        target: SoloActor,
    },
    PowerCommandSplitMove,
    PowerCommandSwapGateTaboo,
    PowerCommandSprint,
    PowerCommandRivalPlace {
        slot: u8,
        swap_others: bool,
    },
    PowerCommandFerryMove2 {
        target: MarketTarget,
        coord: HexCoord,
    },
    PowerCommandTeleportGate {
        gate_idx: u8,
        portal_edge: EdgeIdx,
    },
    PowerStealth {
        dest: TilePos,
        facing: Facing,
    },
    PowerLogic {
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    PowerBrawn {
        from: HexCoord,
        to: HexCoord,
        rotation: EdgeIdx,
    },
    PowerDeviance {
        coord_a: HexCoord,
        coord_b: HexCoord,
        rotation_a: EdgeIdx,
        rotation_b: EdgeIdx,
    },
    PowerCreativity {
        hand_card_id: CardId,
        target: HexCoord,
        rotation: EdgeIdx,
    },
    PowerKnowHow {
        coord: HexCoord,
    },
    PowerSanctuary,
    PowerLuck,
    PowerPhilosophy {
        hand_card_id: CardId,
        slot: u8,
    },
    PowerPhilosophyPermute {
        slot_a: u8,
        slot_b: u8,
    },
    PowerFaith {
        power: Power,
    },
    PowerWit {
        power: Power,
    },
    PowerGreed,
    PowerLust {
        hand_card_id: CardId,
        power: Power,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherYouState {
    pub partner: ExplorerState,
    pub goal_a: Option<CardId>,
    pub goal_b: Option<CardId>,
    pub hits_a: u8,
    pub hits_b: u8,
    pub banked_a: Vec<CardId>,
    pub banked_b: Vec<CardId>,
    pub pending_bank_a: bool,
    pub pending_bank_b: bool,
    pub lead_is_a: bool,
    pub lives: u8,
    pub partner_triggered_hex: Option<HexCoord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunterPawn {
    pub pos: ExplorerState,
    pub triggered_devour: bool,
    pub moved_last_turn: bool,
    pub idle_turns: u8,
    /// Optional Charm-steered world edge (`0..6`) overriding the Hunter's next 1-hex slide.
    pub mislead_edge: Option<EdgeIdx>,
    /// True iff this specific Hunter was moved via `Command` this turn (skips its end-of-turn move).
    pub command_moved_this_turn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowHuntState {
    pub hunters: Vec<HunterPawn>,
    pub goal: Option<CardId>,
    pub goal_hits: u8,
    pub banked_goals: Vec<CardId>,
    pub points: i16,
    pub torches: u8,
    pub wall_phase_parity: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevilsArithmeticState {
    pub contracts: [CardId; 3],
    pub tribute_counts: [u8; 3],
    pub tribute_piles: [Vec<CardId>; 3],
    pub contradiction_scores: [u8; 3],
    /// `Seek = role_offset`, `Gate = (role_offset + 1) % 3`, `Taboo = (role_offset + 2) % 3`.
    pub role_offset: u8,
    pub lives: u8,
    pub overpay_events: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoHonorState {
    pub goal: Option<CardId>,
    pub haul: Vec<CardId>,
    pub bank: Vec<CardId>,
    pub delve: u8,
    pub bank_points: u8,
    pub escapes_remaining: u8,
    pub lives: u8,
    pub cased_this_turn: bool,
    pub escaped_this_turn: bool,
    pub concealed_power: Option<Power>,
    pub busts: u32,
    pub max_haul_seen: u8,
    pub cash_out_sizes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsurpersWakeState {
    pub slots: Vec<Option<CardId>>,
    pub protected_this_turn: Vec<bool>,
    pub pending_refill: Vec<bool>,
    pub rival_slot: u8,
    pub rival_dir_right: bool,
    pub player_claimed: Vec<CardId>,
    pub rival_claimed: Vec<CardId>,
    pub hazard_debt: i16,
    pub claims_this_turn: u8,
    pub rival_frozen_this_turn: bool,
    pub rival_embargoed_this_turn: bool,
    pub rival_steals: u32,
    pub rival_denials: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FerrymanState {
    pub goal: Option<CardId>,
    pub passenger_coord: HexCoord,
    pub dest_coord: HexCoord,
    pub carrying: bool,
    pub validation_mask: u8,
    pub delivered_fares: Vec<CardId>,
    pub travel_allowance: u8,
    pub last_placed_coord: Option<HexCoord>,
    pub prev_turn_placed_coord: Option<HexCoord>,
    pub delivered_this_turn: bool,
    pub total_pickups: u32,
    pub total_validations: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OuroborosState {
    pub goal: Option<CardId>,
    pub gate_coords: [HexCoord; 3],
    pub lives: u8,
    pub circuit_complete: bool,
    pub circuit_length_cards: u8,
    pub reward_available: bool,
    pub reward_used_this_turn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchetypeState {
    OtherYou(OtherYouState),
    ShadowHunt(ShadowHuntState),
    DevilsArithmetic(DevilsArithmeticState),
    NoHonor(NoHonorState),
    UsurpersWake(UsurpersWakeState),
    Ferryman(FerrymanState),
    Ouroboros(OuroborosState),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoloTelemetry {
    pub turns: u32,
    pub total_steps: u32,
    pub total_move_phases: u32,
    pub zero_exit_move_phases: u32,
    /// Single-turn in-hex move without entering a neighbor or hitting a hazard (incl. 6/8-step transits).
    pub pure_rotary_move_phases: u32,
    /// True Engine Law #2 rotary stall: 2+ consecutive turns staying inside `start_coord` without hazard.
    pub stall_rotary_move_phases: u32,
    pub dead_ends: u32,
    pub voids: u32,
    pub scoring_entries: u32,
    pub unique_scored_coords: Vec<HexCoord>,
    pub power_offered: [u32; 16],
    pub power_picked: [u32; 16],
    pub powers_declined: u32,
    pub sanctuary_uses: u32,
    pub greed_uses: u32,
    pub luck_uses: u32,
    pub no_progress_streak: u32,
    pub max_no_progress_streak: u32,
    pub made_progress_this_turn: bool,
    pub cards_eroded: u32,
    pub tether_violations: u32,
    pub sync_blocks: u32,
    pub partner_collisions: u32,
    pub hunter_strikes: u32,
    pub hunter_devours: u32,
    pub hunter_ambushes: u32,
    pub two_power_chain_counts: Vec<(u8, u8)>,
    pub peak_board_cards: u16,
    pub min_progress_dist: i32,
    pub actions_applied: u32,
}

#[derive(Debug, Clone)]
pub struct SoloState {
    pub rng: SplitMix64,
    pub config: Arc<SoloConfig>,
    /// Always full length 120 so `labyrinth_rules::graph::step_explorer` indexing stays valid.
    pub cards: Arc<[CardDef]>,
    pub board: BoardMap,
    pub explorer: ExplorerState,
    pub hand: Vec<CardId>,
    pub draw_pile: Vec<CardId>,
    pub clock_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub crossroads_cards: Vec<CardId>,
    /// Publicly removed cards (29 Charm/Command cards in `StripDeck91`; empty otherwise).
    pub stripped_reserve: Arc<[CardId]>,
    /// Face-down unseen box cards not dealt into setup/draw/clock (MUST be pooled in determinize!).
    pub unseen_reserve: Arc<[CardId]>,
    pub known_top_deck_count: usize,
    pub known_bottom_deck_count: usize,
    pub turn: u32,
    pub turn_played_card: bool,
    pub turn_moved: bool,
    pub turn_chain_powers_mask: u16,
    pub turn_loud: bool,
    pub turn_score_gained: i16,
    /// Per-actor scored hexes this turn so Twin A scoring on hex X never blocks Twin B.
    pub turn_scored_coords: Vec<(SoloActor, HexCoord)>,
    /// Coordinate of the card most recently placed this turn (cleared on turn rollover).
    pub last_placed_coord: Option<HexCoord>,
    /// Persists across turns until Pawn exits this hex (`WakeCollapse`, fixes C5!).
    pub primary_triggered_hex: Option<HexCoord>,
    pub primary_idle_turns: u8,
    pub partner_idle_turns: u8,
    pub primary_last_idle_coord: Option<HexCoord>,
    pub partner_last_idle_coord: Option<HexCoord>,
    pub sanctuary_active_turn: Option<u32>,
    /// Global 1-turn cooldown (`sanctuary_last_turn + 1 < turn`, fixes H2!).
    pub sanctuary_last_turn: Option<u32>,
    pub phase: SoloPhase,
    pub mode: ArchetypeState,
    pub telemetry: SoloTelemetry,
}

impl SoloState {
    #[inline]
    pub fn card(&self, id: CardId) -> &CardDef {
        &self.cards[(id as usize) - 1]
    }

    #[inline]
    pub fn is_sanctuary_active(&self) -> bool {
        self.sanctuary_active_turn == Some(self.turn)
    }

    #[inline]
    pub fn is_sanctuary_on_cooldown(&self) -> bool {
        self.sanctuary_last_turn
            .is_some_and(|last| last + 1 >= self.turn)
    }

    #[inline]
    pub fn is_sanctuary_power(&self, p: Power) -> bool {
        self.config.common.defense_slot == crate::config::DefenseSlot::Sanctuary
            && p == Power::KnowHow
    }

    #[inline]
    pub fn has_actor_scored_coord_this_turn(&self, actor: SoloActor, coord: HexCoord) -> bool {
        self.turn_scored_coords.contains(&(actor, coord))
    }

    #[inline]
    pub fn has_any_scored_coord_this_turn(&self, coord: HexCoord) -> bool {
        self.turn_scored_coords.iter().any(|&(_, c)| c == coord)
    }

    #[inline]
    pub fn remaining_clock(&self) -> usize {
        match self.config.common.clock {
            crate::config::ClockCoupling::DeckAsClock { .. } => self.draw_pile.len(),
            crate::config::ClockCoupling::SeparateClock { .. } => self.clock_pile.len(),
        }
    }
}
