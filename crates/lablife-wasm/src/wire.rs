pub use crate::wire_validate::{
    validate_board_cards, validate_card_id, validate_core_state, validate_nonzero_card_id,
    validate_rotation, validate_world_edge, wire_board_to_core, wire_cards_to_slice,
};
pub use lablife_core::WireRulesetConfig;
use lablife_core::{CardId, DeckCard, DeckGenerationConfig, EdgeIdx, Portal, TileLoop};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, CardDef, ExhaustionChoice, ExhaustionResume,
    ExplorerState, Facing, GameAction, GameOverReason, GamePhase, GameState, GameTelemetry,
    GoalSwapSource, HexCoord, PendingPowerContext, PlacedCard, PlayerId, PlayerState, Power,
    PowerSourceKey, TilePos, TurnOrderChoice,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub fn coord_key(c: HexCoord) -> String {
    format!("{},{}", c.q, c.r)
}

pub fn parse_coord_key(key: &str) -> Result<HexCoord, String> {
    let mut parts = key.split(',');
    let q: i16 = parts
        .next()
        .ok_or_else(|| format!("invalid coord key: {key}"))?
        .parse()
        .map_err(|_| format!("invalid q in coord key: {key}"))?;
    let r: i16 = parts
        .next()
        .ok_or_else(|| format!("invalid coord key: {key}"))?
        .parse()
        .map_err(|_| format!("invalid r in coord key: {key}"))?;
    Ok(HexCoord::new(q, r))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireDeckConfig {
    #[serde(default = "default_max_delta")]
    pub max_delta: f64,
    #[serde(default = "default_max_tries")]
    pub max_tries: usize,
    #[serde(default = "default_span_value")]
    pub span_value: f64,
    #[serde(default = "default_exit_value")]
    pub exit_value: f64,
}

fn default_max_delta() -> f64 { 1.0 }
fn default_max_tries() -> usize { 10 }
fn default_span_value() -> f64 { 1.0 }
fn default_exit_value() -> f64 { 1.5 }

impl From<&WireDeckConfig> for DeckGenerationConfig {
    fn from(w: &WireDeckConfig) -> Self {
        Self {
            max_delta: w.max_delta,
            max_tries: w.max_tries,
            span_value: w.span_value,
            exit_value: w.exit_value,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCardDef {
    pub id: CardId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_id: Option<String>,
    pub role_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_print_name: Option<String>,
    pub powers: [String; 2],
    pub tiles: TileLoop,
    pub role_spin: u8,
}

impl From<&DeckCard> for WireCardDef {
    fn from(c: &DeckCard) -> Self {
        Self {
            id: c.id,
            role_id: Some(c.role_id.clone()),
            role_name: c.role_name.clone(),
            role_print_name: Some(c.role_print_name.clone()),
            powers: c.powers.clone(),
            tiles: c.tiles,
            role_spin: c.role_spin,
        }
    }
}

impl From<&CardDef> for WireCardDef {
    fn from(c: &CardDef) -> Self {
        let idx = (c.id as usize).saturating_sub(1);
        Self {
            id: c.id,
            role_id: None,
            role_name: format!("{}/{}", c.powers[0].id(), c.powers[1].id()),
            role_print_name: None,
            powers: [c.powers[0].id().to_string(), c.powers[1].id().to_string()],
            tiles: c.tiles,
            role_spin: u8::from(!idx.is_multiple_of(2)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGeneratedDeck {
    pub seed: String,
    pub spec_hash: String,
    pub powers: Vec<String>,
    pub config: WireDeckConfig,
    pub cards: Vec<WireCardDef>,
    pub power_value_delta: f64,
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireTilePos {
    pub card_key: String,
    pub world_edge: EdgeIdx,
    pub portal: Portal,
}

impl WireTilePos {
    pub fn from_core(p: TilePos) -> Self {
        Self {
            card_key: coord_key(p.coord),
            world_edge: p.world_edge,
            portal: p.portal,
        }
    }

    pub fn to_core(&self) -> Result<TilePos, String> {
        Ok(TilePos {
            coord: parse_coord_key(&self.card_key)?,
            world_edge: validate_world_edge(self.world_edge, "tilePos.worldEdge")?,
            portal: self.portal,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireExplorerState {
    pub pos: WireTilePos,
    pub facing: Facing,
}

impl WireExplorerState {
    pub fn from_core(e: ExplorerState) -> Self {
        Self {
            pos: WireTilePos::from_core(e.pos),
            facing: e.facing,
        }
    }

    pub fn to_core(&self) -> Result<ExplorerState, String> {
        Ok(ExplorerState {
            pos: self.pos.to_core()?,
            facing: self.facing,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlacedCard {
    pub card_id: CardId,
    pub coord: HexCoord,
    pub rotation: EdgeIdx,
    pub under_stack: Vec<CardId>,
}

impl WirePlacedCard {
    pub fn from_core(p: &PlacedCard) -> Self {
        Self {
            card_id: p.card_id,
            coord: p.coord,
            rotation: p.rotation,
            under_stack: p.under_stack_slice().to_vec(),
        }
    }

    pub fn to_core(&self) -> Result<PlacedCard, String> {
        Ok(PlacedCard {
            card_id: validate_nonzero_card_id(self.card_id, "placedCard.cardId")?,
            coord: self.coord,
            rotation: validate_rotation(self.rotation, "placedCard.rotation")?,
            under_stack: if self.under_stack.is_empty() {
                None
            } else {
                Some(Box::new(self.under_stack.clone()))
            },
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlayerConfig {
    pub name: String,
    pub control: String,
    pub color: String,
}

fn default_avatar_ability() -> AvatarAbility { AvatarAbility::QuickStep }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlayerState {
    pub id: PlayerId,
    pub name: String,
    pub control: String,
    pub color: String,
    pub score: i16,
    pub goal_card_id: Option<CardId>,
    pub hand: Vec<CardId>,
    pub explorer: Option<WireExplorerState>,
    pub last_score_change_turn: u32,
    #[serde(default = "default_avatar_ability")]
    pub avatar_ability: AvatarAbility,
    #[serde(default)]
    pub avatar_charges: u8,
    #[serde(default)]
    pub ward_until_turn: u32,
    #[serde(default)]
    pub sabotage_immune_until_turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perimeter_shield_coord: Option<HexCoord>,
    #[serde(default)]
    pub perimeter_shield_until_turn: u32,
    #[serde(default)]
    pub perimeter_protects_inhabitants: bool,
    #[serde(default)]
    pub chapters_completed: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireActiveMoveContext {
    pub target_player_id: PlayerId,
    pub controller_player_id: PlayerId,
    pub steps_remaining: u8,
    pub after_move: WireAfterMove,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_move_card_id: Option<CardId>,
    #[serde(default)]
    pub after_move_is_greed: bool,
    #[serde(default)]
    pub after_move_greed_depth: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireAfterMove {
    PlayCard,
    ChoosePower,
    FinishPower,
    FinishGreedPower,
    EndTurn,
    ChapterPivotEndTurn,
}

impl WireActiveMoveContext {
    pub fn from_core(m: ActiveMoveContext) -> Self {
        let (after_move, after_move_card_id, after_move_is_greed, after_move_greed_depth) =
            match m.after_move {
                AfterMove::PlayCard => (WireAfterMove::PlayCard, None, false, 0),
                AfterMove::ChoosePower {
                    played_card_id,
                    is_greed_bonus,
                    greed_depth,
                } => (
                    WireAfterMove::ChoosePower,
                    Some(played_card_id),
                    is_greed_bonus,
                    greed_depth,
                ),
                AfterMove::FinishPower { is_greed_bonus: false } => {
                    (WireAfterMove::FinishPower, None, false, 0)
                }
                AfterMove::FinishPower { is_greed_bonus: true } => {
                    (WireAfterMove::FinishGreedPower, None, false, 0)
                }
                AfterMove::EndTurn => (WireAfterMove::EndTurn, None, false, 0),
                AfterMove::ChapterPivotEndTurn => {
                    (WireAfterMove::ChapterPivotEndTurn, None, false, 0)
                }
            };
        Self {
            target_player_id: m.target_player_id,
            controller_player_id: m.controller_player_id,
            steps_remaining: m.steps_remaining,
            after_move,
            after_move_card_id,
            after_move_is_greed,
            after_move_greed_depth,
        }
    }

    pub fn to_core(&self) -> ActiveMoveContext {
        let after_move = match self.after_move {
            WireAfterMove::PlayCard => AfterMove::PlayCard,
            WireAfterMove::ChoosePower => AfterMove::ChoosePower {
                played_card_id: self.after_move_card_id.unwrap_or(1),
                is_greed_bonus: self.after_move_is_greed,
                greed_depth: self.after_move_greed_depth,
            },
            WireAfterMove::FinishPower => AfterMove::FinishPower { is_greed_bonus: false },
            WireAfterMove::FinishGreedPower => AfterMove::FinishPower { is_greed_bonus: true },
            WireAfterMove::EndTurn => AfterMove::EndTurn,
            WireAfterMove::ChapterPivotEndTurn => AfterMove::ChapterPivotEndTurn,
        };
        ActiveMoveContext {
            target_player_id: self.target_player_id,
            controller_player_id: self.controller_player_id,
            steps_remaining: self.steps_remaining,
            after_move,
        }
    }
}

fn format_source_key(src: PowerSourceKey) -> String {
    match src {
        PowerSourceKey::Played(id) => format!("played:{id}"),
        PowerSourceKey::Faith(id) => format!("faith:{id}"),
        PowerSourceKey::Wit(c) => format!("wit:{}", coord_key(c)),
        PowerSourceKey::Lust(id) => format!("lust:{id}"),
        PowerSourceKey::Luck(id) => format!("luck:{id}"),
    }
}

fn parse_source_key(s: &str) -> Result<PowerSourceKey, String> {
    if let Some(rest) = s.strip_prefix("played:") {
        Ok(PowerSourceKey::Played(rest.parse().map_err(|_| format!("bad source {s}"))?))
    } else if let Some(rest) = s.strip_prefix("faith:") {
        Ok(PowerSourceKey::Faith(rest.parse().map_err(|_| format!("bad source {s}"))?))
    } else if let Some(rest) = s.strip_prefix("wit:") {
        Ok(PowerSourceKey::Wit(parse_coord_key(rest)?))
    } else if let Some(rest) = s.strip_prefix("lust:") {
        Ok(PowerSourceKey::Lust(rest.parse().map_err(|_| format!("bad source {s}"))?))
    } else if let Some(rest) = s.strip_prefix("luck:") {
        Ok(PowerSourceKey::Luck(rest.parse().map_err(|_| format!("bad source {s}"))?))
    } else {
        Err(format!("unknown power source key: {s}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePendingPowerContext {
    pub power: Power,
    pub source_key: String,
    pub chain_sources: Vec<String>,
    pub chain_powers: Vec<Power>,
    pub greed_depth: u8,
}

impl WirePendingPowerContext {
    pub fn from_core(p: &PendingPowerContext) -> Self {
        let mut chain_powers = Vec::new();
        for pw in Power::ALL {
            if (p.chain_powers_mask & pw.bit()) != 0 {
                chain_powers.push(pw);
            }
        }
        Self {
            power: p.power,
            source_key: format_source_key(p.source_key),
            chain_sources: p.chain_sources.iter().map(|&s| format_source_key(s)).collect(),
            chain_powers,
            greed_depth: p.greed_depth,
        }
    }

    pub fn to_core(&self) -> Result<PendingPowerContext, String> {
        let mut mask = 0u16;
        for &pw in &self.chain_powers {
            mask |= pw.bit();
        }
        let mut sources = Vec::with_capacity(self.chain_sources.len());
        for s in &self.chain_sources {
            sources.push(parse_source_key(s)?);
        }
        Ok(PendingPowerContext {
            power: self.power,
            source_key: parse_source_key(&self.source_key)?,
            chain_sources: sources,
            chain_powers_mask: mask,
            greed_depth: self.greed_depth,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WireExhaustionResume {
    EndTurn,
    AfterPlayMove,
    #[serde(rename_all = "camelCase")]
    GreedFirstDraw { greed_depth: u8 },
    #[serde(rename_all = "camelCase")]
    GreedBonus { greed_depth: u8 },
    #[serde(rename_all = "camelCase")]
    VoidGoal { player_id: PlayerId, #[serde(rename = "move")] mv: WireActiveMoveContext },
    #[serde(rename_all = "camelCase")]
    LuckDraw { remaining: u8, is_greed_bonus: bool },
    #[serde(rename_all = "camelCase")]
    PhilosophyDraw { is_greed_bonus: bool },
}

impl WireExhaustionResume {
    pub fn from_core(r: ExhaustionResume) -> Self {
        match r {
            ExhaustionResume::EndTurn => Self::EndTurn,
            ExhaustionResume::AfterPlayMove => Self::AfterPlayMove,
            ExhaustionResume::GreedFirstDraw { greed_depth } => {
                Self::GreedFirstDraw { greed_depth }
            }
            ExhaustionResume::GreedBonus { greed_depth } => Self::GreedBonus { greed_depth },
            ExhaustionResume::VoidGoal { player_id, mv } => Self::VoidGoal {
                player_id,
                mv: WireActiveMoveContext::from_core(mv),
            },
            ExhaustionResume::LuckDraw { remaining, is_greed_bonus } => {
                Self::LuckDraw { remaining, is_greed_bonus }
            }
            ExhaustionResume::PhilosophyDraw { is_greed_bonus } => {
                Self::PhilosophyDraw { is_greed_bonus }
            }
        }
    }

    pub fn to_core(&self) -> ExhaustionResume {
        match self {
            Self::EndTurn => ExhaustionResume::EndTurn,
            Self::AfterPlayMove => ExhaustionResume::AfterPlayMove,
            Self::GreedFirstDraw { greed_depth } => ExhaustionResume::GreedFirstDraw {
                greed_depth: *greed_depth,
            },
            Self::GreedBonus { greed_depth } => ExhaustionResume::GreedBonus {
                greed_depth: *greed_depth,
            },
            Self::VoidGoal { player_id, mv } => ExhaustionResume::VoidGoal {
                player_id: *player_id,
                mv: mv.to_core(),
            },
            Self::LuckDraw { remaining, is_greed_bonus } => ExhaustionResume::LuckDraw {
                remaining: *remaining,
                is_greed_bonus: *is_greed_bonus,
            },
            Self::PhilosophyDraw { is_greed_bonus } => ExhaustionResume::PhilosophyDraw {
                is_greed_bonus: *is_greed_bonus,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireGameOverReason {
    TargetReached,
    SuddenDeathEnded,
    DrawExhausted,
    DeadlockTie,
}

impl WireGameOverReason {
    const fn from_core(r: GameOverReason) -> Self {
        match r {
            GameOverReason::TargetReached => Self::TargetReached,
            GameOverReason::SuddenDeathEnded => Self::SuddenDeathEnded,
            GameOverReason::DrawExhausted => Self::DrawExhausted,
            GameOverReason::DeadlockTie => Self::DeadlockTie,
        }
    }

    const fn to_core(self) -> GameOverReason {
        match self {
            Self::TargetReached => GameOverReason::TargetReached,
            Self::SuddenDeathEnded => GameOverReason::SuddenDeathEnded,
            Self::DrawExhausted => GameOverReason::DrawExhausted,
            Self::DeadlockTie => GameOverReason::DeadlockTie,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum WireGamePhase {
    #[serde(rename_all = "camelCase")]
    SetupGoal { player_index: PlayerId },
    #[serde(rename_all = "camelCase")]
    SetupPlace { player_index: PlayerId },
    #[serde(rename_all = "camelCase")]
    SetupExplorer { player_index: PlayerId },
    ChooseTurnOrder,
    #[serde(rename_all = "camelCase")]
    Move { #[serde(rename = "move")] mv: WireActiveMoveContext },
    #[serde(rename_all = "camelCase")]
    ChooseVoidGoal { player_id: PlayerId, #[serde(rename = "move")] mv: WireActiveMoveContext },
    #[serde(rename_all = "camelCase")]
    SelectSwappedGoal {
        player_id: PlayerId,
        candidate_card_ids: Vec<CardId>,
        source_kind: String,
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    #[serde(rename_all = "camelCase")]
    PlayCard { is_greed_bonus: bool, greed_depth: u8 },
    #[serde(rename_all = "camelCase")]
    ChoosePower {
        played_card_id: CardId,
        is_greed_bonus: bool,
        greed_depth: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        luck_chain_sources: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        luck_chain_powers: Option<Vec<Power>>,
    },
    #[serde(rename_all = "camelCase")]
    ResolvePower { pending: WirePendingPowerContext, is_greed_bonus: bool },
    #[serde(rename_all = "camelCase")]
    DraftMarket { resume: WireExhaustionResume },
    #[serde(rename_all = "camelCase")]
    TrimHand { max_hand: u8, resume: WireExhaustionResume },
    #[serde(rename_all = "camelCase")]
    DrawExhausted { decider_player_id: PlayerId, resume: WireExhaustionResume },
    #[serde(rename_all = "camelCase")]
    GameOver {
        winner_ids: Vec<PlayerId>,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason_kind: Option<WireGameOverReason>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGameEvent {
    pub seq: u32,
    pub turn: u32,
    pub player_id: PlayerId,
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<Power>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fizzled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_delta: Option<i16>,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGameState {
    pub seed: String,
    pub rng_state: u32,
    pub ruleset: WireRulesetConfig,
    pub target_points: i16,
    pub cards_by_id: BTreeMap<String, WireCardDef>,
    pub draw_pile: Vec<CardId>,
    pub discard_pile: Vec<CardId>,
    pub board: BTreeMap<String, WirePlacedCard>,
    pub players: Vec<WirePlayerState>,
    pub active_player_index: PlayerId,
    pub turn: u32,
    pub sudden_death: bool,
    #[serde(default)]
    pub reshuffles: u32,
    #[serde(default)]
    pub turn_moved: bool,
    #[serde(default)]
    pub turn_played_card: bool,
    #[serde(default)]
    pub turn_used_avatar: bool,
    #[serde(default)]
    pub pending_hand_trim: bool,
    #[serde(default)]
    pub bonus_move_steps: u8,
    #[serde(default)]
    pub crossroads_cards: Vec<CardId>,
    #[serde(default)]
    pub market_cards: Vec<CardId>,
    #[serde(default)]
    pub market_blind_streak: u8,
    #[serde(default)]
    pub pending_chapter_pivots: u8,
    #[serde(default)]
    pub is_twin_explorers: bool,
    #[serde(default)]
    pub turn_scored_coords: Vec<(PlayerId, HexCoord)>,
    #[serde(default)]
    pub final_round_triggered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_hustle_followup: Option<(CardId, Power, u16)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_move: Option<WireActiveMoveContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_greed_depth: Option<u8>,
    pub phase: WireGamePhase,
    pub events: Vec<WireGameEvent>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireExhaustionModeChoice {
    SuddenDeath,
    Armageddon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum WireGameAction {
    #[serde(rename_all = "camelCase")]
    SetupGoal { card_id: CardId },
    #[serde(rename_all = "camelCase")]
    SetupPlace { card_id: CardId, coord: HexCoord, rotation: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    SetupExplorer { pos: WireTilePos, facing: Facing },
    #[serde(rename_all = "camelCase")]
    ChooseTurnOrder { order: TurnOrderChoice },
    UseAvatarAbility,
    #[serde(rename_all = "camelCase")]
    StepMove { #[serde(skip_serializing_if = "Option::is_none")] branch: Option<Portal> },
    #[serde(rename_all = "camelCase")]
    ChooseVoidGoal { swap_goal: bool },
    #[serde(rename_all = "camelCase")]
    SelectSwappedGoal { card_id: CardId },
    #[serde(rename_all = "camelCase")]
    PlayCard { card_id: CardId, coord: HexCoord, rotation: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    ChoosePower { power: Power },
    DeclinePower,
    PowerFizzle,
    #[serde(rename_all = "camelCase")]
    PowerCuriosity { facing: Facing },
    #[serde(rename_all = "camelCase")]
    PowerCharm { target_player_id: PlayerId, facing: Facing },
    PowerGusto,
    #[serde(rename_all = "camelCase")]
    PowerCommand { target_player_id: PlayerId },
    #[serde(rename_all = "camelCase")]
    PowerStealth { dest: WireTilePos, facing: Facing },
    #[serde(rename_all = "camelCase")]
    PowerLogic { card_key: String, rotation: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    PowerBrawn { from_key: String, to_coord: HexCoord, rotation: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    PowerDeviance { key_a: String, key_b: String, rotation_a: EdgeIdx, rotation_b: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    PowerCreativity { hand_card_id: CardId, target_key: String, rotation: EdgeIdx },
    #[serde(rename_all = "camelCase")]
    PowerCreativityMarket { hand_card_id: CardId, market_card_id: CardId },
    #[serde(rename_all = "camelCase")]
    PowerKnowHow { card_key: String },
    #[serde(rename_all = "camelCase")]
    PowerSanctuary { protect_perimeter: bool },
    PowerLuck,
    #[serde(rename_all = "camelCase")]
    PowerPhilosophy { new_goal_card_id: CardId },
    #[serde(rename_all = "camelCase")]
    PowerFaith { power: Power },
    #[serde(rename_all = "camelCase")]
    PowerWit { power: Power },
    PowerGreed,
    #[serde(rename_all = "camelCase")]
    PowerLust { hand_card_id: CardId, power: Power },
    #[serde(rename_all = "camelCase")]
    DiscardHandCard { card_id: CardId },
    #[serde(rename_all = "camelCase")]
    DraftMarketCard { card_id: Option<CardId> },
    #[serde(rename_all = "camelCase")]
    ChooseExhaustion { mode: WireExhaustionModeChoice },
    #[serde(rename_all = "camelCase")]
    GreedReinventGoal { card_id: CardId },
    PauseMoveToPlay,
}

impl WireGameAction {
    pub fn from_core(a: GameAction) -> Self {
        match a {
            GameAction::SetupGoal { card_id } => Self::SetupGoal { card_id },
            GameAction::SetupPlace { card_id, coord, rotation } => {
                Self::SetupPlace { card_id, coord, rotation }
            }
            GameAction::SetupExplorer { pos, facing } => Self::SetupExplorer {
                pos: WireTilePos::from_core(pos),
                facing,
            },
            GameAction::ChooseTurnOrder { order } => Self::ChooseTurnOrder { order },
            GameAction::UseAvatarAbility => Self::UseAvatarAbility,
            GameAction::StepMove { branch } => Self::StepMove { branch },
            GameAction::ChooseVoidGoal { swap_goal } => Self::ChooseVoidGoal { swap_goal },
            GameAction::SelectSwappedGoal { card_id } => Self::SelectSwappedGoal { card_id },
            GameAction::PlayCard { card_id, coord, rotation } => {
                Self::PlayCard { card_id, coord, rotation }
            }
            GameAction::ChoosePower { power } => Self::ChoosePower { power },
            GameAction::DeclinePower => Self::DeclinePower,
            GameAction::PowerFizzle => Self::PowerFizzle,
            GameAction::PowerCuriosity { facing } => Self::PowerCuriosity { facing },
            GameAction::PowerCharm { target_player_id, facing } => {
                Self::PowerCharm { target_player_id, facing }
            }
            GameAction::PowerGusto => Self::PowerGusto,
            GameAction::PowerCommand { target_player_id } => {
                Self::PowerCommand { target_player_id }
            }
            GameAction::PowerStealth { dest, facing } => Self::PowerStealth {
                dest: WireTilePos::from_core(dest),
                facing,
            },
            GameAction::PowerLogic { coord, rotation } => Self::PowerLogic {
                card_key: coord_key(coord),
                rotation,
            },
            GameAction::PowerBrawn { from, to, rotation } => Self::PowerBrawn {
                from_key: coord_key(from),
                to_coord: to,
                rotation,
            },
            GameAction::PowerDeviance { coord_a, coord_b, rotation_a, rotation_b } => {
                Self::PowerDeviance {
                    key_a: coord_key(coord_a),
                    key_b: coord_key(coord_b),
                    rotation_a,
                    rotation_b,
                }
            }
            GameAction::PowerCreativity { hand_card_id, target, rotation } => {
                Self::PowerCreativity {
                    hand_card_id,
                    target_key: coord_key(target),
                    rotation,
                }
            }
            GameAction::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            } => Self::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            },
            GameAction::PowerKnowHow { coord } => Self::PowerKnowHow {
                card_key: coord_key(coord),
            },
            GameAction::PowerSanctuary { protect_perimeter } => {
                Self::PowerSanctuary { protect_perimeter }
            }
            GameAction::PowerLuck => Self::PowerLuck,
            GameAction::PowerPhilosophy { new_goal_card_id } => {
                Self::PowerPhilosophy { new_goal_card_id }
            }
            GameAction::PowerFaith { power } => Self::PowerFaith { power },
            GameAction::PowerWit { power } => Self::PowerWit { power },
            GameAction::PowerGreed => Self::PowerGreed,
            GameAction::PowerLust { hand_card_id, power } => {
                Self::PowerLust { hand_card_id, power }
            }
            GameAction::DiscardHandCard { card_id } => Self::DiscardHandCard { card_id },
            GameAction::DraftMarketCard { card_id } => Self::DraftMarketCard { card_id },
            GameAction::ChooseExhaustion { mode } => Self::ChooseExhaustion {
                mode: match mode {
                    ExhaustionChoice::SuddenDeath => WireExhaustionModeChoice::SuddenDeath,
                    ExhaustionChoice::Armageddon => WireExhaustionModeChoice::Armageddon,
                },
            },
            GameAction::GreedReinventGoal { card_id } => Self::GreedReinventGoal { card_id },
            GameAction::PauseMoveToPlay => Self::PauseMoveToPlay,
        }
    }

    pub fn to_core(&self) -> Result<GameAction, String> {
        Ok(match self {
            Self::SetupGoal { card_id } => GameAction::SetupGoal {
                card_id: validate_nonzero_card_id(*card_id, "setupGoal.cardId")?,
            },
            Self::SetupPlace { card_id, coord, rotation } => GameAction::SetupPlace {
                card_id: validate_nonzero_card_id(*card_id, "setupPlace.cardId")?,
                coord: *coord,
                rotation: validate_rotation(*rotation, "setupPlace.rotation")?,
            },
            Self::SetupExplorer { pos, facing } => GameAction::SetupExplorer {
                pos: pos.to_core()?,
                facing: *facing,
            },
            Self::ChooseTurnOrder { order } => GameAction::ChooseTurnOrder { order: *order },
            Self::UseAvatarAbility => GameAction::UseAvatarAbility,
            Self::StepMove { branch } => GameAction::StepMove { branch: *branch },
            Self::ChooseVoidGoal { swap_goal } => GameAction::ChooseVoidGoal {
                swap_goal: *swap_goal,
            },
            Self::SelectSwappedGoal { card_id } => GameAction::SelectSwappedGoal {
                card_id: validate_nonzero_card_id(*card_id, "selectSwappedGoal.cardId")?,
            },
            Self::PlayCard { card_id, coord, rotation } => GameAction::PlayCard {
                card_id: validate_nonzero_card_id(*card_id, "playCard.cardId")?,
                coord: *coord,
                rotation: validate_rotation(*rotation, "playCard.rotation")?,
            },
            Self::ChoosePower { power } => GameAction::ChoosePower { power: *power },
            Self::DeclinePower => GameAction::DeclinePower,
            Self::PowerFizzle => GameAction::PowerFizzle,
            Self::PowerCuriosity { facing } => GameAction::PowerCuriosity { facing: *facing },
            Self::PowerCharm { target_player_id, facing } => GameAction::PowerCharm {
                target_player_id: *target_player_id,
                facing: *facing,
            },
            Self::PowerGusto => GameAction::PowerGusto,
            Self::PowerCommand { target_player_id } => GameAction::PowerCommand {
                target_player_id: *target_player_id,
            },
            Self::PowerStealth { dest, facing } => GameAction::PowerStealth {
                dest: dest.to_core()?,
                facing: *facing,
            },
            Self::PowerLogic { card_key, rotation } => GameAction::PowerLogic {
                coord: parse_coord_key(card_key)?,
                rotation: validate_rotation(*rotation, "powerLogic.rotation")?,
            },
            Self::PowerBrawn { from_key, to_coord, rotation } => GameAction::PowerBrawn {
                from: parse_coord_key(from_key)?,
                to: *to_coord,
                rotation: validate_rotation(*rotation, "powerBrawn.rotation")?,
            },
            Self::PowerDeviance { key_a, key_b, rotation_a, rotation_b } => {
                GameAction::PowerDeviance {
                    coord_a: parse_coord_key(key_a)?,
                    coord_b: parse_coord_key(key_b)?,
                    rotation_a: validate_rotation(*rotation_a, "powerDeviance.rotationA")?,
                    rotation_b: validate_rotation(*rotation_b, "powerDeviance.rotationB")?,
                }
            }
            Self::PowerCreativity { hand_card_id, target_key, rotation } => {
                GameAction::PowerCreativity {
                    hand_card_id: validate_nonzero_card_id(
                        *hand_card_id,
                        "powerCreativity.handCardId",
                    )?,
                    target: parse_coord_key(target_key)?,
                    rotation: validate_rotation(*rotation, "powerCreativity.rotation")?,
                }
            }
            Self::PowerCreativityMarket {
                hand_card_id,
                market_card_id,
            } => GameAction::PowerCreativityMarket {
                hand_card_id: validate_nonzero_card_id(
                    *hand_card_id,
                    "powerCreativityMarket.handCardId",
                )?,
                market_card_id: validate_nonzero_card_id(
                    *market_card_id,
                    "powerCreativityMarket.marketCardId",
                )?,
            },
            Self::PowerKnowHow { card_key } => GameAction::PowerKnowHow {
                coord: parse_coord_key(card_key)?,
            },
            Self::PowerSanctuary { protect_perimeter } => GameAction::PowerSanctuary {
                protect_perimeter: *protect_perimeter,
            },
            Self::PowerLuck => GameAction::PowerLuck,
            Self::PowerPhilosophy { new_goal_card_id } => GameAction::PowerPhilosophy {
                new_goal_card_id: validate_nonzero_card_id(
                    *new_goal_card_id,
                    "powerPhilosophy.newGoalCardId",
                )?,
            },
            Self::PowerFaith { power } => GameAction::PowerFaith { power: *power },
            Self::PowerWit { power } => GameAction::PowerWit { power: *power },
            Self::PowerGreed => GameAction::PowerGreed,
            Self::PowerLust { hand_card_id, power } => GameAction::PowerLust {
                hand_card_id: validate_nonzero_card_id(*hand_card_id, "powerLust.handCardId")?,
                power: *power,
            },
            Self::DiscardHandCard { card_id } => GameAction::DiscardHandCard {
                card_id: validate_nonzero_card_id(*card_id, "discardHandCard.cardId")?,
            },
            Self::DraftMarketCard { card_id } => GameAction::DraftMarketCard {
                card_id: match card_id {
                    Some(id) => Some(validate_nonzero_card_id(*id, "draftMarketCard.cardId")?),
                    None => None,
                },
            },
            Self::ChooseExhaustion { mode } => GameAction::ChooseExhaustion {
                mode: match mode {
                    WireExhaustionModeChoice::SuddenDeath => ExhaustionChoice::SuddenDeath,
                    WireExhaustionModeChoice::Armageddon => ExhaustionChoice::Armageddon,
                },
            },
            Self::GreedReinventGoal { card_id } => GameAction::GreedReinventGoal {
                card_id: validate_nonzero_card_id(*card_id, "greedReinventGoal.cardId")?,
            },
            Self::PauseMoveToPlay => GameAction::PauseMoveToPlay,
        })
    }
}

pub fn wire_state_to_core(ws: &WireGameState) -> Result<GameState, String> {
    let cards = wire_cards_to_slice(&ws.cards_by_id)?;
    let board = wire_board_to_core(&ws.board)?;
    let mut players = Vec::with_capacity(ws.players.len());
    for p in &ws.players {
        players.push(PlayerState {
            id: p.id,
            score: p.score,
            goal_card_id: p.goal_card_id,
            hand: p.hand.clone(),
            explorer: match &p.explorer {
                Some(e) => Some(e.to_core()?),
                None => None,
            },
            last_score_change_turn: p.last_score_change_turn,
            avatar_ability: p.avatar_ability,
            avatar_charges: p.avatar_charges,
            ward_until_turn: p.ward_until_turn,
            sabotage_immune_until_turn: p.sabotage_immune_until_turn,
            perimeter_shield_coord: p.perimeter_shield_coord,
            perimeter_shield_until_turn: p.perimeter_shield_until_turn,
            perimeter_protects_inhabitants: p.perimeter_protects_inhabitants,
            chapters_completed: p.chapters_completed,
        });
    }
    let phase = match &ws.phase {
        WireGamePhase::SetupGoal { player_index } => GamePhase::SetupGoal {
            player_index: *player_index,
        },
        WireGamePhase::SetupPlace { player_index } => GamePhase::SetupPlace {
            player_index: *player_index,
        },
        WireGamePhase::SetupExplorer { player_index } => GamePhase::SetupExplorer {
            player_index: *player_index,
        },
        WireGamePhase::ChooseTurnOrder => GamePhase::ChooseTurnOrder,
        WireGamePhase::Move { mv } => GamePhase::Move(mv.to_core()),
        WireGamePhase::ChooseVoidGoal { player_id, mv } => GamePhase::ChooseVoidGoal {
            player_id: *player_id,
            mv: mv.to_core(),
        },
        WireGamePhase::SelectSwappedGoal {
            player_id,
            candidate_card_ids,
            source_kind,
            mv,
        } => GamePhase::SelectSwappedGoal {
            player_id: *player_id,
            source: if source_kind == "crossroads" {
                GoalSwapSource::Crossroads
            } else {
                GoalSwapSource::Drawn(candidate_card_ids.clone())
            },
            mv: mv.to_core(),
        },
        WireGamePhase::PlayCard { is_greed_bonus, greed_depth } => GamePhase::PlayCard {
            is_greed_bonus: *is_greed_bonus,
            greed_depth: *greed_depth,
        },
        WireGamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain_sources,
            luck_chain_powers,
        } => {
            let luck_chain = if let Some(srcs) = luck_chain_sources {
                let mut chain_sources = Vec::with_capacity(srcs.len());
                for s in srcs {
                    chain_sources.push(parse_source_key(s)?);
                }
                let mut mask = 0u16;
                if let Some(ps) = luck_chain_powers {
                    for &p in ps {
                        mask |= p.bit();
                    }
                }
                Some(Box::new(lablife_rules::types::LuckChainState {
                    chain_sources,
                    chain_powers_mask: mask,
                }))
            } else {
                None
            };
            GamePhase::ChoosePower {
                played_card_id: *played_card_id,
                is_greed_bonus: *is_greed_bonus,
                greed_depth: *greed_depth,
                luck_chain,
            }
        }
        WireGamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => GamePhase::ResolvePower {
            pending: pending.to_core()?,
            is_greed_bonus: *is_greed_bonus,
        },
        WireGamePhase::DraftMarket { resume } => GamePhase::DraftMarket {
            resume: resume.to_core(),
        },
        WireGamePhase::TrimHand { max_hand, resume } => GamePhase::TrimHand {
            max_hand: *max_hand,
            resume: resume.to_core(),
        },
        WireGamePhase::DrawExhausted {
            decider_player_id,
            resume,
        } => GamePhase::DrawExhausted {
            decider_player_id: *decider_player_id,
            resume: resume.to_core(),
        },
        WireGamePhase::GameOver {
            winner_ids,
            reason_kind,
            ..
        } => GamePhase::GameOver {
            winner_ids: winner_ids.clone(),
            reason: reason_kind.map_or(GameOverReason::TargetReached, WireGameOverReason::to_core),
        },
    };

    let deck_power_counts = GameState::compute_deck_power_counts(&cards);
    let telemetry = GameTelemetry {
        reshuffles: ws.reshuffles,
        ..GameTelemetry::default()
    };
    let state = GameState {
        rng_state: ws.rng_state,
        ruleset: Arc::new(ws.ruleset.to_core()),
        target_points: ws.target_points,
        cards,
        deck_power_counts,
        draw_pile: ws.draw_pile.clone(),
        discard_pile: ws.discard_pile.clone(),
        board,
        players,
        active_player_index: ws.active_player_index,
        turn: ws.turn,
        sudden_death: ws.sudden_death,
        turn_moved: ws.turn_moved,
        turn_played_card: ws.turn_played_card,
        turn_used_avatar: ws.turn_used_avatar,
        pending_hand_trim: ws.pending_hand_trim,
        bonus_move_steps: ws.bonus_move_steps,
        turn_start_score: 0,
        turn_raw_score_delta: 0,
        turn_scored_positive: false,
        move_start_had_safe_path: false,
        move_start_had_safe_neg_path: false,
        turn_scored_coords: ws.turn_scored_coords.clone(),
        crossroads_cards: ws.crossroads_cards.clone(),
        market_cards: ws.market_cards.clone(),
        market_blind_streak: ws.market_blind_streak,
        pending_chapter_pivots: ws.pending_chapter_pivots,
        is_twin_explorers: ws.is_twin_explorers,
        final_round_triggered: ws.final_round_triggered,
        side_hustle_followup: ws.side_hustle_followup,
        paused_move: ws.paused_move.as_ref().map(WireActiveMoveContext::to_core),
        deferred_greed_depth: ws.deferred_greed_depth,
        phase,
        telemetry,
    };
    validate_core_state(&state)?;
    Ok(state)
}

pub fn core_state_to_wire(
    core: &GameState,
    seed: String,
    ruleset: WireRulesetConfig,
    player_meta: &[(String, String, String)],
    cards_by_id: BTreeMap<String, WireCardDef>,
    events: Vec<WireGameEvent>,
) -> WireGameState {
    let mut board = BTreeMap::new();
    for (&coord, placed) in &core.board {
        board.insert(coord_key(coord), WirePlacedCard::from_core(placed));
    }

    let players: Vec<WirePlayerState> = core
        .players
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (name, control, color) = if let Some((n, ctrl, col)) = player_meta.get(i) {
                if core.is_twin_explorers && player_meta.len() == 2 {
                    (format!("{n} · A"), ctrl.clone(), col.clone())
                } else {
                    (n.clone(), ctrl.clone(), col.clone())
                }
            } else if !player_meta.is_empty() {
                let (n, ctrl, col) = &player_meta[i % player_meta.len()];
                let twin_name = if core.is_twin_explorers {
                    format!("{n} · B")
                } else {
                    n.clone()
                };
                (twin_name, ctrl.clone(), col.clone())
            } else {
                (
                    format!("P{}", i + 1),
                    "human".to_owned(),
                    "#888888".to_owned(),
                )
            };
            WirePlayerState {
                id: p.id,
                name,
                control,
                color,
                score: p.score,
                goal_card_id: p.goal_card_id,
                hand: p.hand.clone(),
                explorer: p.explorer.map(WireExplorerState::from_core),
                last_score_change_turn: p.last_score_change_turn,
                avatar_ability: p.avatar_ability,
                avatar_charges: p.avatar_charges,
                ward_until_turn: p.ward_until_turn,
                sabotage_immune_until_turn: p.sabotage_immune_until_turn,
                perimeter_shield_coord: p.perimeter_shield_coord,
                perimeter_shield_until_turn: p.perimeter_shield_until_turn,
                perimeter_protects_inhabitants: p.perimeter_protects_inhabitants,
                chapters_completed: p.chapters_completed,
            }
        })
        .collect();

    let phase = match &core.phase {
        GamePhase::SetupGoal { player_index } => WireGamePhase::SetupGoal {
            player_index: *player_index,
        },
        GamePhase::SetupPlace { player_index } => WireGamePhase::SetupPlace {
            player_index: *player_index,
        },
        GamePhase::SetupExplorer { player_index } => WireGamePhase::SetupExplorer {
            player_index: *player_index,
        },
        GamePhase::ChooseTurnOrder => WireGamePhase::ChooseTurnOrder,
        GamePhase::Move(mv) => WireGamePhase::Move {
            mv: WireActiveMoveContext::from_core(*mv),
        },
        GamePhase::ChooseVoidGoal { player_id, mv } => WireGamePhase::ChooseVoidGoal {
            player_id: *player_id,
            mv: WireActiveMoveContext::from_core(*mv),
        },
        GamePhase::SelectSwappedGoal {
            player_id,
            source,
            mv,
        } => {
            let (candidate_card_ids, source_kind) = match source {
                GoalSwapSource::Crossroads => (core.crossroads_cards.clone(), "crossroads".to_owned()),
                GoalSwapSource::Drawn(c) => (c.clone(), "drawn".to_owned()),
            };
            WireGamePhase::SelectSwappedGoal {
                player_id: *player_id,
                candidate_card_ids,
                source_kind,
                mv: WireActiveMoveContext::from_core(*mv),
            }
        }
        GamePhase::PlayCard { is_greed_bonus, greed_depth } => WireGamePhase::PlayCard {
            is_greed_bonus: *is_greed_bonus,
            greed_depth: *greed_depth,
        },
        GamePhase::ChoosePower {
            played_card_id,
            is_greed_bonus,
            greed_depth,
            luck_chain,
        } => {
            let (luck_chain_sources, luck_chain_powers) = if let Some(lc) = luck_chain {
                let srcs = lc
                    .chain_sources
                    .iter()
                    .map(|&k| format_source_key(k))
                    .collect();
                let ps = Power::ALL
                    .iter()
                    .copied()
                    .filter(|p| (lc.chain_powers_mask & p.bit()) != 0)
                    .collect();
                (Some(srcs), Some(ps))
            } else {
                (None, None)
            };
            WireGamePhase::ChoosePower {
                played_card_id: *played_card_id,
                is_greed_bonus: *is_greed_bonus,
                greed_depth: *greed_depth,
                luck_chain_sources,
                luck_chain_powers,
            }
        }
        GamePhase::ResolvePower {
            pending,
            is_greed_bonus,
        } => WireGamePhase::ResolvePower {
            pending: WirePendingPowerContext::from_core(pending),
            is_greed_bonus: *is_greed_bonus,
        },
        GamePhase::DraftMarket { resume } => WireGamePhase::DraftMarket {
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::TrimHand { max_hand, resume } => WireGamePhase::TrimHand {
            max_hand: *max_hand,
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::DrawExhausted {
            decider_player_id,
            resume,
        } => WireGamePhase::DrawExhausted {
            decider_player_id: *decider_player_id,
            resume: WireExhaustionResume::from_core(*resume),
        },
        GamePhase::GameOver { winner_ids, reason } => {
            let reason_str = match reason {
                GameOverReason::TargetReached => {
                    if let Some(&wid) = winner_ids.first() {
                        let p = &players[wid as usize];
                        let eff_score = lablife_rules::engine::effective_team_score(core, wid);
                        let eff_target = core.effective_target_points();
                        format!("{} reached {} points (target {}).", p.name, eff_score, eff_target)
                    } else {
                        "Target reached.".to_string()
                    }
                }
                GameOverReason::SuddenDeathEnded => {
                    "Sudden death ended — highest score wins.".to_string()
                }
                GameOverReason::DrawExhausted => {
                    "Draw pile, discard pile, and all hands are empty — game ends in a draw."
                        .to_string()
                }
                GameOverReason::DeadlockTie => {
                    "Sealed-maze deadlock — game ends in a tie!".to_string()
                }
            };
            WireGamePhase::GameOver {
                winner_ids: winner_ids.clone(),
                reason: reason_str,
                reason_kind: Some(WireGameOverReason::from_core(*reason)),
            }
        }
    };

    WireGameState {
        seed,
        rng_state: core.rng_state,
        ruleset,
        target_points: core.target_points,
        cards_by_id,
        draw_pile: core.draw_pile.clone(),
        discard_pile: core.discard_pile.clone(),
        board,
        players,
        active_player_index: core.active_player_index,
        turn: core.turn,
        sudden_death: core.sudden_death,
        reshuffles: core.telemetry.reshuffles,
        turn_moved: core.turn_moved,
        turn_played_card: core.turn_played_card,
        turn_used_avatar: core.turn_used_avatar,
        pending_hand_trim: core.pending_hand_trim,
        bonus_move_steps: core.bonus_move_steps,
        crossroads_cards: core.crossroads_cards.clone(),
        market_cards: core.market_cards.clone(),
        market_blind_streak: core.market_blind_streak,
        pending_chapter_pivots: core.pending_chapter_pivots,
        is_twin_explorers: core.is_twin_explorers,
        turn_scored_coords: core.turn_scored_coords.clone(),
        final_round_triggered: core.final_round_triggered,
        side_hustle_followup: core.side_hustle_followup,
        paused_move: core.paused_move.map(WireActiveMoveContext::from_core),
        deferred_greed_depth: core.deferred_greed_depth,
        phase,
        events,
    }
}
