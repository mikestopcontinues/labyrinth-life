use serde::{Deserialize, Serialize};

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
    /// Ablation control disabling both collision penalty and goal swapping.
    None,
    #[default]
    LoseLife,
    /// Claude O2: stepping onto sibling's hex swaps active Goal cards once/turn (no Life lost).
    SwapGoals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HunterMotion {
    PathFollow {
        quiet_steps: u8,
        surge_steps: u8,
    },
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
            Self::UsurpersWake { .. } => "usurpers-wake",
            Self::PatronTour { .. } => "patron-tour",
        }
    }

    #[inline]
    pub const fn supports_verbatim_pawn(&self) -> bool {
        match self {
            Self::TheOtherYou { .. } | Self::ShadowHunt { .. } | Self::PatronTour { .. } => true,
            Self::UsurpersWake {
                rival_board_mode, ..
            } => !matches!(rival_board_mode, RivalBoardMode::OffBoardMarket),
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
        }
    }
}
