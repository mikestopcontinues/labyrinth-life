pub use labyrinth_deck::{CardId, EdgeIdx, Portal, TileLoop, TileType};
use labyrinth_deck::{
    generate_deck, DeckGenerationConfig, DeckSpec, GeneratedDeck, RoleCandidate,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub type PlayerId = u8; // 0..=5

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerSpec {
    pub id: &'static str,
    pub blurb: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Power {
    Deviance = 0,
    Charm = 1,
    Philosophy = 2,
    Brawn = 3,
    Logic = 4,
    Creativity = 5,
    Wit = 6,
    Greed = 7,
    Luck = 8,
    Gusto = 9,
    KnowHow = 10,
    Command = 11,
    Stealth = 12,
    Faith = 13,
    Curiosity = 14,
    Lust = 15,
}

impl Power {
    pub const ALL: [Power; 16] = [
        Power::Deviance,
        Power::Charm,
        Power::Philosophy,
        Power::Brawn,
        Power::Logic,
        Power::Creativity,
        Power::Wit,
        Power::Greed,
        Power::Luck,
        Power::Gusto,
        Power::KnowHow,
        Power::Command,
        Power::Stealth,
        Power::Faith,
        Power::Curiosity,
        Power::Lust,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    #[inline]
    pub const fn is_sabotage(self) -> bool {
        matches!(
            self,
            Power::Charm
                | Power::Command
                | Power::Logic
                | Power::Brawn
                | Power::KnowHow
                | Power::Creativity
                | Power::Deviance
        )
    }
}


impl Power {
    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Power::Deviance => "deviance",
            Power::Charm => "charm",
            Power::Philosophy => "philosophy",
            Power::Brawn => "brawn",
            Power::Logic => "logic",
            Power::Creativity => "creativity",
            Power::Wit => "wit",
            Power::Greed => "greed",
            Power::Luck => "luck",
            Power::Gusto => "gusto",
            Power::KnowHow => "know-how",
            Power::Command => "command",
            Power::Stealth => "stealth",
            Power::Faith => "faith",
            Power::Curiosity => "curiosity",
            Power::Lust => "lust",
        }
    }

    pub fn from_id(id: &str) -> Option<Power> {
        match id {
            "deviance" => Some(Power::Deviance),
            "charm" => Some(Power::Charm),
            "philosophy" => Some(Power::Philosophy),
            "brawn" => Some(Power::Brawn),
            "logic" => Some(Power::Logic),
            "creativity" => Some(Power::Creativity),
            "wit" => Some(Power::Wit),
            "greed" => Some(Power::Greed),
            "luck" => Some(Power::Luck),
            "gusto" => Some(Power::Gusto),
            "know-how" => Some(Power::KnowHow),
            "command" => Some(Power::Command),
            "stealth" => Some(Power::Stealth),
            "faith" => Some(Power::Faith),
            "curiosity" => Some(Power::Curiosity),
            "lust" => Some(Power::Lust),
            _ => None,
        }
    }

    #[inline]
    pub const fn blurb(self) -> &'static str {
        match self {
            Power::Deviance => "swap cards",
            Power::Charm => "reorient other",
            Power::Philosophy => "choose goal",
            Power::Brawn => "move card",
            Power::Logic => "rotate card",
            Power::Creativity => "replace card",
            Power::Wit => "use maze power",
            Power::Greed => "play again",
            Power::Luck => "replace hand",
            Power::Gusto => "move again",
            Power::KnowHow => "remove card",
            Power::Command => "move other",
            Power::Stealth => "take shortcut",
            Power::Faith => "use goal power",
            Power::Curiosity => "reorient self",
            Power::Lust => "use hand power",
        }
    }

    #[inline]
    pub const fn description(self) -> &'static str {
        match self {
            Power::Deviance => "Swap the position of two uninhabited maze cards (and optionally rotate one or both of them).",
            Power::Charm => "Reorient target player's explorer.",
            Power::Philosophy => "Discard your current goal, select a new goal from your hand, then draw a card.",
            Power::Brawn => "Move (and optionally rotate) one uninhabited maze card.",
            Power::Logic => "Rotate one uninhabited maze card.",
            Power::Creativity => "Exchange one card in your hand with one uninhabited maze card.",
            Power::Wit => "Use either of the powers of the maze card your explorer inhabits.",
            Power::Greed => "Finish your turn by drawing a card, then draw another card and play a card.",
            Power::Luck => "Discard your hand and draw three new cards.",
            Power::Gusto => "Move your explorer forward 5 tiles.",
            Power::KnowHow => "Discard one uninhabited maze card.",
            Power::Command => "Move target player's explorer forward 5 tiles.",
            Power::Stealth => "Take a shortcut through any length unmarked space adjacent to your tile. Score as normal, stop at first path tile.",
            Power::Faith => "Use either of your goal card's powers.",
            Power::Curiosity => "Reorient your explorer.",
            Power::Lust => "Use any power from a card in your hand.",
        }
    }

    #[inline]
    pub const fn spec(self) -> PowerSpec {
        PowerSpec {
            id: self.id(),
            blurb: self.blurb(),
            description: self.description(),
        }
    }

    pub fn all_specs() -> Vec<PowerSpec> {
        Power::ALL.iter().map(|p| p.spec()).collect()
    }
}

/// Resolve a generic `GeneratedDeck` from `labyrinth-deck` into playable rules-engine `CardDef`s.
/// Fails fast if any card references a power ID not implemented by `labyrinth-rules`.
pub fn resolve_deck_cards(deck: &GeneratedDeck) -> Result<Arc<[CardDef]>, String> {
    let mut out = Vec::with_capacity(deck.cards.len());
    for (idx, c) in deck.cards.iter().enumerate() {
        let expected_id = (idx + 1) as CardId;
        if c.id != expected_id {
            return Err(format!(
                "Deck card ids must be contiguous 1..=N; expected {expected_id}, got {}",
                c.id
            ));
        }
        let p0 = Power::from_id(&c.powers[0])
            .ok_or_else(|| format!("Unknown power ID '{}' on card {}", c.powers[0], c.id))?;
        let p1 = Power::from_id(&c.powers[1])
            .ok_or_else(|| format!("Unknown power ID '{}' on card {}", c.powers[1], c.id))?;
        out.push(CardDef {
            id: c.id,
            powers: [p0, p1],
            tiles: c.tiles,
        });
    }
    Ok(Arc::from(out))
}

/// Generates a default 16-power canonical playable deck for headless Rust simulations and training.
pub fn default_canonical_deck(
    seed: &str,
    config: DeckGenerationConfig,
) -> Result<(Arc<[CardDef]>, f64), String> {
    let powers: Vec<String> = Power::ALL.iter().map(|p| p.id().to_string()).collect();
    let mut role_pool = Vec::with_capacity(120);
    for i in 0..powers.len() {
        for j in (i + 1)..powers.len() {
            role_pool.push(RoleCandidate {
                id: format!("canon-{i}-{j}"),
                powers: [powers[i].clone(), powers[j].clone()],
                name: format!("{}/{}", powers[i], powers[j]),
                canon: true,
            });
        }
    }
    let deck = generate_deck(&DeckSpec {
        seed: seed.to_string(),
        powers,
        role_pool,
        config,
    })?;
    let delta = deck.power_value_delta;
    let cards = resolve_deck_cards(&deck)?;
    Ok((cards, delta))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Facing {
    In = 0,
    Out = 1,
}

impl Facing {
    #[inline]
    #[must_use]
    pub const fn flip(self) -> Facing {
        match self {
            Facing::In => Facing::Out,
            Facing::Out => Facing::In,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HexCoord {
    pub q: i16,
    pub r: i16,
}

impl HexCoord {
    pub const ORIGIN: HexCoord = HexCoord { q: 0, r: 0 };

    #[inline]
    pub const fn new(q: i16, r: i16) -> Self {
        Self { q, r }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TilePos {
    pub coord: HexCoord,
    pub world_edge: EdgeIdx,
    pub portal: Portal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ExplorerState {
    pub pos: TilePos,
    pub facing: Facing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDef {
    pub id: CardId,
    pub powers: [Power; 2],
    pub tiles: TileLoop,
}

impl CardDef {
    #[inline]
    pub const fn has_power(&self, p: Power) -> bool {
        self.powers[0] as u8 == p as u8 || self.powers[1] as u8 == p as u8
    }

    #[inline]
    pub const fn power_mask(&self) -> u16 {
        self.powers[0].bit() | self.powers[1].bit()
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum AvatarAbility {
    QuickStep = 0,
    FreeReorient = 1,
    CycleHand = 2,
    Ward = 3,
}

impl AvatarAbility {
    pub const ALL: [AvatarAbility; 4] = [
        AvatarAbility::QuickStep,
        AvatarAbility::FreeReorient,
        AvatarAbility::CycleHand,
        AvatarAbility::Ward,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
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

/// Canonical movement budget (always 5 steps for both normal movement and Gusto).
pub const STEPS_PER_MOVE: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TurnOrderMode {
    MoveThenPlay,
    PlayThenMove,
    ChoicePerTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TurnOrderChoice {
    MoveFirst,
    PlayFirst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BoardModifyScope {
    AnyBoard,
    AdjacentToAnyPlayer,
    AdjacentToSelf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectivityMode {
    TouchedOnly,
    AllCards,
    SingleComponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerChainMode {
    NoRepeatSource,
    NoRepeatPower,
    MaxDepth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StealthScoring {
    AllEntered,
    DestinationOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeckExhaustionMode {
    ReshuffleThenSuddenDeath,
    ReshuffleDiscard,
    NoReshuffleDraw,
    SuddenDeathOnly,
    ArmageddonOnly,
    SuddenDeathOrArmageddon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VoidOnEmptyDeck {
    KeepGoal,
    DrawDiscard,
    NoGoal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeadlockMode {
    DrawTie,
    FallbackPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlacementOverflowMode {
    ReplaceToDiscard,
    Stack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaymatRimMode {
    Full18Loops,
    Half9Loops,
    SixLoops,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverdriveMode {
    None,
    BonusMatchPoint,
    LowerTargetByTwo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DevianceMode {
    SwapCards,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SanctuaryMode {
    SelfOrPerimeter,
    SelfAndPerimeter,
    PerimeterAndInhabitants,
    SelfOnly,
    PerimeterOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KnowHowMode {
    RemoveOnly,
    RemoveAndDraw,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LuckMode {
    DiscardAndDraw,
    Draw2Keep3,
    Draw3Keep3,
    TopDeckPower,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandMode {
    Canonical,
    PositionalOnly,
    HijackScore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VoidBehavior {
    ReplaceGoal,
    KeepGoal,
    OptionalSwap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HazardMoveMode {
    StopOnHazard,
    Ricochet,
    RicochetWallsStopVoid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FreshHexMode {
    #[default]
    Off,
    OncePerTurn,
    ExcludeTurnStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GoalSwapMode {
    #[default]
    BlindTop,
    Draw2Pick1,
    Crossroads3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaymatSpec {
    pub radius: i16,
    pub rim_mode: PlaymatRimMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChaptersMode {
    #[default]
    Off,
    /// One midpoint Goal pivot ("Midlife Crisis") at `ceil(target / 2)` (e.g. 12/10/9/8/8 on 24/20/18/16/15).
    Midlife50,
    /// One late Goal pivot at `round(2 * target / 3)` (e.g. 16/13/12/11/10 on 24/20/18/16/15).
    LateTwist66,
    /// Two symmetric Goal pivots ("Three-Act Life") at `round(target / 3)` and `round(2 * target / 3)` (e.g. 8,16 / 7,13 / 6,12 / 5,11 / 5,10).
    ThreeAct33_66,
}

impl ChaptersMode {
    /// Returns ascending milestone thresholds (`< target_points`) and their count (`0`, `1`, or `2`).
    #[must_use]
    pub fn thresholds(self, target_points: i16) -> ([i16; 2], u8) {
        if target_points <= 2 {
            return ([0, 0], 0);
        }
        match self {
            Self::Off => ([0, 0], 0),
            Self::Midlife50 => {
                let t = (target_points + 1) / 2;
                if t > 0 && t < target_points {
                    ([t, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
            Self::LateTwist66 => {
                let t = (target_points * 2 + 1) / 3;
                if t > 0 && t < target_points {
                    ([t, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
            Self::ThreeAct33_66 => {
                let t1 = (target_points + 1) / 3;
                let t2 = (target_points * 2 + 1) / 3;
                if t1 > 0 && t2 > t1 && t2 < target_points {
                    ([t1, t2], 2)
                } else if t1 > 0 && t1 < target_points {
                    ([t1, 0], 1)
                } else {
                    ([0, 0], 0)
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SideHustleMode {
    #[default]
    Off,
    /// Choosing `Luck` on a played card also lets you optionally trigger that card's other power.
    LuckOnly,
    /// Choosing `KnowHow` on a played card also lets you optionally trigger that card's other power.
    KnowHowOnly,
    /// Choosing `Greed` on a played card also lets you optionally trigger that card's other power after the bonus play.
    GreedOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesetConfig {
    pub command_steps: u8,
    pub match_points: i16,
    pub mismatch_points: i16,
    pub dead_end_penalty: i16,
    pub void_points: i16,
    pub allow_negative_scores: bool,
    pub initial_hand_size: u8,
    pub luck_draw_count: u8,
    pub connectivity_mode: ConnectivityMode,
    pub reorient_must_flip: bool,
    pub power_chain_mode: PowerChainMode,
    pub max_chain_depth: Option<u8>,
    pub command_can_win_on_other_turn: bool,
    pub stealth_scoring: StealthScoring,
    pub stealth_allow_revisit_card: bool,
    pub deck_exhaustion_mode: DeckExhaustionMode,
    pub void_on_empty_deck: VoidOnEmptyDeck,
    pub greed_chain_limit: Option<u8>,
    pub deadlock_mode: DeadlockMode,
    pub placement_overflow_mode: PlacementOverflowMode,
    pub infinite_playmat: bool,
    pub playmat_rim_mode: PlaymatRimMode,
    pub overdrive_mode: OverdriveMode,
    pub deviance_mode: DevianceMode,
    pub know_how_mode: KnowHowMode,
    pub sanctuary_mode: SanctuaryMode,
    pub luck_mode: LuckMode,
    pub command_mode: CommandMode,
    pub void_behavior: VoidBehavior,
    pub hazard_move_mode: HazardMoveMode,
    pub board_radius_limit: Option<i16>,
    pub disabled_powers_mask: u16,
    pub turn_order_mode: TurnOrderMode,
    pub board_modify_scope: BoardModifyScope,
    pub placement_scope: BoardModifyScope,
    pub sabotage_cooldown_turns: u8,
    pub avatar_single_power_goal: bool,
    pub avatar_ability_charges: u8,
    #[serde(default)]
    pub optional_power: bool,
    #[serde(default)]
    pub fresh_hex_mode: FreshHexMode,
    #[serde(default)]
    pub goal_swap_mode: GoalSwapMode,
    /// Wave-A: `Greed` bonus play may swap a hand card directly into your Goal (ending the chain).
    #[serde(default)]
    pub greed_reinvention: bool,
    /// Wave-A: Proportional "Midlife Crisis" milestone Goal pivot(s) (`50%`, `66%`, or `33%+66%` of target, one-way ratchet).
    #[serde(default)]
    pub chapters_mode: ChaptersMode,
    /// Wave-A: Single-power Side Hustle (`LuckOnly`, `KnowHowOnly`, or `GreedOnly`) grants the card's other power as a free follow-up.
    #[serde(default)]
    pub side_hustle_mode: SideHustleMode,
    /// Wave-A: Reverse `SetupExplorer` (`N-1..=0`) + equal-turns final round with earliest-seat tiebreak.
    #[serde(default)]
    pub last_lap_finale: bool,
    /// Wave-A: Unified move loop where you may pause once at any step `0..=5` to play 1 card + power, then finish remaining steps.
    #[serde(default)]
    pub mid_stride_play: bool,
}

impl RulesetConfig {
    pub fn canonical() -> Self {
        Self {
            command_steps: 5,
            match_points: 2,
            mismatch_points: -1,
            dead_end_penalty: -1,
            void_points: 0,
            allow_negative_scores: false,
            initial_hand_size: 5,
            luck_draw_count: 3,
            connectivity_mode: ConnectivityMode::TouchedOnly,
            reorient_must_flip: true,
            power_chain_mode: PowerChainMode::NoRepeatPower,
            max_chain_depth: None,
            command_can_win_on_other_turn: true,
            stealth_scoring: StealthScoring::AllEntered,
            stealth_allow_revisit_card: true,
            deck_exhaustion_mode: DeckExhaustionMode::ReshuffleThenSuddenDeath,
            void_on_empty_deck: VoidOnEmptyDeck::KeepGoal,
            greed_chain_limit: None,
            deadlock_mode: DeadlockMode::DrawTie,
            placement_overflow_mode: PlacementOverflowMode::ReplaceToDiscard,
            infinite_playmat: false,
            playmat_rim_mode: PlaymatRimMode::Full18Loops,
            overdrive_mode: OverdriveMode::None,
            deviance_mode: DevianceMode::SwapCards,
            know_how_mode: KnowHowMode::RemoveOnly,
            sanctuary_mode: SanctuaryMode::SelfOrPerimeter,
            luck_mode: LuckMode::DiscardAndDraw,
            command_mode: CommandMode::Canonical,
            void_behavior: VoidBehavior::ReplaceGoal,
            hazard_move_mode: HazardMoveMode::StopOnHazard,
            board_radius_limit: None,
            disabled_powers_mask: 0,
            turn_order_mode: TurnOrderMode::MoveThenPlay,
            board_modify_scope: BoardModifyScope::AnyBoard,
            placement_scope: BoardModifyScope::AnyBoard,
            sabotage_cooldown_turns: 0,
            avatar_single_power_goal: false,
            avatar_ability_charges: 0,
            optional_power: false,
            fresh_hex_mode: FreshHexMode::Off,
            goal_swap_mode: GoalSwapMode::BlindTop,
            greed_reinvention: false,
            chapters_mode: ChaptersMode::Off,
            side_hustle_mode: SideHustleMode::Off,
            last_lap_finale: false,
            mid_stride_play: false,
        }
    }

    pub fn infinite_playmat() -> Self {
        let mut r = Self::canonical();
        r.infinite_playmat = true;
        r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
        r.board_radius_limit = Some(crate::hex::INFINITE_PLAYMAT_RADIUS);
        r.placement_overflow_mode = PlacementOverflowMode::ReplaceToDiscard;
        r
    }

    #[inline]
    pub fn effective_board_radius(&self) -> Option<i16> {
        if self.infinite_playmat {
            Some(self.board_radius_limit.unwrap_or(crate::hex::INFINITE_PLAYMAT_RADIUS))
        } else {
            self.board_radius_limit
        }
    }

    #[inline]
    pub fn effective_playmat_spec(&self) -> Option<PlaymatSpec> {
        if self.infinite_playmat {
            Some(PlaymatSpec {
                radius: self.board_radius_limit.unwrap_or(crate::hex::INFINITE_PLAYMAT_RADIUS),
                rim_mode: self.playmat_rim_mode,
            })
        } else {
            None
        }
    }

    #[inline]
    pub fn effective_playmat_radius(&self) -> Option<i16> {
        self.effective_playmat_spec().map(|s| s.radius)
    }

    #[inline]
    pub fn is_power_disabled(&self, power: Power) -> bool {
        (self.disabled_powers_mask & power.bit()) != 0
    }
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
    FinishPower { is_greed_bonus: bool },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExhaustionResume {
    EndTurn,
    AfterPlayMove,
    GreedBonus { greed_depth: u8 },
    VoidGoal { player_id: PlayerId, mv: ActiveMoveContext },
    LuckDraw { remaining: u8, is_greed_bonus: bool },
    PhilosophyDraw { is_greed_bonus: bool },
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
    SetupGoal { player_index: PlayerId },
    SetupPlace { player_index: PlayerId },
    SetupExplorer { player_index: PlayerId },
    ChooseTurnOrder,
    Move(ActiveMoveContext),
    ChooseVoidGoal { player_id: PlayerId, mv: ActiveMoveContext },
    SelectSwappedGoal { player_id: PlayerId, source: GoalSwapSource, mv: ActiveMoveContext },
    PlayCard { is_greed_bonus: bool, greed_depth: u8 },
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
        #[serde(default)]
        luck_chain: Option<Box<LuckChainState>>,
    },
    ResolvePower { pending: PendingPowerContext, is_greed_bonus: bool },
    TrimHand { max_hand: u8, resume: ExhaustionResume },
    DrawExhausted { decider_player_id: PlayerId, resume: ExhaustionResume },
    GameOver { winner_ids: Vec<PlayerId>, reason: GameOverReason },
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
    SetupGoal { card_id: CardId },
    SetupPlace { card_id: CardId, coord: HexCoord, rotation: EdgeIdx },
    SetupExplorer { pos: TilePos, facing: Facing },
    ChooseTurnOrder { order: TurnOrderChoice },
    UseAvatarAbility,
    StepMove { branch: Option<Portal> },
    PauseMoveToPlay,
    ChooseVoidGoal { swap_goal: bool },
    SelectSwappedGoal { card_id: CardId },
    PlayCard { card_id: CardId, coord: HexCoord, rotation: EdgeIdx },
    GreedReinventGoal { card_id: CardId },
    ChoosePower { power: Power },
    DeclinePower,
    PowerFizzle,
    PowerCuriosity { facing: Facing },
    PowerCharm { target_player_id: PlayerId, facing: Facing },
    PowerGusto,
    PowerCommand { target_player_id: PlayerId },
    PowerStealth { dest: TilePos, facing: Facing },
    PowerLogic { coord: HexCoord, rotation: EdgeIdx },
    PowerBrawn { from: HexCoord, to: HexCoord, rotation: EdgeIdx },
    PowerDeviance { coord_a: HexCoord, coord_b: HexCoord, rotation_a: EdgeIdx, rotation_b: EdgeIdx },
    PowerCreativity { hand_card_id: CardId, target: HexCoord, rotation: EdgeIdx },
    PowerKnowHow { coord: HexCoord },
    PowerSanctuary { protect_perimeter: bool },
    PowerLuck,
    PowerPhilosophy { new_goal_card_id: CardId },
    PowerFaith { power: Power },
    PowerWit { power: Power },
    PowerGreed,
    PowerLust { hand_card_id: CardId, power: Power },
    DiscardHandCard { card_id: CardId },
    ChooseExhaustion { mode: ExhaustionChoice },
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
}

#[derive(Debug, Clone)]
pub struct GameState {
    pub rng_state: u32,
    pub ruleset: Arc<RulesetConfig>,
    pub target_points: i16,
    /// Indexed by `card_id - 1` (`0..cards.len()`). Shared via Arc so cloning `GameState` in MCTS is O(1) for deck!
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
    pub fn is_overdrive_active(&self) -> bool {
        self.ruleset.overdrive_mode != OverdriveMode::None && self.telemetry.reshuffles > 0
    }

    #[inline]
    pub fn effective_match_points(&self) -> i16 {
        if self.is_overdrive_active() && self.ruleset.overdrive_mode == OverdriveMode::BonusMatchPoint
        {
            self.ruleset.match_points + 1
        } else {
            self.ruleset.match_points
        }
    }

    #[inline]
    pub fn effective_target_points(&self) -> i16 {
        if self.is_overdrive_active() && self.ruleset.overdrive_mode == OverdriveMode::LowerTargetByTwo
        {
            (self.target_points - 2).max(1)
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

