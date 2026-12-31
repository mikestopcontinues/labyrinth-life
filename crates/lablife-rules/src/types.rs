pub use crate::board_map::{
    BOARD_GRID_CELLS, BOARD_GRID_MIN, BOARD_GRID_SIZE, BoardMap, PlacedCard, board_grid_slot,
};
pub use crate::hex::{PlaymatRimMode, PlaymatSpec};
pub use lablife_core::{
    ALLOW_NEGATIVE_SCORES, BoardTopology, CardDef, CardId, ChaptersMode, CharmMode, CommandMode,
    DEAD_END_PENALTY, DefenseSlot, EdgeIdx, ExplorerState, Facing, FreshHexMode, GoalSwapMode,
    HazardMoveMode, HexCoord, INITIAL_HAND_SIZE, LuckMode, MATCH_POINTS, MISMATCH_POINTS,
    PhilosophyMode, PlayerId, Portal, Power, RULESET_SCHEMA_VERSION, RulesetError, RulesetSpec,
    STEPS_PER_MOVE, SanctuaryScope, SideHustleMode, StealthMode, TileLoop, TilePos, TileType,
    TurnOrderChoice, VOID_PENALTY, default_canonical_deck, resolve_deck_cards,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub score: i16,
    pub goal_card_id: Option<CardId>,
    pub hand: Vec<CardId>,
    /// Per-card visibility bitmask (`1u8 << viewer_id`) aligned 1:1 with `hand`.
    /// Owners always implicitly know their own hand; bits track which *other* players have seen
    /// each card (via `Charm` peek/swap or public card transitions like `Creativity`/`KeepGoalHand`).
    #[serde(default)]
    pub hand_known_by: Vec<u8>,
    pub explorer: Option<ExplorerState>,
    pub last_score_change_turn: u32,
    pub sabotage_immune_until_turn: u32,
    pub perimeter_shield_coord: Option<HexCoord>,
    pub perimeter_shield_until_turn: u32,
    #[serde(default)]
    pub shielded_card_id: Option<CardId>,
    #[serde(default)]
    pub card_shield_until_turn: u32,
    #[serde(default)]
    pub chapters_completed: u8,
}

impl PlayerState {
    #[inline]
    pub fn push_hand_card(&mut self, card_id: CardId, known_by_mask: u8) {
        self.hand.push(card_id);
        self.hand_known_by.push(known_by_mask);
    }

    #[inline]
    pub fn remove_hand_card_at(&mut self, pos: usize) -> (CardId, u8) {
        let cid = self.hand.remove(pos);
        let mask = self.hand_known_by.remove(pos);
        (cid, mask)
    }

    #[inline]
    pub fn remove_hand_card(&mut self, card_id: CardId) -> Option<u8> {
        let pos = self.hand.iter().position(|&c| c == card_id)?;
        Some(self.remove_hand_card_at(pos).1)
    }

    #[inline]
    pub fn reveal_hand_to(&mut self, viewer_id: PlayerId) {
        let bit = 1u8 << viewer_id;
        for m in &mut self.hand_known_by {
            *m |= bit;
        }
    }

    #[inline]
    pub fn clear_hand(&mut self) -> Vec<CardId> {
        self.hand_known_by.clear();
        std::mem::take(&mut self.hand)
    }

    #[inline]
    #[must_use]
    pub fn card_known_by(&self, pos: usize, viewer_id: PlayerId) -> bool {
        viewer_id == self.id
            || self
                .hand_known_by
                .get(pos)
                .is_some_and(|&m| (m & (1u8 << viewer_id)) != 0)
    }

    #[inline]
    #[must_use]
    pub fn known_mask_at(&self, pos: usize) -> u8 {
        self.hand_known_by.get(pos).copied().unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PowerSourceKey {
    Played(CardId),
    Faith(CardId),
    Wit(HexCoord),
    Lust(CardId),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SideHustleChainState {
    pub chain_sources: Vec<PowerSourceKey>,
    pub chain_powers_mask: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AfterMove {
    PlayCard,
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    FinishPower {
        is_greed_bonus: bool,
    },
    EndTurn,
    ChapterPivotEndTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActiveMoveContext {
    pub target_player_id: PlayerId,
    pub controller_player_id: PlayerId,
    pub steps_remaining: u8,
    pub after_move: AfterMove,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PendingPowerContext {
    pub power: Power,
    pub source_key: PowerSourceKey,
    pub chain_sources: Vec<PowerSourceKey>,
    pub chain_powers_mask: u16,
    pub greed_depth: u8,
}

impl PendingPowerContext {
    /// Builds the child power context produced by chaining from `self` into `(source_key, power)`.
    #[must_use]
    pub fn chain_child(&self, source_key: PowerSourceKey, power: Power) -> Self {
        let mut chain_sources = Vec::with_capacity(self.chain_sources.len() + 1);
        chain_sources.extend_from_slice(&self.chain_sources);
        chain_sources.push(source_key);
        Self {
            power,
            source_key,
            chain_sources,
            chain_powers_mask: self.chain_powers_mask | power.bit(),
            greed_depth: self.greed_depth,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnResume {
    EndTurn,
    AfterPlayMove,
    GreedFirstDraw { greed_depth: u8 },
    GreedBonus { greed_depth: u8 },
    LuckDraw { remaining: u8, is_greed_bonus: bool },
    PhilosophyDraw { is_greed_bonus: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GoalSwapResume {
    VoidMove { mv: ActiveMoveContext },
    ChapterPivot,
    Philosophy { is_greed_bonus: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GoalPickResume {
    VoidMove { mv: ActiveMoveContext },
    Philosophy { is_greed_bonus: bool },
}

/// Mutually exclusive non-self target for `PowerSanctuary` (prevents illegal `perimeter + card`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SanctuaryTarget {
    None,
    Perimeter,
    Card(CardId),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamePhase {
    SetupGoal {
        player_index: PlayerId,
    },
    SetupPlace {
        player_index: PlayerId,
    },
    SetupExplorer {
        player_index: PlayerId,
    },
    ChooseTurnOrder,
    Move(ActiveMoveContext),
    ChooseVoidGoal {
        player_id: PlayerId,
        mv: ActiveMoveContext,
    },
    SelectSwappedGoal {
        player_id: PlayerId,
        candidates: Vec<CardId>,
        resume: GoalSwapResume,
    },
    PickGoalFromHand {
        player_id: PlayerId,
        disallow_card_id: Option<CardId>,
        resume: GoalPickResume,
    },
    PlayCard {
        is_greed_bonus: bool,
        greed_depth: u8,
    },
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
        #[serde(default)]
        side_hustle_chain: Option<Box<SideHustleChainState>>,
    },
    ResolvePower {
        pending: PendingPowerContext,
        is_greed_bonus: bool,
    },
    CharmSwap {
        target_player_id: PlayerId,
        is_greed_bonus: bool,
    },
    TrimHand {
        max_hand: u8,
        resume: TurnResume,
    },
    GameOver {
        winner_ids: Vec<PlayerId>,
        reason: GameOverReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameOverReason {
    TargetReached,
    DrawExhausted,
    DeadlockTie,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameAction {
    SetupGoal {
        card_id: CardId,
    },
    SetupPlace {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    SetupExplorer {
        pos: TilePos,
        facing: Facing,
    },
    ChooseTurnOrder {
        order: TurnOrderChoice,
    },
    StepMove {
        branch: Option<Portal>,
    },
    ChooseVoidGoal {
        swap_goal: bool,
    },
    SelectSwappedGoal {
        card_id: CardId,
    },
    PickGoalFromHand {
        card_id: CardId,
    },
    PlayCard {
        card_id: CardId,
        coord: HexCoord,
        rotation: EdgeIdx,
    },
    GreedReinventGoal {
        card_id: CardId,
    },
    ChoosePower {
        power: Power,
    },
    DeclinePower,
    PowerFizzle,
    PowerCuriosity {
        facing: Facing,
    },
    PowerCharm {
        target_player_id: PlayerId,
        facing: Option<Facing>,
    },
    CharmSwapCards {
        own_card_id: Option<CardId>,
        target_card_id: Option<CardId>,
    },
    PowerGusto,
    PowerCommand {
        target_player_id: PlayerId,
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
    PowerSanctuary {
        protect_self: bool,
        target: SanctuaryTarget,
    },
    PowerLuck,
    PowerPhilosophy,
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
    DiscardHandCard {
        card_id: CardId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GameTelemetry {
    pub dead_ends: u32,
    pub voids: u32,
    pub reshuffles: u32,
    pub deadlock_tie: bool,
    pub total_powers: u32,
    pub sabotage_powers: u32,
    pub sanctuary_self_uses: u32,
    pub sanctuary_perimeter_uses: u32,
    pub sanctuary_card_uses: u32,
    pub charm_peeks: u32,
    pub charm_swaps: u32,
    pub void_goal_swaps: u32,
    pub void_goal_keeps: u32,
    pub max_board_cards: u16,
    pub steps_taken: u32,
    pub power_usage: [u32; 16],
    pub power_fizzles: [u32; 16],
    pub power_offered: [u32; 16],
    pub power_chosen: [u32; 16],
    pub hand_turns_held: [u32; 16],
    pub hand_cards_played: [u32; 16],
    pub total_move_turns: u32,
    pub voluntary_voids_live_goal: u32,
    pub dead_end_dodges: u32,
    pub total_player_turns: u32,
    pub endowment_loss_turns: u32,
    pub unclamped_punished_turns: u32,
    pub command_damage_pts: u32,
    pub self_move_gain_pts: u32,
    pub scoring_turns: u32,
    pub powers_declined: u32,
    pub same_turn_rescore_blocked: u32,
    pub greed_reinventions: u32,
    pub chapter_pivots: u32,
    pub side_hustle_triggers: u32,
    pub chapter_pivot_match_sum: u32,
    pub chapter_pivot_match_sq_sum: u32,
    pub chapter_pivot_delta_abs_sum: u32,
    pub leader_sabotage_uses: u32,
    pub non_leader_sabotage_uses: u32,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct GameState {
    pub rng_state: u32,
    pub ruleset: Arc<RulesetSpec>,
    pub target_points: i16,
    /// Indexed by `card_id - 1` (`0..cards.len()`). Shared via `Arc` so cloning `GameState` in MCTS is O(1) for deck.
    pub cards: Arc<[CardDef]>,
    /// Precomputed power counts across `cards` (immutable per game).
    pub deck_power_counts: [u16; 16],
    pub draw_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub board: BoardMap,
    pub players: Vec<PlayerState>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub turn_moved: bool,
    pub turn_played_card: bool,
    pub pending_hand_trim: bool,
    pub bonus_move_steps: u8,
    pub turn_start_score: i16,
    pub turn_raw_score_delta: i16,
    pub turn_scored_positive: bool,
    pub move_start_had_safe_path: bool,
    pub move_start_had_safe_neg_path: bool,
    pub turn_scored_coords: Vec<(PlayerId, HexCoord)>,
    pub pending_chapter_pivots: u8,
    pub side_hustle_followup: Option<(CardId, Power, u16)>,
    pub phase: GamePhase,
    pub telemetry: GameTelemetry,
}

impl GameState {
    /// Precomputes the number of cards in `cards` bearing each of the 16 powers.
    #[must_use]
    pub fn compute_deck_power_counts(cards: &[CardDef]) -> [u16; 16] {
        let mut counts = [0u16; 16];
        for c in cards {
            counts[c.powers[0].index()] += 1;
            counts[c.powers[1].index()] += 1;
        }
        counts
    }

    #[inline]
    #[must_use]
    pub fn card(&self, id: CardId) -> &CardDef {
        &self.cards[(id as usize) - 1]
    }

    #[inline]
    #[must_use]
    pub const fn max_hand_size(&self) -> u8 {
        if INITIAL_HAND_SIZE > 5 {
            INITIAL_HAND_SIZE - 2
        } else {
            3
        }
    }

    #[inline]
    #[must_use]
    pub const fn effective_match_points(&self) -> i16 {
        MATCH_POINTS
    }

    #[inline]
    #[must_use]
    pub const fn effective_target_points(&self) -> i16 {
        self.target_points
    }

    #[inline]
    #[must_use]
    pub fn effective_playmat_spec(&self) -> Option<PlaymatSpec> {
        self.ruleset
            .effective_playmat_radius()
            .map(|radius| PlaymatSpec {
                radius,
                rim_mode: PlaymatRimMode::Full18Loops,
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    GameOver,
    InvalidConfig(String),
    InvalidPhase(&'static str),
    InvalidAction(&'static str),
    IllegalPlacement(&'static str),
    IllegalTarget(&'static str),
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GameOver => f.write_str("Game is already over."),
            Self::InvalidConfig(m) => f.write_str(m),
            Self::InvalidPhase(m)
            | Self::InvalidAction(m)
            | Self::IllegalPlacement(m)
            | Self::IllegalTarget(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for EngineError {}
