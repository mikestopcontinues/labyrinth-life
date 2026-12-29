pub use lablife_core::{
    AvatarAbility, AvatarRules, BoardModifyScope, BoardTopology, CardDef, CardId, ChaptersMode,
    CommandMode, ConnectivityMode, CreativityMode, DeadlockMode, DeckExhaustionMode, DeckRules,
    DefenseSlot, DevianceMode, EdgeIdx, ExplorerState, Facing, FaithMode, FreshHexMode,
    GoalSwapMode, HazardMoveMode, HazardRules, HexCoord, KnowHowAction, KnowHowMode, LuckMode,
    LuckRule, MarketMode, OverdriveMode, PlacementOverflowMode, PlayerId, PlaymatRimMode,
    PlaymatSpec, Portal, Power, PowerChainMode, PowerRules, PowerSpec, RULESET_SCHEMA_VERSION,
    RulesetConfig, RulesetError, RulesetSpec, STEPS_PER_MOVE, SanctuaryMode, ScoringRules,
    SideHustleMode, StealthScoring, TileLoop, TilePos, TileType, TurnOrderChoice, TurnOrderMode,
    TurnRules, TwoPlayerMode, VoidBehavior, VoidOnEmptyDeck, default_canonical_deck,
    resolve_deck_cards,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedCard {
    pub card_id: CardId,
    pub coord: HexCoord,
    pub rotation: EdgeIdx,
    #[serde(default)]
    pub under_stack: Option<Box<Vec<CardId>>>,
}

impl PlacedCard {
    #[inline]
    pub const fn new(card_id: CardId, coord: HexCoord, rotation: EdgeIdx) -> Self {
        Self {
            card_id,
            coord,
            rotation,
            under_stack: None,
        }
    }

    #[inline]
    pub fn under_stack_slice(&self) -> &[CardId] {
        self.under_stack.as_deref().map_or(&[], Vec::as_slice)
    }

    #[inline]
    pub fn has_under_stack(&self) -> bool {
        self.under_stack.as_deref().is_some_and(|v| !v.is_empty())
    }

    #[inline]
    pub fn push_under_front(&mut self, card_id: CardId) {
        self.under_stack
            .get_or_insert_with(|| Box::new(Vec::with_capacity(2)))
            .insert(0, card_id);
    }

    #[inline]
    pub fn pop_under_front(&mut self) -> Option<CardId> {
        let stack = self.under_stack.as_mut()?;
        if stack.is_empty() {
            return None;
        }
        let id = stack.remove(0);
        if stack.is_empty() {
            self.under_stack = None;
        }
        Some(id)
    }
}

const BOARD_GRID_MIN: i16 = -12;
const BOARD_GRID_SIZE: usize = 24;
const BOARD_GRID_CELLS: usize = BOARD_GRID_SIZE * BOARD_GRID_SIZE;
const BOARD_GRID_EMPTY: u8 = 0xFF;
const BOARD_GRID_OVERFLOW: u8 = 0xFE;

#[inline]
pub fn board_grid_slot(coord: HexCoord) -> Option<usize> {
    let q = coord.q.wrapping_sub(BOARD_GRID_MIN);
    let r = coord.r.wrapping_sub(BOARD_GRID_MIN);
    if (q as u16) < (BOARD_GRID_SIZE as u16) && (r as u16) < (BOARD_GRID_SIZE as u16) {
        Some((q as usize) * BOARD_GRID_SIZE + (r as usize))
    } else {
        None
    }
}

/// Deterministic, O(1)-lookup board storage that maintains exact ascending `(q, r)` iteration order
/// matching `BTreeMap<HexCoord, PlacedCard>` while avoiding B-tree pointer chasing and node allocations.
#[derive(Debug, Clone)]
pub struct BoardMap {
    entries: Vec<PlacedCard>,
    grid: [u8; BOARD_GRID_CELLS],
}

impl Default for BoardMap {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for BoardMap {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

impl Eq for BoardMap {}

impl BoardMap {
    #[inline]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            grid: [BOARD_GRID_EMPTY; BOARD_GRID_CELLS],
        }
    }

    #[inline]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            entries: Vec::with_capacity(cap),
            grid: [BOARD_GRID_EMPTY; BOARD_GRID_CELLS],
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    fn entry_index(&self, coord: HexCoord) -> Option<usize> {
        if let Some(slot) = board_grid_slot(coord) {
            let idx = self.grid[slot];
            if idx == BOARD_GRID_EMPTY {
                return None;
            }
            if idx < BOARD_GRID_OVERFLOW {
                return Some(idx as usize);
            }
        }
        self.entries.binary_search_by_key(&coord, |e| e.coord).ok()
    }

    #[inline]
    pub fn contains_key(&self, coord: &HexCoord) -> bool {
        self.entry_index(*coord).is_some()
    }

    #[inline]
    pub fn get(&self, coord: &HexCoord) -> Option<&PlacedCard> {
        self.entry_index(*coord).map(|i| &self.entries[i])
    }

    #[inline]
    pub fn get_mut(&mut self, coord: &HexCoord) -> Option<&mut PlacedCard> {
        self.entry_index(*coord).map(|i| &mut self.entries[i])
    }

    #[inline]
    fn refresh_grid_from(&mut self, start: usize) {
        for i in start..self.entries.len() {
            if let Some(slot) = board_grid_slot(self.entries[i].coord) {
                self.grid[slot] = if i < (BOARD_GRID_OVERFLOW as usize) {
                    i as u8
                } else {
                    BOARD_GRID_OVERFLOW
                };
            }
        }
    }

    pub fn insert(&mut self, coord: HexCoord, mut card: PlacedCard) -> Option<PlacedCard> {
        card.coord = coord;
        if let Some(idx) = self.entry_index(coord) {
            return Some(std::mem::replace(&mut self.entries[idx], card));
        }
        let pos = match self.entries.binary_search_by_key(&coord, |e| e.coord) {
            Ok(i) => return Some(std::mem::replace(&mut self.entries[i], card)),
            Err(p) => p,
        };
        self.entries.insert(pos, card);
        self.refresh_grid_from(pos);
        None
    }

    pub fn remove(&mut self, coord: &HexCoord) -> Option<PlacedCard> {
        let pos = self.entry_index(*coord)?;
        let removed = self.entries.remove(pos);
        if let Some(slot) = board_grid_slot(removed.coord) {
            self.grid[slot] = BOARD_GRID_EMPTY;
        }
        self.refresh_grid_from(pos);
        Some(removed)
    }

    pub fn clear(&mut self) {
        for e in &self.entries {
            if let Some(slot) = board_grid_slot(e.coord) {
                self.grid[slot] = BOARD_GRID_EMPTY;
            }
        }
        self.entries.clear();
    }

    #[inline]
    pub fn copy_from(&mut self, source: &Self) {
        self.entries.clone_from(&source.entries);
        self.grid = source.grid;
    }

    #[inline]
    pub fn keys(&self) -> impl Iterator<Item = &HexCoord> {
        self.entries.iter().map(|e| &e.coord)
    }

    #[inline]
    pub fn values(&self) -> std::slice::Iter<'_, PlacedCard> {
        self.entries.iter()
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&HexCoord, &PlacedCard)> {
        self.entries.iter().map(|e| (&e.coord, e))
    }
}

impl<'a> IntoIterator for &'a BoardMap {
    type Item = (&'a HexCoord, &'a PlacedCard);
    type IntoIter = std::iter::Map<
        std::slice::Iter<'a, PlacedCard>,
        fn(&'a PlacedCard) -> (&'a HexCoord, &'a PlacedCard),
    >;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        fn pair(p: &PlacedCard) -> (&HexCoord, &PlacedCard) {
            (&p.coord, p)
        }
        self.entries.iter().map(pair)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub score: i16,
    pub goal_card_id: Option<CardId>,
    pub hand: Vec<CardId>,
    pub explorer: Option<ExplorerState>,
    pub last_score_change_turn: u32,
    pub avatar_ability: AvatarAbility,
    pub avatar_charges: u8,
    pub ward_until_turn: u32,
    pub sabotage_immune_until_turn: u32,
    pub perimeter_shield_coord: Option<HexCoord>,
    pub perimeter_shield_until_turn: u32,
    pub perimeter_protects_inhabitants: bool,
    #[serde(default)]
    pub chapters_completed: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PowerSourceKey {
    Played(CardId),
    Faith(CardId),
    Wit(HexCoord),
    Lust(CardId),
    Luck(CardId),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LuckChainState {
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
pub enum ExhaustionResume {
    EndTurn,
    AfterPlayMove,
    GreedFirstDraw {
        greed_depth: u8,
    },
    GreedBonus {
        greed_depth: u8,
    },
    VoidGoal {
        player_id: PlayerId,
        mv: ActiveMoveContext,
    },
    LuckDraw {
        remaining: u8,
        is_greed_bonus: bool,
    },
    PhilosophyDraw {
        is_greed_bonus: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExhaustionChoice {
    SuddenDeath,
    Armageddon,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GoalSwapSource {
    Crossroads,
    Drawn(Vec<CardId>),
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
        source: GoalSwapSource,
        mv: ActiveMoveContext,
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
        luck_chain: Option<Box<LuckChainState>>,
    },
    ResolvePower {
        pending: PendingPowerContext,
        is_greed_bonus: bool,
    },
    DraftMarket {
        resume: ExhaustionResume,
    },
    TrimHand {
        max_hand: u8,
        resume: ExhaustionResume,
    },
    DrawExhausted {
        decider_player_id: PlayerId,
        resume: ExhaustionResume,
    },
    GameOver {
        winner_ids: Vec<PlayerId>,
        reason: GameOverReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameOverReason {
    TargetReached,
    SuddenDeathEnded,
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
    UseAvatarAbility,
    StepMove {
        branch: Option<Portal>,
    },
    PauseMoveToPlay,
    ChooseVoidGoal {
        swap_goal: bool,
    },
    SelectSwappedGoal {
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
        facing: Facing,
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
    PowerCreativityMarket {
        hand_card_id: CardId,
        market_card_id: CardId,
    },
    PowerKnowHow {
        coord: HexCoord,
    },
    PowerSanctuary {
        protect_perimeter: bool,
    },
    PowerLuck,
    PowerPhilosophy {
        new_goal_card_id: CardId,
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
    DiscardHandCard {
        card_id: CardId,
    },
    DraftMarketCard {
        card_id: Option<CardId>,
    },
    ChooseExhaustion {
        mode: ExhaustionChoice,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GameTelemetry {
    pub dead_ends: u32,
    pub voids: u32,
    pub reshuffles: u32,
    pub armageddons: u32,
    pub sudden_death_triggered: bool,
    pub deadlock_tie: bool,
    pub total_powers: u32,
    pub sabotage_powers: u32,
    pub avatar_abilities_used: u32,
    pub sanctuary_self_uses: u32,
    pub sanctuary_perimeter_uses: u32,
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
    pub mid_stride_pauses: u32,
    pub mid_stride_pause_step0: u32,
    pub mid_stride_pause_mid: u32,
    pub mid_stride_pause_last: u32,
    pub market_drafts: u32,
    pub market_blind_draws: u32,
    pub market_conveyor_flushes: u32,
    pub creativity_market_swaps: u32,
    pub faith_table_fallbacks: u32,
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
    pub ruleset: Arc<RulesetConfig>,
    pub target_points: i16,
    /// Indexed by `card_id - 1` (`0..cards.len()`). Shared via `Arc` so cloning `GameState` in MCTS is O(1) for deck.
    pub cards: Arc<[CardDef]>,
    /// Precomputed power counts across `cards` (immutable per game; avoids O(|cards|) recount on every MCTS leaf).
    pub deck_power_counts: [u16; 16],
    pub draw_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub board: BoardMap,
    pub players: Vec<PlayerState>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub sudden_death: bool,
    pub turn_moved: bool,
    pub turn_played_card: bool,
    pub turn_used_avatar: bool,
    pub pending_hand_trim: bool,
    pub bonus_move_steps: u8,
    pub turn_start_score: i16,
    pub turn_raw_score_delta: i16,
    pub turn_scored_positive: bool,
    pub move_start_had_safe_path: bool,
    pub move_start_had_safe_neg_path: bool,
    pub turn_scored_coords: Vec<(PlayerId, HexCoord)>,
    pub crossroads_cards: Vec<CardId>,
    pub market_cards: Vec<CardId>,
    pub market_blind_streak: u8,
    pub pending_chapter_pivots: u8,
    pub is_twin_explorers: bool,
    pub final_round_triggered: bool,
    pub side_hustle_followup: Option<(CardId, Power, u16)>,
    pub paused_move: Option<ActiveMoveContext>,
    pub deferred_greed_depth: Option<u8>,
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
    pub fn card(&self, id: CardId) -> &CardDef {
        &self.cards[(id as usize) - 1]
    }

    #[inline]
    pub fn max_hand_size(&self) -> u8 {
        self.ruleset.initial_hand_size.saturating_sub(2).max(3)
    }

    #[inline]
    pub fn is_overdrive_active(&self) -> bool {
        self.ruleset.overdrive_mode != OverdriveMode::None && self.telemetry.reshuffles > 0
    }

    #[inline]
    pub fn effective_match_points(&self) -> i16 {
        if self.is_overdrive_active()
            && self.ruleset.overdrive_mode == OverdriveMode::BonusMatchPoint
        {
            self.ruleset.match_points.saturating_add(1)
        } else {
            self.ruleset.match_points
        }
    }

    #[inline]
    pub fn effective_target_points(&self) -> i16 {
        if self.is_overdrive_active()
            && self.ruleset.overdrive_mode == OverdriveMode::LowerTargetByTwo
        {
            self.target_points.saturating_sub(2).max(1)
        } else {
            self.target_points
        }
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
