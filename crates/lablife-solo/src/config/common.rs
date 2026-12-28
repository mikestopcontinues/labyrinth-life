use lablife_rules::hex::INFINITE_PLAYMAT_RADIUS;
use lablife_rules::types::{PlaymatRimMode, PlaymatSpec, TurnOrderMode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CharmCommandTreatment {
    VerbatimPawn,
    ModeVerb,
    CursedSelf,
    /// Unconfounded 120-card CRN control: keeps all 120 cards in the deck (identical shuffle!)
    /// while disabling `Charm` and `Command` power activation in `is_power_live`.
    DeadCharmCommand,
    StripDeck91,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErosionRule {
    None,
    WakeCollapse,
    RemoveGoalMatching,
    RemoveAnyUninhabited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DefenseSlot {
    Sanctuary,
    KnowHow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BoardGeometry {
    OpenTable,
    /// Pure 19-hex open-void arena (`playmat_spec = None` per H1: R=2 breaks R=3 rim math).
    ArenaR2,
    PlaymatR3Pm9,
    PlaymatR3Pm18,
}

impl BoardGeometry {
    #[inline]
    pub const fn board_radius_limit(self) -> Option<i16> {
        match self {
            Self::OpenTable => None,
            Self::ArenaR2 => Some(2),
            Self::PlaymatR3Pm9 | Self::PlaymatR3Pm18 => Some(INFINITE_PLAYMAT_RADIUS),
        }
    }

    #[inline]
    pub const fn playmat_spec(self) -> Option<PlaymatSpec> {
        match self {
            Self::OpenTable | Self::ArenaR2 => None,
            Self::PlaymatR3Pm9 => Some(PlaymatSpec {
                radius: INFINITE_PLAYMAT_RADIUS,
                rim_mode: PlaymatRimMode::Half9Loops,
            }),
            Self::PlaymatR3Pm18 => Some(PlaymatSpec {
                radius: INFINITE_PLAYMAT_RADIUS,
                rim_mode: PlaymatRimMode::Full18Loops,
            }),
        }
    }

    #[inline]
    pub const fn short_key(self) -> &'static str {
        match self {
            Self::OpenTable => "open",
            Self::ArenaR2 => "r2",
            Self::PlaymatR3Pm9 => "pm9",
            Self::PlaymatR3Pm18 => "pm18",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoloLuckMode {
    Draw2Keep3ReturnBottom,
    TopDeckPower,
    DiscardAndDraw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClockCoupling {
    DeckAsClock { deck_size: u8 },
    SeparateClock { clock_turns: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CommonSoloAxes {
    pub charm_command: CharmCommandTreatment,
    pub erosion: ErosionRule,
    pub defense_slot: DefenseSlot,
    pub board: BoardGeometry,
    pub greed_chain_limit: Option<u8>,
    pub luck_mode: SoloLuckMode,
    pub restless_labyrinth: bool,
    pub clock: ClockCoupling,
    pub turn_order: TurnOrderMode,
    pub starting_flower: bool,
}

impl CommonSoloAxes {
    pub const fn default_with_deck(deck_size: u8, charm_command: CharmCommandTreatment) -> Self {
        Self {
            charm_command,
            erosion: ErosionRule::None,
            defense_slot: DefenseSlot::Sanctuary,
            board: BoardGeometry::OpenTable,
            greed_chain_limit: Some(1),
            luck_mode: SoloLuckMode::Draw2Keep3ReturnBottom,
            restless_labyrinth: false,
            clock: ClockCoupling::DeckAsClock { deck_size },
            turn_order: TurnOrderMode::PlayThenMove,
            starting_flower: true,
        }
    }
}
