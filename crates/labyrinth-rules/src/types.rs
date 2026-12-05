pub use labyrinth_deck::{CardId, EdgeIdx, Portal, TileLoop, TileType};
use labyrinth_deck::{
    generate_deck, DeckGenerationConfig, DeckSpec, GeneratedDeck, RoleCandidate,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
            third_power: None,
            tiles: c.tiles,
        });
    }
    Ok(Arc::from(out))
}

/// Generates a default 16-power canonical playable deck for headless Rust simulations and training.
pub fn default_canonical_deck(seed: &str, config: DeckGenerationConfig) -> (Arc<[CardDef]>, f64) {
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
    })
    .expect("canonical 16-power deck generation must succeed");
    let delta = deck.power_value_delta;
    let cards = resolve_deck_cards(&deck).expect("canonical powers must resolve");
    (cards, delta)
}

/// Appends `triad_count` balanced 3-power Triad cards to `base` over `active_powers`.
/// - When `triad_count == active_powers.len()` (e.g. 16 Triads on 16 powers): exact 3-regular
///   Steiner-style cyclic cover `(p[i], p[i+1], p[i+4])` where every power appears exactly 3 times
///   and NO pair of powers repeats across any two Triad cards!
/// - When `3 * triad_count == active_powers.len()` (e.g. 4 Triads on 12 powers): disjoint partition
///   where every power appears exactly once!
/// - Otherwise: balanced near-even cover with 3 distinct powers per Triad card.
pub fn append_triad_cards(
    seed: &str,
    base: &[CardDef],
    active_powers: &[Power],
    triad_count: usize,
) -> Arc<[CardDef]> {
    if triad_count == 0 || active_powers.len() < 3 {
        return Arc::from(base.to_vec());
    }
    let p_len = active_powers.len();
    let (perm, rng1) =
        labyrinth_deck::shuffle_with_rng(active_powers, labyrinth_deck::hash_seed(&format!("triad-p:{seed}")));
    let base_tiles: Vec<TileLoop> = base.iter().map(|c| c.tiles).collect();
    let (shuffled_tiles, _) = labyrinth_deck::shuffle_with_rng(&base_tiles, rng1);

    let mut out = Vec::with_capacity(base.len() + triad_count);
    out.extend_from_slice(base);

    for i in 0..triad_count {
        let (a, b, c) = if triad_count == p_len && p_len >= 9 {
            (perm[i], perm[(i + 1) % p_len], perm[(i + 4) % p_len])
        } else if triad_count * 3 == p_len {
            (perm[i * 3], perm[i * 3 + 1], perm[i * 3 + 2])
        } else {
            let idx0 = (i * 3) % p_len;
            let mut idx1 = (i * 3 + 1) % p_len;
            let mut idx2 = (i * 3 + 2) % p_len;
            if idx1 == idx0 {
                idx1 = (idx0 + 1) % p_len;
            }
            if idx2 == idx0 || idx2 == idx1 {
                idx2 = (idx1 + 1) % p_len;
            }
            (perm[idx0], perm[idx1], perm[idx2])
        };
        let id = (out.len() + 1) as CardId;
        let tiles = shuffled_tiles[i % shuffled_tiles.len()];
        out.push(CardDef {
            id,
            powers: [a, b],
            third_power: Some(c),
            tiles,
        });
    }

    Arc::from(out)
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub third_power: Option<Power>,
    pub tiles: TileLoop,
}

impl CardDef {
    #[inline]
    pub const fn has_power(&self, p: Power) -> bool {
        self.powers[0] as u8 == p as u8
            || self.powers[1] as u8 == p as u8
            || match self.third_power {
                Some(p2) => p2 as u8 == p as u8,
                None => false,
            }
    }

    #[inline]
    pub const fn power_mask(&self) -> u16 {
        let base = self.powers[0].bit() | self.powers[1].bit();
        match self.third_power {
            Some(p2) => base | p2.bit(),
            None => base,
        }
    }

    #[inline]
    pub const fn is_triad(&self) -> bool {
        self.third_power.is_some()
    }

    #[inline]
    pub fn power_list(&self) -> ([Power; 3], usize) {
        match self.third_power {
            Some(p2) => ([self.powers[0], self.powers[1], p2], 3),
            None => ([self.powers[0], self.powers[1], self.powers[0]], 2),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedCard {
    pub card_id: CardId,
    pub coord: HexCoord,
    pub rotation: EdgeIdx,
    pub under_stack: Vec<CardId>,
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
}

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
pub enum CommandController {
    ActivePlayer,
    TargetPlayer,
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
    NoLoops,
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
pub enum KnowHowMode {
    RemoveOnly,
    RemoveAndDraw,
    Sanctuary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LuckMode {
    DiscardAndDraw,
    DrawKeepBest,
    DrawKeepTopDiscard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandMode {
    Canonical,
    PositionalOnly,
    ConsolationDraw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaymatSpec {
    pub radius: i16,
    pub rim_mode: PlaymatRimMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesetConfig {
    pub steps_per_move: u8,
    pub gusto_steps: u8,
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
    pub command_controller: CommandController,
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
    pub luck_mode: LuckMode,
    pub command_mode: CommandMode,
    pub board_radius_limit: Option<i16>,
    pub disabled_powers_mask: u16,
    pub turn_order_mode: TurnOrderMode,
    pub board_modify_scope: BoardModifyScope,
    pub placement_scope: BoardModifyScope,
    pub sabotage_cooldown_turns: u8,
    pub avatar_single_power_goal: bool,
    pub avatar_ability_charges: u8,
}

impl RulesetConfig {
    pub fn canonical() -> Self {
        Self {
            steps_per_move: 5,
            gusto_steps: 5,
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
            command_controller: CommandController::ActivePlayer,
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
            luck_mode: LuckMode::DiscardAndDraw,
            command_mode: CommandMode::Canonical,
            board_radius_limit: None,
            disabled_powers_mask: 0,
            turn_order_mode: TurnOrderMode::MoveThenPlay,
            board_modify_scope: BoardModifyScope::AnyBoard,
            placement_scope: BoardModifyScope::AnyBoard,
            sabotage_cooldown_turns: 0,
            avatar_single_power_goal: false,
            avatar_ability_charges: 0,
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
        if self.infinite_playmat && self.playmat_rim_mode != PlaymatRimMode::NoLoops {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterMove {
    PlayCard,
    FinishPower { is_greed_bonus: bool },
    EndTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveMoveContext {
    pub target_player_id: PlayerId,
    pub controller_player_id: PlayerId,
    pub steps_remaining: u8,
    pub after_move: AfterMove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingPowerContext {
    pub power: Power,
    pub source_key: PowerSourceKey,
    pub chain_sources: Vec<PowerSourceKey>,
    pub chain_powers_mask: u16,
    pub greed_depth: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamePhase {
    SetupGoal { player_index: PlayerId },
    SetupPlace { player_index: PlayerId },
    SetupExplorer { player_index: PlayerId },
    ChooseTurnOrder,
    Move(ActiveMoveContext),
    PlayCard { is_greed_bonus: bool, greed_depth: u8 },
    ChoosePower { played_card_id: CardId, is_greed_bonus: bool, greed_depth: u8 },
    ResolvePower { pending: PendingPowerContext, is_greed_bonus: bool },
    DrawExhausted { decider_player_id: PlayerId, resume: ExhaustionResume },
    GameOver { winner_ids: Vec<PlayerId>, reason: GameOverReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    PlayCard { card_id: CardId, coord: HexCoord, rotation: EdgeIdx },
    ChoosePower { power: Power },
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
    PowerLuckKeep { keep_mask: u16 },
    PowerLuckTopDeck { keep_idx: u8, top_idx: u8 },
    PowerPhilosophy { new_goal_card_id: CardId },
    PowerFaith { power: Power },
    PowerWit { power: Power },
    PowerGreed,
    PowerLust { hand_card_id: CardId, power: Power },
    ChooseExhaustion { mode: ExhaustionChoice },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    pub triad_goals_picked: u32,
    pub triad_cards_played: u32,
    pub max_board_cards: u16,
    pub steps_taken: u32,
    pub power_usage: [u32; 16],
    pub power_fizzles: [u32; 16],
}

impl Default for GameTelemetry {
    fn default() -> Self {
        Self {
            dead_ends: 0,
            voids: 0,
            reshuffles: 0,
            armageddons: 0,
            sudden_death_triggered: false,
            deadlock_tie: false,
            total_powers: 0,
            sabotage_powers: 0,
            avatar_abilities_used: 0,
            sanctuary_self_uses: 0,
            sanctuary_perimeter_uses: 0,
            triad_goals_picked: 0,
            triad_cards_played: 0,
            max_board_cards: 0,
            steps_taken: 0,
            power_usage: [0; 16],
            power_fizzles: [0; 16],
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameState {
    pub rng_state: u32,
    pub ruleset: Arc<RulesetConfig>,
    pub target_points: i16,
    /// Indexed by `card_id - 1` (0..cards.len()). Shared via Arc so cloning GameState in MCTS is O(1) for deck!
    pub cards: Arc<[CardDef]>,
    pub draw_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub board: BTreeMap<HexCoord, PlacedCard>,
    pub players: Vec<PlayerState>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub sudden_death: bool,
    pub turn_moved: bool,
    pub turn_played_card: bool,
    pub turn_used_avatar: bool,
    pub bonus_move_steps: u8,
    pub phase: GamePhase,
    pub telemetry: GameTelemetry,
}

impl GameState {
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
    InvalidPhase(&'static str),
    InvalidAction(&'static str),
    IllegalPlacement(&'static str),
    IllegalTarget(&'static str),
}

