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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OtherYouSynergy {
    #[default]
    None,
    /// Helium OY-B: at distance 2–3 (`In Band`), Twins share each other's active Goals!
    HarmonicOrbit,
    /// Astra Y2 + Claude O3: both Twins hitting this turn in tether heals +1 Life;
    /// simultaneous Tandem Bank at full Lives starts new Goals with +1 hit!
    InHarmony,
    /// Grok O2: ending In Band (`dist 2–3`) after `CHARM`/`COMMAND` while non-lead occupies
    /// a hex matching its own Goal scores +1 resonance hit (+1 Life on In-Band double bank).
    BandEcho,
    /// Wave-4 O2 (`CrossTwinResonance`): `HarmonicOrbit` (dist 2–3 shared Goals) PLUS triggering a
    /// Power matching the OTHER Twin's active Goal card while in Harmonic Orbit grants +1 bonus hit
    /// (max 1/turn) — ZERO Mentor side card!
    CrossTwinResonance,
    /// Wave-4 O3 (`TwinSightline`): `EitherWay` unbroken straight Sightline along either Twin's
    /// physical facing arrow shares Goals (ZERO hex distance counting!), plus Eye Contact
    /// (both Twins in each other's Sightlines!) grants +1 bonus hit (max 1/turn)!
    TwinSightline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TwinCollisionRule {
    #[default]
    LoseLife,
    /// Claude O2: stepping onto sibling's hex swaps active Goal cards once/turn (no Life lost).
    SwapGoals,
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
    /// Wave-4 S1a: slides 1 occupied hex toward Explorer at end of EVERY turn unless stunned or `COMMANDed`.
    AlwaysOneHexToward,
    /// Wave-4 S1b: slides 1 occupied hex toward Explorer iff `turn_score_gained >= 1` (zero Stalker card / Loud lookup!).
    ScoreTriggeredOneHex,
    /// Wave-4.5 Zero-BFS Clockwork Hunter: steps 1 occupied hex forward along its Gaze arrow;
    /// if facing empty table (or blocked by another Hunter), pivots clockwise to the occupied
    /// neighbor minimizing hex distance to Explorer (ties CW from Gaze arrow) and steps there!
    ClockworkPursue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HunterRelocation {
    #[default]
    Farthest,
    /// Closest occupied uninhabited hex with `dist >= 3` (fallback farthest if radius < 3).
    ClosestMinDist3,
    /// Claude S1: Hunter stays put (bouncing off Explorer's hex if co-located) and skips 1 turn.
    StayPutStun1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ShadowPredatorMode {
    #[default]
    Classic,
    /// Astra S1: after Loud slide, Hunter also strikes if adjacent to Explorer on a hex scored this turn.
    BloodScent,
    /// Astra S1 + Helium SH-B: Blood Scent + Quiet turns prowl 1 hex toward nearest Goal-matching hex.
    BloodScentGoalProwl,
    /// Claude S1: physical pawn arrow defines straight contiguous occupied-hex LOS kill line!
    TheGaze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StrikeSeverity {
    /// Cozy Rung 1: lose 1 Torch only (zero point loss, zero deck card burn).
    OneTorchOnly,
    OneTorchMinus1,
    /// Wave-3 Night Watch: lose 1 Torch and burn 1 top Solo Draw Deck card.
    OneTorchBurn1Card,
    OneTorchBurn2Cards,
    InstantLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum StalkerBountyMode {
    #[default]
    None,
    /// Any bank of a Stalker-matching open Goal pays +1 bonus and counts as Loud.
    AnyBank,
    /// Astra/Helium purity: a Stalker-matching open Goal pays +1 ONLY when banked with a Dare!
    DareOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RivalBoardMode {
    #[default]
    OffBoardMarket,
    /// Wave-3 On-Maze Rival: step 1 occupied hex along arrow toward nearest Obsessed/Contract hex,
    /// else rotate 60° toward it (turning consumes its entire turn!).
    HexArrowSeek,
    /// Wave-3 Zero-Pathfinding Clockwork Automa: step 1 occupied hex straight if open, else rotate 60° CW.
    ClockworkStep,
    /// Wave-3.5 Zero-BFS Fast Clockwork: step 1 occupied hex straight ahead (turning CW to first
    /// open occupied hex and stepping in the SAME turn if blocked & not CHARM-locked); if facing
    /// empty table after stepping, re-aim CW down the next interior corridor (`pick_vista_cw`).
    ClockworkAdvance,
    /// Wave-3.5 Fast BFS Control: snap straight to optimal shortest-path edge & step 1 hex in the
    /// SAME turn (with post-step `pick_vista_cw` if facing void; respects CHARM edge-lock stall).
    HexArrowSeekFast,
    /// Wave-4 R3 (`Wake` GapPause): like `ClockworkAdvance`, EXCEPT when `fwd` is an empty gap/rim
    /// (not merely blocked by Explorer), Auditor spends its turn rotating CW (`pick_vista_cw`) without stepping!
    ClockworkAdvanceGapPause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PatronMotion {
    #[default]
    /// Helium Lighthouse Sweep: Patron rotates 60° CW at end of turn (unless CHARM-locked or Sanctuary Hold Pose).
    Rotate60Cw,
    /// Astra "Next Exhibit, Please!": static camera that spins 180° away immediately after every scored photo.
    TurnAwayOnScore,
    /// Astra Cross-Pollination Bet ("Celebrity Photographer"): steps 1 occupied hex forward along arrow,
    /// else rotates CW to the next occupied neighbor edge.
    WanderingCelebrity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PatronScoring {
    #[default]
    /// Portrait (`dist == 1`) = +1 pt; Grand Vista (`dist >= 2`) = +2 pt inside Patron Sightline.
    StrictSightline,
    /// Same as `StrictSightline`, plus +3 pt Masterpiece if Explorer + Patron hexes jointly cover both printed Powers!
    DualLens,
    /// Wave-4 P3 (**Panorama**): score `+min(dist, cap)` Points per unbroken Sightline hex (zero Taste card!).
    DistanceScaled { cap: u8 },
    /// Wave-4 Wildcard B (**Sleepwalker's Lantern**): Explorer shines the unbroken Sightline;
    /// Clockwork Sleepwalker scores open Commissions it lands on inside Explorer's beam (`+1` at d1, `+2` at d>=2)!
    ReverseLantern,
}

const fn default_follow_steps_5() -> u8 {
    5
}

const fn default_open_goal_count_1() -> u8 {
    1
}

const fn default_one_u8() -> u8 {
    1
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
    /// Claude D3 + Grok D1: overpaying a sealed Contract moves 1 top deck card onto its stack (+1, no Life lost).
    SoftReopen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ArithmeticContractLaw {
    #[default]
    Standard,
    /// Astra D1: reducing a Contract to 1 Tribute rotates it 60° so ONLY its OTHER printed Power can seal it!
    FinePrint,
    /// Helium DA-B + Claude D2: may only seal (`1 -> 0`) slot `i` if all slots `j < i` are already sealed (L->R cascade).
    AscendingSeal,
    /// Grok D1: among matching open Contracts on entry, ONLY the lowest stack(s) pay (cap 2 stacks/entry).
    LowestMonopoly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ArithmeticVerbSet {
    #[default]
    LegacySwapAndSplit,
    /// Sims/Helium/Claude/Grok: `CHARM` = Mute 1 Contract this turn; `COMMAND` = Swap 2 Contract cards keeping stacks.
    MuteAndSwapContracts,
    /// Astra D2: `CHARM` = Rotate/Lock 1 Contract to 1 printed Power (persists for Fine Print); `COMMAND` = Transfer 1 Tribute card.
    LockPowerAndTransferTribute,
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
    /// Wave-4 Wildcard A (**Double-Cross Heist**): 2-pawn verbatim `CHARM`/`COMMAND` push-your-luck
    /// Satchel (`1->+1, 2->+3, 3+->+6`) vs Clockwork Watchman Spotlight confiscation (zero Lives!).
    WatchmanSpotlight,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum UsurperObsession {
    #[default]
    None,
    /// Claude U1: top card of Rival's stolen pile IS Usurper's face (initial reserve face); matching refill telegraphs jump.
    LivingObsession,
    /// Astra U1 + Helium UW-A + Sims persistent boss: fixed reserve Persona; denying matching Rival slot stuns Rival 1 turn;
    /// after collection, if exactly 1 remaining open slot matches Persona, Rival slides there!
    FixedRedirectDenyStun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum UsurperCoupRule {
    #[default]
    None,
    /// Symmetric 2-clause Coup: instant win if `net >= target && lead >= margin` (symmetric Rival defeat).
    SimpleCoup { target: i16, margin: i16 },
    /// Astra U2: instant win if `net >= target && lead >= margin && denied_rival_this_turn` (symmetric Rival defeat).
    DenialCoup { target: i16, margin: i16 },
    /// Grok U3: instant win/loss if same side leads by `>= margin` for `turns` consecutive end-of-turns.
    ConfirmedMargin { margin: i16, turns: u8 },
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
        #[serde(default)]
        choose_lead: bool,
        #[serde(default)]
        synergy: OtherYouSynergy,
        #[serde(default)]
        collision_rule: TwinCollisionRule,
        #[serde(default = "default_follow_steps_5")]
        follow_steps: u8,
        #[serde(default)]
        mentor_persona: bool,
        #[serde(default)]
        spent_reunion: bool,
        /// Wave-4 O4: when `> 0`, zero Shared Lives loss — Restless burns `zero_death_burn_cards`
        /// from `draw_pile` and DeadEnd/Void burns 1 card (single Deck-only lose condition!).
        #[serde(default)]
        zero_death_burn_cards: u8,
        /// Wave-5 O5: zero-lookup bank-time Twin Muse (reuses `mentor_persona` reserve card; checked
        /// ONLY when a Twin banks a Goal — if matching Muse, sibling Twin gains `+1` hit on its Goal!).
        #[serde(default)]
        muse_on_bank: bool,
    },
    ShadowHunt {
        hunter_count: u8,
        hunter_motion: HunterMotion,
        hunger_ambush: bool,
        strike_severity: StrikeSeverity,
        torches: u8,
        target_points: i16,
        goal_entries_to_bank: u8,
        #[serde(default)]
        strike_relocation: HunterRelocation,
        #[serde(default)]
        stalker_signature: bool,
        #[serde(default)]
        predator_mode: ShadowPredatorMode,
        #[serde(default)]
        dare_bonus: bool,
        #[serde(default = "default_open_goal_count_1")]
        open_goal_count: u8,
        #[serde(default)]
        stalker_bounty: StalkerBountyMode,
        /// Wave-4 S3: Dare (`+2`) triggers when scoring INSIDE any unstunned Hunter's unbroken
        /// Gaze beam (and omits Gaze charge-move & `Dare+COMMAND` clawback — one Sightline grammar!).
        #[serde(default)]
        gaze_dare: bool,
        /// Wave-5 S5: zero-lookup bank-time Stalker Stun-on-Match (reuses `stalker_persona` reserve
        /// card WITHOUT Loud lookup table; banking an Open Goal matching Stalker stuns Hunter 1 turn!).
        #[serde(default)]
        stalker_stun_on_match: bool,
    },
    DevilsArithmetic {
        sub_mode: ArithmeticSubMode,
        tribute_split: [u8; 3],
        overpay_penalty: OverpayPenalty,
        lives: u8,
        philosophy_mode: ArithmeticPhilosophyMode,
        contradiction_target: u8,
        #[serde(default)]
        contract_law: ArithmeticContractLaw,
        #[serde(default)]
        verb_set: ArithmeticVerbSet,
        #[serde(default)]
        seal_dividend: bool,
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
        #[serde(default)]
        obsession: UsurperObsession,
        #[serde(default)]
        coup: UsurperCoupRule,
        #[serde(default)]
        rival_starting_claims: u8,
        #[serde(default)]
        rival_board_mode: RivalBoardMode,
        #[serde(default)]
        auditor_spotlight: bool,
        #[serde(default)]
        win_race_target: Option<u8>,
        #[serde(default)]
        rival_race_target: Option<u8>,
        /// Wave-5 R4: cards burned from `draw_pile` on Restless Labyrinth violation (default `1`).
        #[serde(default = "default_one_u8")]
        restless_burn_cards: u8,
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
    /// Wave-3 constructive intact-labyrinth mode (*The Grand Tour* — Patron Sightlines).
    PatronTour {
        open_commissions: u8,
        target_points: i16,
        #[serde(default)]
        motion: PatronMotion,
        #[serde(default)]
        scoring: PatronScoring,
        #[serde(default)]
        taste_persona: bool,
        #[serde(default = "default_one_u8")]
        taste_bonus_pts: u8,
        #[serde(default = "default_one_u8")]
        restless_burn_cards: u8,
        /// Wave-4 P1/P4 (**Diva Attention Span**): when strolling `WanderingCelebrity` steps onto a
        /// hex matching an open Commission, she snaps a selfie and discards & refills that Commission!
        #[serde(default)]
        diva_selfie: bool,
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
            Self::PatronTour { .. } => "patron-tour",
        }
    }

    #[inline]
    pub const fn supports_verbatim_pawn(&self) -> bool {
        match self {
            Self::TheOtherYou { .. }
            | Self::ShadowHunt { .. }
            | Self::PatronTour { .. }
            | Self::NoHonorAmongThieves {
                sub_mode: HeistSubMode::WatchmanSpotlight,
                ..
            } => true,
            Self::UsurpersWake {
                rival_board_mode, ..
            } => !matches!(rival_board_mode, RivalBoardMode::OffBoardMarket),
            Self::DevilsArithmetic { .. }
            | Self::NoHonorAmongThieves { .. }
            | Self::TheFerryman { .. }
            | Self::OuroborosHex { .. } => false,
        }
    }

    #[inline]
    pub const fn has_persona(&self) -> bool {
        match self {
            Self::UsurpersWake { obsession, .. } => !matches!(obsession, UsurperObsession::None),
            Self::ShadowHunt {
                stalker_signature,
                stalker_stun_on_match,
                ..
            } => *stalker_signature || *stalker_stun_on_match,
            Self::PatronTour { taste_persona, .. } => *taste_persona,
            Self::TheOtherYou {
                mentor_persona,
                muse_on_bank,
                ..
            } => *mentor_persona || *muse_on_bank,
            Self::DevilsArithmetic { .. }
            | Self::NoHonorAmongThieves { .. }
            | Self::TheFerryman { .. }
            | Self::OuroborosHex { .. } => false,
        }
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
                follow_steps,
                mentor_persona,
                muse_on_bank,
                ..
            } => {
                if *goal_entries_to_bank == 0 || *goal_quota_each == 0 || *lives == 0 {
                    return Err("TheOtherYou entries, quota, and lives must be >= 1".into());
                }
                if !matches!(follow_steps, 1..=5) {
                    return Err(format!("TheOtherYou follow_steps must be 1..=5, got {follow_steps}"));
                }
                if *mentor_persona || *muse_on_bank {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err("TheOtherYou Persona requires DeckAsClock with unused reserve cards".into());
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err("TheOtherYou Persona requires deck_size <= 70 for reserve draw".into());
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
            SoloArchetypeConfig::ShadowHunt {
                hunter_count,
                hunter_motion,
                torches,
                target_points,
                goal_entries_to_bank,
                stalker_signature,
                stalker_stun_on_match,
                open_goal_count,
                stalker_bounty,
                ..
            } => {
                if !matches!(hunter_count, 1 | 2) {
                    return Err(format!("hunter_count must be 1 or 2, got {hunter_count}"));
                }
                if !matches!(open_goal_count, 1..=3) {
                    return Err(format!("ShadowHunt open_goal_count must be 1..=3, got {open_goal_count}"));
                }
                if *stalker_bounty != StalkerBountyMode::None
                    && !(*stalker_signature || *stalker_stun_on_match)
                {
                    return Err("ShadowHunt stalker_bounty requires a Stalker Persona".into());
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
                if *stalker_signature || *stalker_stun_on_match {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err("ShadowHunt Stalker Persona requires DeckAsClock with unused reserve cards".into());
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err("ShadowHunt Stalker Persona requires deck_size <= 70 for reserve draw".into());
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
                }
            }
            SoloArchetypeConfig::DevilsArithmetic {
                tribute_split,
                lives,
                contradiction_target,
                verb_set,
                philosophy_mode,
                ..
            } => {
                if tribute_split.contains(&0) || *lives == 0 || *contradiction_target == 0 {
                    return Err("DevilsArithmetic tribute counts, lives, and target must be >= 1".into());
                }
                if *verb_set != ArithmeticVerbSet::LegacySwapAndSplit
                    && *philosophy_mode != ArithmeticPhilosophyMode::SwapWithHandKeepCount
                {
                    return Err("Wave-2 DevilsArithmetic verb sets require PHILOSOPHY = SwapWithHandKeepCount".into());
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
                obsession,
                rival_starting_claims,
                rival_board_mode,
                auditor_spotlight,
                win_race_target,
                rival_race_target,
                restless_burn_cards,
                ..
            } => {
                if !matches!(restless_burn_cards, 1..=3) {
                    return Err(format!(
                        "UsurpersWake restless_burn_cards must be 1..=3, got {restless_burn_cards}"
                    ));
                }
                if !matches!(market_width, 2..=4) {
                    return Err(format!("market_width must be 2..=4, got {market_width}"));
                }
                if *net_target <= 0 {
                    return Err("UsurpersWake net_target must be >= 1".into());
                }
                if *rival_starting_claims > 4 {
                    return Err(format!("rival_starting_claims must be <= 4, got {rival_starting_claims}"));
                }
                if *auditor_spotlight && *rival_board_mode == RivalBoardMode::OffBoardMarket {
                    return Err("UsurpersWake auditor_spotlight requires an on-maze rival_board_mode".into());
                }
                if let Some(wt) = win_race_target
                    && *wt == 0
                {
                    return Err("UsurpersWake win_race_target must be >= 1".into());
                }
                if let Some(rt) = rival_race_target
                    && *rt == 0
                {
                    return Err("UsurpersWake rival_race_target must be >= 1".into());
                }
                if *obsession != UsurperObsession::None || *rival_starting_claims > 0 {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err("UsurpersWake Persona/handicap requires DeckAsClock with unused reserve cards".into());
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err("UsurpersWake Persona/handicap requires deck_size <= 70 for reserve draw".into());
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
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
            SoloArchetypeConfig::PatronTour {
                open_commissions,
                target_points,
                taste_persona,
                taste_bonus_pts,
                restless_burn_cards,
                ..
            } => {
                if !matches!(open_commissions, 1..=4) {
                    return Err(format!("PatronTour open_commissions must be 1..=4, got {open_commissions}"));
                }
                if *target_points <= 0 {
                    return Err("PatronTour target_points must be >= 1".into());
                }
                if !matches!(taste_bonus_pts, 1..=3) {
                    return Err(format!(
                        "PatronTour taste_bonus_pts must be 1..=3, got {taste_bonus_pts}"
                    ));
                }
                if !matches!(restless_burn_cards, 1..=4) {
                    return Err(format!(
                        "PatronTour restless_burn_cards must be 1..=4, got {restless_burn_cards}"
                    ));
                }
                if *taste_persona {
                    match self.common.clock {
                        ClockCoupling::SeparateClock { .. } => {
                            return Err("PatronTour taste_persona requires DeckAsClock with unused reserve cards".into());
                        }
                        ClockCoupling::DeckAsClock { deck_size } if deck_size > 70 => {
                            return Err("PatronTour taste_persona requires deck_size <= 70 for reserve draw".into());
                        }
                        ClockCoupling::DeckAsClock { .. } => {}
                    }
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
                choose_lead: false,
                synergy: OtherYouSynergy::None,
                collision_rule: TwinCollisionRule::LoseLife,
                follow_steps: 5,
                mentor_persona: false,
                spent_reunion: false,
                zero_death_burn_cards: 0,
                muse_on_bank: false,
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
                strike_relocation: HunterRelocation::Farthest,
                stalker_signature: false,
                predator_mode: ShadowPredatorMode::Classic,
                dare_bonus: false,
                open_goal_count: 1,
                stalker_bounty: StalkerBountyMode::None,
                gaze_dare: false,
                stalker_stun_on_match: false,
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
                contract_law: ArithmeticContractLaw::Standard,
                verb_set: ArithmeticVerbSet::LegacySwapAndSplit,
                seal_dividend: false,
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
                obsession: UsurperObsession::None,
                coup: UsurperCoupRule::None,
                rival_starting_claims: 0,
                rival_board_mode: RivalBoardMode::OffBoardMarket,
                auditor_spotlight: false,
                win_race_target: None,
                rival_race_target: None,
                restless_burn_cards: 1,
            },
        }
    }

    pub fn patron_tour_baseline() -> Self {
        let mut common = CommonSoloAxes::default_with_deck(34, CharmCommandTreatment::VerbatimPawn);
        common.erosion = ErosionRule::None;
        common.restless_labyrinth = true;
        Self {
            label: "patron-tour/base".into(),
            is_control: false,
            common,
            archetype: SoloArchetypeConfig::PatronTour {
                open_commissions: 3,
                target_points: 11,
                motion: PatronMotion::Rotate60Cw,
                scoring: PatronScoring::StrictSightline,
                taste_persona: false,
                taste_bonus_pts: 1,
                restless_burn_cards: 1,
                diva_selfie: false,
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
