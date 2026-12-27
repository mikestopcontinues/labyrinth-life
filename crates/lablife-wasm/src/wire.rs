use lablife_core::{
    CardId, DeckCard, DeckGenerationConfig, EdgeIdx, Portal, TileLoop, TileType,
};
use lablife_rules::types::{
    ActiveMoveContext, AfterMove, AvatarAbility, BoardModifyScope, CardDef, ChaptersMode,
    CommandMode, ConnectivityMode, DeadlockMode, DeckExhaustionMode, DevianceMode,
    ExhaustionChoice, ExhaustionResume, ExplorerState, Facing, FreshHexMode, GameAction,
    GameOverReason, GamePhase, GameState, GameTelemetry, GoalSwapMode, GoalSwapSource,
    HazardMoveMode, HexCoord, KnowHowMode, LuckMode, OverdriveMode, PendingPowerContext,
    PlacedCard, PlacementOverflowMode, PlayerId, PlayerState, PlaymatRimMode, Power,
    PowerChainMode, PowerSourceKey, RulesetConfig, SanctuaryMode, SideHustleMode, StealthScoring,
    TilePos, TurnOrderChoice, TurnOrderMode, VoidBehavior, VoidOnEmptyDeck,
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
            world_edge: self.world_edge,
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

    pub fn to_core(&self) -> PlacedCard {
        PlacedCard {
            card_id: self.card_id,
            coord: self.coord,
            rotation: self.rotation,
            under_stack: if self.under_stack.is_empty() {
                None
            } else {
                Some(Box::new(self.under_stack.clone()))
            },
        }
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
fn default_luck_draw_count() -> u8 { 3 }
fn default_turn_order_mode() -> TurnOrderMode { TurnOrderMode::MoveThenPlay }
fn default_board_modify_scope() -> BoardModifyScope { BoardModifyScope::AnyBoard }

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

fn default_playmat_rim_mode() -> PlaymatRimMode {
    PlaymatRimMode::Full18Loops
}

fn default_overdrive_mode() -> OverdriveMode {
    OverdriveMode::None
}

fn default_deviance_mode() -> DevianceMode {
    DevianceMode::SwapCards
}

fn default_know_how_mode() -> KnowHowMode {
    KnowHowMode::RemoveOnly
}

fn default_sanctuary_mode() -> SanctuaryMode {
    SanctuaryMode::SelfOrPerimeter
}

fn default_luck_mode() -> LuckMode {
    LuckMode::DiscardAndDraw
}

fn default_command_mode() -> CommandMode {
    CommandMode::Canonical
}

fn default_void_behavior() -> VoidBehavior {
    VoidBehavior::ReplaceGoal
}

fn default_hazard_move_mode() -> HazardMoveMode {
    HazardMoveMode::StopOnHazard
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireRulesetConfig {
    pub id: String,
    pub name: String,
    pub description: String,
    pub command_steps: u8,
    pub match_points: i16,
    pub mismatch_points: i16,
    pub dead_end_penalty: i16,
    #[serde(default)]
    pub void_points: i16,
    pub allow_negative_scores: bool,
    pub initial_hand_size: u8,
    #[serde(default = "default_luck_draw_count")]
    pub luck_draw_count: u8,
    pub target_points_by_player_count: BTreeMap<String, i16>,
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
    #[serde(default = "default_playmat_rim_mode")]
    pub playmat_rim_mode: PlaymatRimMode,
    #[serde(default = "default_overdrive_mode")]
    pub overdrive_mode: OverdriveMode,
    #[serde(default = "default_deviance_mode")]
    pub deviance_mode: DevianceMode,
    #[serde(default = "default_know_how_mode")]
    pub know_how_mode: KnowHowMode,
    #[serde(default = "default_sanctuary_mode")]
    pub sanctuary_mode: SanctuaryMode,
    #[serde(default = "default_luck_mode")]
    pub luck_mode: LuckMode,
    #[serde(default = "default_command_mode")]
    pub command_mode: CommandMode,
    #[serde(default = "default_void_behavior")]
    pub void_behavior: VoidBehavior,
    #[serde(default = "default_hazard_move_mode")]
    pub hazard_move_mode: HazardMoveMode,
    pub board_radius_limit: Option<i16>,
    pub disabled_powers: Vec<Power>,
    #[serde(default = "default_turn_order_mode")]
    pub turn_order_mode: TurnOrderMode,
    #[serde(default = "default_board_modify_scope")]
    pub board_modify_scope: BoardModifyScope,
    #[serde(default = "default_board_modify_scope")]
    pub placement_scope: BoardModifyScope,
    #[serde(default)]
    pub sabotage_cooldown_turns: u8,
    #[serde(default)]
    pub avatar_single_power_goal: bool,
    #[serde(default)]
    pub avatar_ability_charges: u8,
    #[serde(default)]
    pub optional_power: bool,
    #[serde(default)]
    pub fresh_hex_mode: FreshHexMode,
    #[serde(default)]
    pub goal_swap_mode: GoalSwapMode,
    #[serde(default)]
    pub greed_reinvention: bool,
    #[serde(default)]
    pub chapters_mode: ChaptersMode,
    #[serde(default)]
    pub side_hustle_mode: SideHustleMode,
    #[serde(default)]
    pub last_lap_finale: bool,
    #[serde(default)]
    pub mid_stride_play: bool,
}

impl WireRulesetConfig {
    pub fn to_core(&self) -> RulesetConfig {
        let mut disabled_mask = 0u16;
        for &p in &self.disabled_powers {
            disabled_mask |= p.bit();
        }
        RulesetConfig {
            command_steps: self.command_steps,
            match_points: self.match_points,
            mismatch_points: self.mismatch_points,
            dead_end_penalty: self.dead_end_penalty,
            void_points: self.void_points,
            allow_negative_scores: self.allow_negative_scores,
            initial_hand_size: self.initial_hand_size,
            luck_draw_count: self.luck_draw_count,
            connectivity_mode: self.connectivity_mode,
            reorient_must_flip: self.reorient_must_flip,
            power_chain_mode: self.power_chain_mode,
            max_chain_depth: self.max_chain_depth,
            command_can_win_on_other_turn: self.command_can_win_on_other_turn,
            stealth_scoring: self.stealth_scoring,
            stealth_allow_revisit_card: self.stealth_allow_revisit_card,
            deck_exhaustion_mode: self.deck_exhaustion_mode,
            void_on_empty_deck: self.void_on_empty_deck,
            greed_chain_limit: self.greed_chain_limit,
            deadlock_mode: self.deadlock_mode,
            placement_overflow_mode: self.placement_overflow_mode,
            infinite_playmat: self.infinite_playmat,
            playmat_rim_mode: self.playmat_rim_mode,
            overdrive_mode: self.overdrive_mode,
            deviance_mode: self.deviance_mode,
            know_how_mode: self.know_how_mode,
            sanctuary_mode: self.sanctuary_mode,
            luck_mode: self.luck_mode,
            command_mode: self.command_mode,
            void_behavior: self.void_behavior,
            hazard_move_mode: self.hazard_move_mode,
            board_radius_limit: self.board_radius_limit,
            disabled_powers_mask: disabled_mask,
            turn_order_mode: self.turn_order_mode,
            board_modify_scope: self.board_modify_scope,
            placement_scope: self.placement_scope,
            sabotage_cooldown_turns: self.sabotage_cooldown_turns,
            avatar_single_power_goal: self.avatar_single_power_goal,
            avatar_ability_charges: self.avatar_ability_charges,
            optional_power: self.optional_power,
            fresh_hex_mode: self.fresh_hex_mode,
            goal_swap_mode: self.goal_swap_mode,
            greed_reinvention: self.greed_reinvention,
            chapters_mode: self.chapters_mode,
            side_hustle_mode: self.side_hustle_mode,
            last_lap_finale: self.last_lap_finale,
            mid_stride_play: self.mid_stride_play,
        }
    }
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
            Self::SetupGoal { card_id } => GameAction::SetupGoal { card_id: *card_id },
            Self::SetupPlace { card_id, coord, rotation } => GameAction::SetupPlace {
                card_id: *card_id,
                coord: *coord,
                rotation: *rotation,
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
                card_id: *card_id,
            },
            Self::PlayCard { card_id, coord, rotation } => GameAction::PlayCard {
                card_id: *card_id,
                coord: *coord,
                rotation: *rotation,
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
                rotation: *rotation,
            },
            Self::PowerBrawn { from_key, to_coord, rotation } => GameAction::PowerBrawn {
                from: parse_coord_key(from_key)?,
                to: *to_coord,
                rotation: *rotation,
            },
            Self::PowerDeviance { key_a, key_b, rotation_a, rotation_b } => {
                GameAction::PowerDeviance {
                    coord_a: parse_coord_key(key_a)?,
                    coord_b: parse_coord_key(key_b)?,
                    rotation_a: *rotation_a,
                    rotation_b: *rotation_b,
                }
            }
            Self::PowerCreativity { hand_card_id, target_key, rotation } => {
                GameAction::PowerCreativity {
                    hand_card_id: *hand_card_id,
                    target: parse_coord_key(target_key)?,
                    rotation: *rotation,
                }
            }
            Self::PowerKnowHow { card_key } => GameAction::PowerKnowHow {
                coord: parse_coord_key(card_key)?,
            },
            Self::PowerSanctuary { protect_perimeter } => GameAction::PowerSanctuary {
                protect_perimeter: *protect_perimeter,
            },
            Self::PowerLuck => GameAction::PowerLuck,
            Self::PowerPhilosophy { new_goal_card_id } => GameAction::PowerPhilosophy {
                new_goal_card_id: *new_goal_card_id,
            },
            Self::PowerFaith { power } => GameAction::PowerFaith { power: *power },
            Self::PowerWit { power } => GameAction::PowerWit { power: *power },
            Self::PowerGreed => GameAction::PowerGreed,
            Self::PowerLust { hand_card_id, power } => GameAction::PowerLust {
                hand_card_id: *hand_card_id,
                power: *power,
            },
            Self::DiscardHandCard { card_id } => GameAction::DiscardHandCard { card_id: *card_id },
            Self::ChooseExhaustion { mode } => GameAction::ChooseExhaustion {
                mode: match mode {
                    WireExhaustionModeChoice::SuddenDeath => ExhaustionChoice::SuddenDeath,
                    WireExhaustionModeChoice::Armageddon => ExhaustionChoice::Armageddon,
                },
            },
            Self::GreedReinventGoal { card_id } => GameAction::GreedReinventGoal {
                card_id: *card_id,
            },
            Self::PauseMoveToPlay => GameAction::PauseMoveToPlay,
        })
    }
}

pub fn wire_cards_to_slice(cards_by_id: &BTreeMap<String, WireCardDef>) -> Result<Arc<[CardDef]>, String> {
    let max_id = cards_by_id.values().map(|c| c.id).max().unwrap_or(0);
    let mut vec = Vec::with_capacity(max_id as usize);
    for id in 1u16..=max_id {
        let key = id.to_string();
        if let Some(wc) = cards_by_id.get(&key) {
            let p0 = Power::from_id(&wc.powers[0])
                .ok_or_else(|| format!("Unknown power ID '{}' on card {}", wc.powers[0], wc.id))?;
            let p1 = Power::from_id(&wc.powers[1])
                .ok_or_else(|| format!("Unknown power ID '{}' on card {}", wc.powers[1], wc.id))?;
            vec.push(CardDef {
                id: wc.id,
                powers: [p0, p1],
                tiles: wc.tiles,
            });
        } else {
            vec.push(CardDef {
                id,
                powers: [Power::Deviance, Power::Charm],
                tiles: [TileType::Wall; 6],
            });
        }
    }
    Ok(Arc::from(vec))
}

pub fn wire_board_to_core(
    board: &BTreeMap<String, WirePlacedCard>,
) -> Result<lablife_rules::BoardMap, String> {
    let mut out = lablife_rules::BoardMap::with_capacity(board.len());
    for (k, v) in board {
        let coord = parse_coord_key(k)?;
        out.insert(coord, v.to_core());
    }
    Ok(out)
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
    Ok(GameState {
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
        final_round_triggered: ws.final_round_triggered,
        side_hustle_followup: ws.side_hustle_followup,
        paused_move: ws.paused_move.as_ref().map(WireActiveMoveContext::to_core),
        deferred_greed_depth: ws.deferred_greed_depth,
        phase,
        telemetry,
    })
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
            let (name, control, color) = &player_meta[i];
            WirePlayerState {
                id: p.id,
                name: name.clone(),
                control: control.clone(),
                color: color.clone(),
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
                        format!("{} reached {} points (target {}).", p.name, p.score, core.target_points)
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
        turn_scored_coords: core.turn_scored_coords.clone(),
        final_round_triggered: core.final_round_triggered,
        side_hustle_followup: core.side_hustle_followup,
        paused_move: core.paused_move.map(WireActiveMoveContext::from_core),
        deferred_greed_depth: core.deferred_greed_depth,
        phase,
        events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_rules::types::OverdriveMode;

    fn sample_wire_state(overdrive_mode: OverdriveMode, reshuffles: u32) -> WireGameState {
        let mut core_rs = RulesetConfig::canonical();
        core_rs.overdrive_mode = overdrive_mode;
        let mut core = lablife_rules::engine::create_game("wire-test-seed", 2, 10, core_rs, None)
            .expect("create_game");
        core.telemetry.reshuffles = reshuffles;
        let cards_by_id: BTreeMap<String, WireCardDef> = core
            .cards
            .iter()
            .map(|c| (c.id.to_string(), WireCardDef::from(c)))
            .collect();
        let player_meta = vec![
            ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
            ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
        ];
        let mut wire_rs: WireRulesetConfig = serde_json::from_str(
            r#"{
              "id": "test",
              "name": "Test",
              "description": "Test",
              "commandSteps": 5,
              "matchPoints": 2,
              "mismatchPoints": -1,
              "deadEndPenalty": -1,
              "allowNegativeScores": false,
              "initialHandSize": 5,
              "targetPointsByPlayerCount": { "2": 10 },
              "connectivityMode": "touched-only",
              "reorientMustFlip": true,
              "powerChainMode": "no-repeat-power",
              "commandCanWinOnOtherTurn": true,
              "stealthScoring": "all-entered",
              "stealthAllowRevisitCard": true,
              "deckExhaustionMode": "reshuffle-then-sudden-death",
              "voidOnEmptyDeck": "keep-goal",
              "deadlockMode": "draw-tie",
              "placementOverflowMode": "replace-to-discard",
              "infinitePlaymat": false,
              "disabledPowers": []
            }"#,
        )
        .expect("wire ruleset json");
        wire_rs.overdrive_mode = overdrive_mode;
        core_state_to_wire(&core, "seed".to_owned(), wire_rs, &player_meta, cards_by_id, Vec::new())
    }

    #[test]
    fn wire_round_trip_preserves_reshuffles_for_overdrive_mode() {
        let ws = sample_wire_state(OverdriveMode::BonusMatchPoint, 1);
        assert_eq!(ws.reshuffles, 1);
        let json = serde_json::to_string(&ws).expect("serialize");
        let parsed: WireGameState = serde_json::from_str(&json).expect("deserialize");
        let core = wire_state_to_core(&parsed).expect("to_core");
        assert_eq!(core.telemetry.reshuffles, 1);
        assert!(core.is_overdrive_active());
        assert_eq!(core.effective_match_points(), 3);

        let ws_lower = sample_wire_state(OverdriveMode::LowerTargetByTwo, 2);
        let core_lower = wire_state_to_core(&ws_lower).expect("to_core");
        assert!(core_lower.is_overdrive_active());
        assert_eq!(core_lower.effective_target_points(), 8);
    }

    #[test]
    fn wire_round_trip_preserves_game_over_reason_kind() {
        for reason in [
            GameOverReason::TargetReached,
            GameOverReason::SuddenDeathEnded,
            GameOverReason::DrawExhausted,
            GameOverReason::DeadlockTie,
        ] {
            let mut ws = sample_wire_state(OverdriveMode::None, 0);
            let mut core = wire_state_to_core(&ws).expect("to_core");
            core.phase = GamePhase::GameOver {
                winner_ids: vec![0],
                reason,
            };
            let player_meta = vec![
                ("P1".to_owned(), "human".to_owned(), "#e05347".to_owned()),
                ("P2".to_owned(), "human".to_owned(), "#0f9aa8".to_owned()),
            ];
            ws = core_state_to_wire(
                &core,
                ws.seed,
                ws.ruleset,
                &player_meta,
                ws.cards_by_id,
                Vec::new(),
            );
            let restored = wire_state_to_core(&ws).expect("restore");
            assert_eq!(
                restored.phase,
                GamePhase::GameOver {
                    winner_ids: vec![0],
                    reason,
                }
            );
        }
    }
}
