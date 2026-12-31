mod action;
mod state;
#[cfg(feature = "ts")]
mod ts_export;
mod view;

pub use crate::wire_validate::{
    MAX_WIRE_DECK_CARDS, validate_board_cards, validate_card_id, validate_core_state,
    validate_nonzero_card_id, validate_rotation, validate_world_edge, wire_board_to_core,
    wire_cards_to_slice, wire_deck_to_map_and_slice,
};
pub use action::{WireGameAction, WireSanctuaryTarget};
pub use lablife_core::RulesetSpec;
pub use state::{WireGamePhase, WireGameState, core_state_to_wire, wire_state_to_core};
#[cfg(feature = "ts")]
pub use ts_export::{WireGameEventTs, render_wasm_types_ts};
pub use view::{
    WireGameStateView, core_state_to_wire_view, empty_cards_map,
    serialize_wire_state_with_cached_events,
};

use crate::error::{WasmError, WasmResult};
use lablife_core::{CardId, DeckCard, DeckGenerationConfig, EdgeIdx, Portal, TileLoop};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, CardDef, ExplorerState, Facing, GameOverReason, GoalPickResume,
    GoalSwapResume, HexCoord, PendingPowerContext, PlacedCard, PlayerId, Power, PowerSourceKey,
    TilePos, TurnResume,
};
use serde::{Deserialize, Serialize};

pub type WireGameEvent = lablife_rules::GameEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireGameOverReason {
    TargetReached,
    DrawExhausted,
    DeadlockTie,
}

impl WireGameOverReason {
    pub(super) const fn from_core(r: GameOverReason) -> Self {
        match r {
            GameOverReason::TargetReached => Self::TargetReached,
            GameOverReason::DrawExhausted => Self::DrawExhausted,
            GameOverReason::DeadlockTie => Self::DeadlockTie,
        }
    }

    pub(super) const fn to_core(self) -> GameOverReason {
        match self {
            Self::TargetReached => GameOverReason::TargetReached,
            Self::DrawExhausted => GameOverReason::DrawExhausted,
            Self::DeadlockTie => GameOverReason::DeadlockTie,
        }
    }
}

pub fn coord_key(c: HexCoord) -> String {
    format!("{},{}", c.q, c.r)
}

pub fn parse_coord_key(key: &str) -> WasmResult<HexCoord> {
    let mut parts = key.split(',');
    let q: i16 = parts
        .next()
        .ok_or_else(|| WasmError::InvalidCoord(format!("invalid coord key: {key}")))?
        .parse()
        .map_err(|_| WasmError::InvalidCoord(format!("invalid q in coord key: {key}")))?;
    let r: i16 = parts
        .next()
        .ok_or_else(|| WasmError::InvalidCoord(format!("invalid coord key: {key}")))?
        .parse()
        .map_err(|_| WasmError::InvalidCoord(format!("invalid r in coord key: {key}")))?;
    if parts.next().is_some() {
        return Err(WasmError::InvalidCoord(format!(
            "invalid coord key (trailing segments): {key}"
        )));
    }
    Ok(HexCoord::new(q, r))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

fn default_max_delta() -> f64 {
    1.0
}
fn default_max_tries() -> usize {
    10
}
fn default_span_value() -> f64 {
    1.0
}
fn default_exit_value() -> f64 {
    1.5
}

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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireCardDef {
    pub id: CardId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub role_id: Option<String>,
    pub role_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireGeneratedDeck {
    pub seed: String,
    pub spec_hash: String,
    pub powers: Vec<String>,
    pub config: WireDeckConfig,
    pub cards: Vec<WireCardDef>,
    pub power_value_delta: f64,
    #[cfg_attr(feature = "ts", ts(type = "\"generated\" | \"store\""))]
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

    pub fn to_core(&self) -> WasmResult<TilePos> {
        Ok(TilePos {
            coord: parse_coord_key(&self.card_key)?,
            world_edge: validate_world_edge(self.world_edge, "tilePos.worldEdge")?,
            portal: self.portal,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

    pub fn to_core(&self) -> WasmResult<ExplorerState> {
        Ok(ExplorerState {
            pos: self.pos.to_core()?,
            facing: self.facing,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

    pub fn to_core(&self) -> WasmResult<PlacedCard> {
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WirePlayerConfig {
    pub name: String,
    pub control: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WirePlayerState {
    pub id: PlayerId,
    pub name: String,
    pub control: String,
    pub color: String,
    pub score: i16,
    pub goal_card_id: Option<CardId>,
    pub hand: Vec<CardId>,
    #[serde(default)]
    pub hand_known_by: Vec<u8>,
    pub explorer: Option<WireExplorerState>,
    pub last_score_change_turn: u32,
    #[serde(default)]
    pub sabotage_immune_until_turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub perimeter_shield_coord: Option<HexCoord>,
    #[serde(default)]
    pub perimeter_shield_until_turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub shielded_card_id: Option<CardId>,
    #[serde(default)]
    pub card_shield_until_turn: u32,
    #[serde(default)]
    pub chapters_completed: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WireActiveMoveContext {
    pub target_player_id: PlayerId,
    pub controller_player_id: PlayerId,
    pub steps_remaining: u8,
    pub after_move: WireAfterMove,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub after_move_card_id: Option<CardId>,
    #[serde(default)]
    pub after_move_is_greed: bool,
    #[serde(default)]
    pub after_move_greed_depth: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
        let (after_move, after_move_card_id, after_move_is_greed, after_move_greed_depth) = match m
            .after_move
        {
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
            AfterMove::FinishPower {
                is_greed_bonus: false,
            } => (WireAfterMove::FinishPower, None, false, 0),
            AfterMove::FinishPower {
                is_greed_bonus: true,
            } => (WireAfterMove::FinishGreedPower, None, false, 0),
            AfterMove::EndTurn => (WireAfterMove::EndTurn, None, false, 0),
            AfterMove::ChapterPivotEndTurn => (WireAfterMove::ChapterPivotEndTurn, None, false, 0),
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

    pub fn to_core(&self) -> WasmResult<ActiveMoveContext> {
        let after_move = match self.after_move {
            WireAfterMove::PlayCard => AfterMove::PlayCard,
            WireAfterMove::ChoosePower => {
                let played_card_id = self.after_move_card_id.ok_or_else(|| {
                    WasmError::Validation(
                        "missing afterMoveCardId for choose-power afterMove".to_owned(),
                    )
                })?;
                AfterMove::ChoosePower {
                    played_card_id: validate_nonzero_card_id(
                        played_card_id,
                        "move.afterMoveCardId",
                    )?,
                    is_greed_bonus: self.after_move_is_greed,
                    greed_depth: self.after_move_greed_depth,
                }
            }
            WireAfterMove::FinishPower => AfterMove::FinishPower {
                is_greed_bonus: false,
            },
            WireAfterMove::FinishGreedPower => AfterMove::FinishPower {
                is_greed_bonus: true,
            },
            WireAfterMove::EndTurn => AfterMove::EndTurn,
            WireAfterMove::ChapterPivotEndTurn => AfterMove::ChapterPivotEndTurn,
        };
        Ok(ActiveMoveContext {
            target_player_id: self.target_player_id,
            controller_player_id: self.controller_player_id,
            steps_remaining: self.steps_remaining,
            after_move,
        })
    }
}

pub(super) fn format_source_key(src: PowerSourceKey) -> String {
    match src {
        PowerSourceKey::Played(id) => format!("played:{id}"),
        PowerSourceKey::Faith(id) => format!("faith:{id}"),
        PowerSourceKey::Wit(c) => format!("wit:{}", coord_key(c)),
        PowerSourceKey::Lust(id) => format!("lust:{id}"),
    }
}

pub(super) fn parse_source_key(s: &str) -> WasmResult<PowerSourceKey> {
    if let Some(rest) = s.strip_prefix("played:") {
        Ok(PowerSourceKey::Played(rest.parse().map_err(|_| {
            WasmError::Validation(format!("bad source {s}"))
        })?))
    } else if let Some(rest) = s.strip_prefix("faith:") {
        Ok(PowerSourceKey::Faith(rest.parse().map_err(|_| {
            WasmError::Validation(format!("bad source {s}"))
        })?))
    } else if let Some(rest) = s.strip_prefix("wit:") {
        Ok(PowerSourceKey::Wit(parse_coord_key(rest)?))
    } else if let Some(rest) = s.strip_prefix("lust:") {
        Ok(PowerSourceKey::Lust(rest.parse().map_err(|_| {
            WasmError::Validation(format!("bad source {s}"))
        })?))
    } else {
        Err(WasmError::Validation(format!(
            "unknown power source key: {s}"
        )))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
            chain_sources: p
                .chain_sources
                .iter()
                .map(|&s| format_source_key(s))
                .collect(),
            chain_powers,
            greed_depth: p.greed_depth,
        }
    }

    pub fn to_core(&self) -> WasmResult<PendingPowerContext> {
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireTurnResume {
    EndTurn,
    AfterPlayMove,
    #[serde(rename_all = "camelCase")]
    GreedFirstDraw {
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    GreedBonus {
        greed_depth: u8,
    },
    #[serde(rename_all = "camelCase")]
    LuckDraw {
        remaining: u8,
        is_greed_bonus: bool,
    },
    #[serde(rename_all = "camelCase")]
    PhilosophyDraw {
        is_greed_bonus: bool,
    },
}

impl WireTurnResume {
    pub const fn from_core(r: TurnResume) -> Self {
        match r {
            TurnResume::EndTurn => Self::EndTurn,
            TurnResume::AfterPlayMove => Self::AfterPlayMove,
            TurnResume::GreedFirstDraw { greed_depth } => Self::GreedFirstDraw { greed_depth },
            TurnResume::GreedBonus { greed_depth } => Self::GreedBonus { greed_depth },
            TurnResume::LuckDraw {
                remaining,
                is_greed_bonus,
            } => Self::LuckDraw {
                remaining,
                is_greed_bonus,
            },
            TurnResume::PhilosophyDraw { is_greed_bonus } => {
                Self::PhilosophyDraw { is_greed_bonus }
            }
        }
    }

    pub const fn to_core(&self) -> TurnResume {
        match *self {
            Self::EndTurn => TurnResume::EndTurn,
            Self::AfterPlayMove => TurnResume::AfterPlayMove,
            Self::GreedFirstDraw { greed_depth } => TurnResume::GreedFirstDraw { greed_depth },
            Self::GreedBonus { greed_depth } => TurnResume::GreedBonus { greed_depth },
            Self::LuckDraw {
                remaining,
                is_greed_bonus,
            } => TurnResume::LuckDraw {
                remaining,
                is_greed_bonus,
            },
            Self::PhilosophyDraw { is_greed_bonus } => {
                TurnResume::PhilosophyDraw { is_greed_bonus }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireGoalSwapResume {
    #[serde(rename_all = "camelCase")]
    VoidMove {
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    ChapterPivot,
    #[serde(rename_all = "camelCase")]
    Philosophy {
        is_greed_bonus: bool,
    },
}

impl WireGoalSwapResume {
    pub fn from_core(r: GoalSwapResume) -> Self {
        match r {
            GoalSwapResume::VoidMove { mv } => Self::VoidMove {
                mv: WireActiveMoveContext::from_core(mv),
            },
            GoalSwapResume::ChapterPivot => Self::ChapterPivot,
            GoalSwapResume::Philosophy { is_greed_bonus } => Self::Philosophy { is_greed_bonus },
        }
    }

    pub fn to_core(&self) -> WasmResult<GoalSwapResume> {
        Ok(match self {
            Self::VoidMove { mv } => GoalSwapResume::VoidMove { mv: mv.to_core()? },
            Self::ChapterPivot => GoalSwapResume::ChapterPivot,
            Self::Philosophy { is_greed_bonus } => GoalSwapResume::Philosophy {
                is_greed_bonus: *is_greed_bonus,
            },
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum WireGoalPickResume {
    #[serde(rename_all = "camelCase")]
    VoidMove {
        #[serde(rename = "move")]
        mv: WireActiveMoveContext,
    },
    #[serde(rename_all = "camelCase")]
    Philosophy { is_greed_bonus: bool },
}

impl WireGoalPickResume {
    pub fn from_core(r: GoalPickResume) -> Self {
        match r {
            GoalPickResume::VoidMove { mv } => Self::VoidMove {
                mv: WireActiveMoveContext::from_core(mv),
            },
            GoalPickResume::Philosophy { is_greed_bonus } => Self::Philosophy { is_greed_bonus },
        }
    }

    pub fn to_core(&self) -> WasmResult<GoalPickResume> {
        Ok(match self {
            Self::VoidMove { mv } => GoalPickResume::VoidMove { mv: mv.to_core()? },
            Self::Philosophy { is_greed_bonus } => GoalPickResume::Philosophy {
                is_greed_bonus: *is_greed_bonus,
            },
        })
    }
}
