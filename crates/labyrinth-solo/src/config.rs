use labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS;
use labyrinth_rules::types::{PlaymatRimMode, PlaymatSpec, TurnOrderMode};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DualCadence {
    Both5,
    Both4,
    Alternate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HunterMotion {
    PathFollow { quiet_steps: u8, surge_steps: u8 },
    /// Moves 1 occupied hex toward Explorer every 2nd turn (0.5 hex/turn, Law #1).
    WallPhaseHalfPerTurn,
    /// Sims + Carbon High synthesis: slides 1 occupied hex toward Explorer whenever the player's
    /// turn is Loud (`turn_score_gained >= 1 || turn_loud`), eliminating even/odd turn memory.
    LoudTriggeredOneHex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StrikeSeverity {
    OneTorchMinus1,
    OneTorchBurn2Cards,
    InstantLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArithmeticSubMode {
    ExactTribute,
    ContradictionRotate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverpayPenalty {
    OneLife,
    InstantLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArithmeticPhilosophyMode {
    SwapWithHandKeepCount,
    PermuteTwoContractsKeepCounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeistSubMode {
    HaulExtraction,
    AbyssalWager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CasingBonus {
    Reveal2Pick1,
    PeekTop2Reorder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExtractionZone {
    VoidLeap,
    OriginReturn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RivalMotion {
    Bounce,
    Cycle,
    DoubleOnSteal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RivalSanctuaryMode {
    Embargo,
    Freeze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FerryValidation {
    EitherPower,
    BothPowersAnyOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NextDestRule {
    MandatoryPlacement,
    FarthestPlacementThisTurn,
    PreviousTurnPlacement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GateRing {
    /// Pairwise distance 4 -> min closed loop 12 hexes.
    Radius2,
    /// Ring-2 side midpoints `(2,-1), (-1,2), (-1,-1)` -> pairwise d=3, min closed loop 9 hexes.
    Radius2Midpoints,
    /// Pairwise distance 6 -> min closed loop 18 hexes (requires 3 connecting arms at R=2).
    Radius3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OuroborosReward {
    FreeRotate60,
    FreeRotateAny,
    Draw1Discard1,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "archetype", rename_all = "kebab-case")]
pub enum SoloArchetypeConfig {
    TheOtherYou {
        tether_radius: Option<u8>,
        max_sync_gap: Option<u8>,
        cadence: DualCadence,
        goal_entries_to_bank: u8,
        goal_quota_each: u8,
        lives: u8,
    },
    ShadowHunt {
        hunter_count: u8,
        hunter_motion: HunterMotion,
        hunger_ambush: bool,
        strike_severity: StrikeSeverity,
        torches: u8,
        target_points: i16,
        goal_entries_to_bank: u8,
    },
    DevilsArithmetic {
        sub_mode: ArithmeticSubMode,
        tribute_split: [u8; 3],
        overpay_penalty: OverpayPenalty,
        lives: u8,
        philosophy_mode: ArithmeticPhilosophyMode,
        contradiction_target: u8,
    },
    NoHonorAmongThieves {
        sub_mode: HeistSubMode,
        bank_target: u8,
        escapes: u8,
        lives: u8,
        casing_bonus: CasingBonus,
        extraction_zone: ExtractionZone,
    },
    UsurpersWake {
        market_width: u8,
        rival_motion: RivalMotion,
        claim_cap_per_turn: Option<u8>,
        rival_sanctuary: RivalSanctuaryMode,
        net_target: i16,
    },
    TheFerryman {
        min_separation: i16,
        validation: FerryValidation,
        next_destination: NextDestRule,
        delivery_quota: u8,
        travel_allowance: u8,
    },
    OuroborosHex {
        gate_ring: GateRing,
        max_circuit_cards: u8,
        goal_match_reward: OuroborosReward,
        filter_single_exit_gates: bool,
        allow_single_non_gate_revisit: bool,
        lives: u8,
    },
}

impl SoloArchetypeConfig {
    #[inline]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::TheOtherYou { .. } => "the-other-you",
            Self::ShadowHunt { .. } => "shadow-hunt",
            Self::DevilsArithmetic { .. } => "devils-arithmetic",
            Self::NoHonorAmongThieves { .. } => "no-honor-among-thieves",
            Self::UsurpersWake { .. } => "usurpers-wake",
            Self::TheFerryman { .. } => "the-ferryman",
            Self::OuroborosHex { .. } => "ouroboros-hex",
        }
    }

    #[inline]
    pub const fn supports_verbatim_pawn(&self) -> bool {
        matches!(self, Self::TheOtherYou { .. } | Self::ShadowHunt { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoloConfig {
    pub label: String,
    pub is_control: bool,
    pub common: CommonSoloAxes,
    pub archetype: SoloArchetypeConfig,
}

impl SoloConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.common.charm_command == CharmCommandTreatment::VerbatimPawn
            && !self.archetype.supports_verbatim_pawn()
        {
            return Err(format!(
                "VerbatimPawn Charm/Command requires a board-pawn archetype, not '{}'",
                self.archetype.key()
            ));
        }

        match self.common.clock {
            ClockCoupling::DeckAsClock { deck_size } => {
                if deck_size < 6 {
                    return Err(format!("deck_size must be >= 6, got {deck_size}"));
                }
            }
            ClockCoupling::SeparateClock { clock_turns } => {
                if clock_turns < 4 {
                    return Err(format!("clock_turns must be >= 4, got {clock_turns}"));
                }
            }
        }

        match &self.archetype {
            SoloArchetypeConfig::TheOtherYou {
                goal_entries_to_bank,
                goal_quota_each,
                lives,
                ..
            } => {
                if *goal_entries_to_bank == 0 || *goal_quota_each == 0 || *lives == 0 {
                    return Err("TheOtherYou entries, quota, and lives must be >= 1".into());
                }
            }
            SoloArchetypeConfig::ShadowHunt {
                hunter_count,
                hunter_motion,
                torches,
                target_points,
                goal_entries_to_bank,
                ..
            } => {
                if !matches!(hunter_count, 1 | 2) {
                    return Err(format!("hunter_count must be 1 or 2, got {hunter_count}"));
                }
                if let HunterMotion::PathFollow {
                    quiet_steps,
                    surge_steps,
                } = hunter_motion
                    && (*quiet_steps == 0 || *surge_steps == 0)
                {
                    return Err("PathFollow steps must be >= 1".into());
                }
                if *torches == 0 || *target_points <= 0 || *goal_entries_to_bank == 0 {
                    return Err("ShadowHunt torches, target_points, and entries must be >= 1".into());
                }
            }
            SoloArchetypeConfig::DevilsArithmetic {
                tribute_split,
                lives,
                contradiction_target,
                ..
            } => {
                if tribute_split.contains(&0) || *lives == 0 || *contradiction_target == 0 {
                    return Err("DevilsArithmetic tribute counts, lives, and target must be >= 1".into());
                }
            }
            SoloArchetypeConfig::NoHonorAmongThieves {
                bank_target,
                escapes,
                lives,
                ..
            } => {
                if *bank_target == 0 || *escapes == 0 || *lives == 0 {
                    return Err("NoHonorAmongThieves bank_target, escapes, and lives must be >= 1".into());
                }
            }
            SoloArchetypeConfig::UsurpersWake {
                market_width,
                net_target,
                ..
            } => {
                if !matches!(market_width, 2..=4) {
                    return Err(format!("market_width must be 2..=4, got {market_width}"));
                }
                if *net_target <= 0 {
                    return Err("UsurpersWake net_target must be >= 1".into());
                }
            }
            SoloArchetypeConfig::TheFerryman {
                min_separation,
                delivery_quota,
                travel_allowance,
                ..
            } => {
                if *min_separation < 1 || *delivery_quota == 0 || *travel_allowance == 0 {
                    return Err("TheFerryman separation, quota, and allowance must be >= 1".into());
                }
            }
            SoloArchetypeConfig::OuroborosHex {
                gate_ring,
                max_circuit_cards,
                filter_single_exit_gates,
                allow_single_non_gate_revisit,
                lives,
                ..
            } => {
                if *lives == 0 {
                    return Err("OuroborosHex lives must be >= 1".into());
                }
                if *gate_ring == GateRing::Radius3 && self.common.board == BoardGeometry::ArenaR2 {
                    return Err("OuroborosHex Radius3 Gates cannot fit inside ArenaR2".into());
                }
                if !filter_single_exit_gates && !allow_single_non_gate_revisit {
                    return Err(
                        "OuroborosHex without 1-exit Gate filtering requires allow_single_non_gate_revisit".into(),
                    );
                }
                let min_closed_walk: u8 = match (gate_ring, allow_single_non_gate_revisit) {
                    (GateRing::Radius2Midpoints, false) => 9,
                    (GateRing::Radius2Midpoints, true) => 8,
                    (GateRing::Radius2, false) => 12,
                    (GateRing::Radius2, true) => 11,
                    (GateRing::Radius3, false) => 18,
                    (GateRing::Radius3, true) => 17,
                };
                if *max_circuit_cards < min_closed_walk {
                    return Err(format!(
                        "OuroborosHex max_circuit_cards={max_circuit_cards} violates triangle inequality (min {min_closed_walk})"
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn config_id(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let canonical = format!("{:?}|{:?}", self.common, self.archetype);
        for b in canonical.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{}-{h:016x}", self.archetype.key())
    }

    // ---- Canonical Baseline Constructors for All 7 Archetypes ----

    pub fn other_you_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(38, CharmCommandTreatment::VerbatimPawn);
        common.restless_labyrinth = true;
        Self {
            label: "other-you/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::TheOtherYou {
                tether_radius: Some(4),
                max_sync_gap: Some(1),
                cadence: DualCadence::Both5,
                goal_entries_to_bank: 3,
                goal_quota_each: 5,
                lives: 3,
            },
        }
    }

    pub fn shadow_hunt_baseline() -> Self {
        let common = CommonSoloAxes::default_with_deck(36, CharmCommandTreatment::VerbatimPawn);
        Self {
            label: "shadow-hunt/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::ShadowHunt {
                hunter_count: 1,
                hunter_motion: HunterMotion::PathFollow {
                    quiet_steps: 3,
                    surge_steps: 5,
                },
                hunger_ambush: true,
                strike_severity: StrikeSeverity::OneTorchMinus1,
                torches: 3,
                target_points: 18,
                goal_entries_to_bank: 3,
            },
        }
    }

    pub fn devils_arithmetic_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(30, CharmCommandTreatment::ModeVerb);
        common.erosion = ErosionRule::WakeCollapse;
        Self {
            label: "devils-arithmetic/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::DevilsArithmetic {
                sub_mode: ArithmeticSubMode::ExactTribute,
                tribute_split: [3, 4, 5],
                overpay_penalty: OverpayPenalty::OneLife,
                lives: 3,
                philosophy_mode: ArithmeticPhilosophyMode::SwapWithHandKeepCount,
                contradiction_target: 4,
            },
        }
    }

    pub fn no_honor_baseline() -> Self {
        let common = CommonSoloAxes::default_with_deck(32, CharmCommandTreatment::ModeVerb);
        Self {
            label: "no-honor/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::NoHonorAmongThieves {
                sub_mode: HeistSubMode::HaulExtraction,
                bank_target: 8,
                escapes: 3,
                lives: 2,
                casing_bonus: CasingBonus::Reveal2Pick1,
                extraction_zone: ExtractionZone::VoidLeap,
            },
        }
    }

    pub fn usurpers_wake_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(48, CharmCommandTreatment::ModeVerb);
        common.erosion = ErosionRule::WakeCollapse;
        Self {
            label: "usurpers-wake/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::UsurpersWake {
                market_width: 3,
                rival_motion: RivalMotion::Bounce,
                claim_cap_per_turn: Some(2),
                rival_sanctuary: RivalSanctuaryMode::Embargo,
                net_target: 10,
            },
        }
    }

    pub fn ferryman_baseline() -> Self {
        let common = CommonSoloAxes::default_with_deck(36, CharmCommandTreatment::ModeVerb);
        Self {
            label: "ferryman/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::TheFerryman {
                min_separation: 2,
                validation: FerryValidation::EitherPower,
                next_destination: NextDestRule::MandatoryPlacement,
                delivery_quota: 4,
                travel_allowance: 6,
            },
        }
    }

    pub fn ouroboros_baseline() -> Self {
        let common = CommonSoloAxes::default_with_deck(36, CharmCommandTreatment::ModeVerb);
        Self {
            label: "ouroboros/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::OuroborosHex {
                gate_ring: GateRing::Radius2,
                max_circuit_cards: 14,
                goal_match_reward: OuroborosReward::FreeRotate60,
                filter_single_exit_gates: true,
                allow_single_non_gate_revisit: false,
                lives: 2,
            },
        }
    }
}
