import {
  resolveEffectiveKnowHowMode,
  resolveHazardChannels,
  type BoardAxis,
  type CommandAxis,
  type DeckExhaustionAxis,
  type EffectiveKnowHowMode,
  type FreshHexAxis,
  type GoalSwapAxis,
  type HazardMoveAxis,
  type LuckAxis,
  type MoveStepsAxis,
  type PowerUseAxis,
  type StrictRulesetAxes,
  type TurnOrderAxis,
} from './axes';

export type SignConstraint = -1 | 0 | 1;

export interface CqrFeatureSpec {
  readonly name: string;
  readonly signConstraint: SignConstraint;
}

const clamp = (val: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, val));
const clamp01 = (val: number): number => Math.max(0, Math.min(1, val));
const round4 = (val: number): number => Math.round(val * 10_000) / 10_000;

export interface DeconfoundedDesignFeatures {
  readonly weight: number;
  readonly playTimeMinutes: number;
  readonly briskPacing: number;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly community2to4Approval: number;
  readonly community5to6Approval: number;
  readonly scaleOverclaim: number;
  readonly livingSpatialMap: number;
  readonly multiUseCardCombo: number;
  readonly directConflictTeeth: number;
  readonly peacefulCozySignal: number;
  readonly agencyControl: number;
  readonly curatedLightTacticalSpark: number;
  readonly arbitraryChaosRisk: number;
  readonly stallApLockoutRisk: number;
  readonly craftVisualPresence: number;
  readonly ergonomicLegibility: number;
  readonly characterSatireWarmth: number;
  readonly sterileNamelessAbstract: number;
  readonly fomoWithheldRisk: number;
  readonly honestExpectationFraming: number;
}

export interface BggSelectionCovariates {
  readonly releaseEraNormalized: number;
  readonly pre2005Vintage: number;
  readonly isSequelOrCollector: number;
  readonly isPureCoop: number;
  readonly isCollectibleOrLcg: number;
  readonly isLicensedMajorIp: number;
  readonly isMetaSystemUmbrella: number;
  readonly earlyHoneymoonScarcity: number;
  readonly uncreditedEntryFlag: number;
}

/**
 * Mature post-honeymoon standalone competitive baseline (`year = 2022` steady-state retail support,
 * `earlyHoneymoonScarcity = 0`, `uncreditedEntryFlag = 0`, `halo = [0, 0, 0]`).
 * Avoids extrapolating +9.21 SD into Kickstarter early-adopter honeymoon hype while avoiding
 * any uncredited mass-market penalty.
 */
export const MATURE_STANDALONE_YEAR = 2022;
export const MATURE_STANDALONE_MIN_AGE = 12;

export const STANDALONE_MATURE_COMPETITIVE_COVARIATES: BggSelectionCovariates = {
  releaseEraNormalized: round4((MATURE_STANDALONE_YEAR - 2005) / 20),
  pre2005Vintage: 0,
  isSequelOrCollector: 0,
  isPureCoop: 0,
  isCollectibleOrLcg: 0,
  isLicensedMajorIp: 0,
  isMetaSystemUmbrella: 0,
  earlyHoneymoonScarcity: 0,
  uncreditedEntryFlag: 0,
};

export const STANDALONE_GRAPH_AND_TIME_6: readonly [
  number,
  number,
  number,
  number,
  number,
  number,
] = [0, 0, 0, 0.45, 0.12, 0.25];

export const NEUTRAL_DEBUT_CREATOR_HALO_3: readonly [number, number, number] = [0, 0, 0];

export const LABYRINTH_LIFE_CORE_RELEVANT_TAGS: ReadonlySet<string> = new Set([
  'm:Hexagon Grid',
  'm:Tile Placement',
  'm:Connections',
  'm:Map Addition',
  'm:Map Deformation',
  'm:Map Reduction',
  'm:Modular Board',
  'm:Multi-Use Cards',
  'm:Hand Management',
  'm:Variable Player Powers',
  'm:Chaining',
  'm:Take That',
  'm:Race',
  'm:Grid Movement',
  'c:Abstract Strategy',
  'c:Card Game',
  'c:Maze',
  'c:Humor',
  'f:Components: Hexagonal Tiles',
  'f:Components: Multi-Use Cards',
]);

export interface InternalExecutionDiagnostics {
  readonly apTurnDragIncidence: number;
  readonly arbitraryChaosIncidence: number;
  readonly ruleClutterIncidence: number;
  readonly flatToothlessIncidence: number;
  readonly meanTakeThatIncidence: number;
  readonly tacticalComboCrispnessCentered: number;
  readonly craftLoopCouplingAlpha: number;
}

export interface WithinGameReviewModel {
  readonly totalRatingsDemeaned: number;
  readonly totalSubstantiveComments: number;
  readonly apDowntimeBeta: number;
  readonly chaosRandomBeta: number;
  readonly ruleClutterBeta: number;
  readonly flatToothlessBeta: number;
  readonly takeThatMeanBeta: number;
  readonly visualPraiseBeta: number;
  readonly agencyComboBeta: number;
  readonly goodChaosFunBeta: number;
  readonly baselineApRate: number;
  readonly baselineChaosRate: number;
  readonly baselineClutterRate: number;
  readonly baselineFlatRate: number;
  readonly baselineMeanTakeThatRate: number;
}

/**
 * Single source of truth for the non-tag dense feature columns in CQR v3 (`76` base + seat + graph + halo columns).
 * Every feature carries an explicit human name and domain monotonicity sign constraint enforced during Ridge fitting
 * and verified on model load.
 */
export const CQR_V3_DENSE_FEATURE_SPECS: readonly CqrFeatureSpec[] = [
  // 0..48: 49 spline, design, interaction, era & selection covariates
  { name: 'weight_centered', signConstraint: 0 },
  { name: 'play_time_centered', signConstraint: 0 },
  { name: 'log_play_time', signConstraint: 0 },
  { name: 'brisk_pacing', signConstraint: 1 },
  { name: 'big_group_flag', signConstraint: 0 },
  { name: 'community_2to4_approval', signConstraint: 1 },
  { name: 'community_5to6_approval', signConstraint: 1 },
  { name: 'scale_overclaim', signConstraint: -1 },
  { name: 'living_spatial_map', signConstraint: 1 },
  { name: 'multi_use_card_combo', signConstraint: 1 },
  { name: 'direct_conflict_teeth', signConstraint: 0 },
  { name: 'peaceful_cozy_signal', signConstraint: 0 },
  { name: 'agency_control', signConstraint: 1 },
  { name: 'curated_light_tactical_spark', signConstraint: 1 },
  { name: 'arbitrary_chaos_risk', signConstraint: -1 },
  { name: 'stall_ap_lockout_risk', signConstraint: -1 },
  { name: 'craft_visual_presence', signConstraint: 1 },
  { name: 'ergonomic_legibility', signConstraint: 1 },
  { name: 'character_satire_warmth', signConstraint: 1 },
  { name: 'sterile_nameless_abstract', signConstraint: -1 },
  { name: 'fomo_withheld_risk', signConstraint: -1 },
  { name: 'honest_expectation_framing', signConstraint: 1 },
  { name: 'core_loop_x_craft', signConstraint: 1 },
  { name: 'core_loop_x_warmth', signConstraint: 1 },
  { name: 'agency_x_low_chaos', signConstraint: 1 },
  { name: 'brisk_x_low_stall', signConstraint: 1 },
  { name: 'conflict_x_big_group_unfit', signConstraint: -1 },
  { name: 'conflict_x_peaceful_clash', signConstraint: -1 },
  { name: 'weight_centered_sq', signConstraint: 0 },
  { name: 'weight_hinge_above_215', signConstraint: 0 },
  { name: 'weight_hinge_below_155', signConstraint: -1 },
  { name: 'conflict_centered_sq', signConstraint: 0 },
  { name: 'combo_x_agency', signConstraint: 1 },
  { name: 'sterile_x_low_agency', signConstraint: -1 },
  { name: 'release_era_norm', signConstraint: 0 },
  { name: 'era_knot_2010', signConstraint: 0 },
  { name: 'era_knot_2017', signConstraint: 0 },
  { name: 'era_knot_2021', signConstraint: 0 },
  { name: 'era_2017_x_weight', signConstraint: 0 },
  { name: 'era_2017_x_conflict', signConstraint: 0 },
  { name: 'min_age_norm', signConstraint: 0 },
  { name: 'pre_2005_vintage', signConstraint: 0 },
  { name: 'is_sequel_or_collector', signConstraint: 0 },
  { name: 'is_pure_coop', signConstraint: 0 },
  { name: 'is_collectible_or_lcg', signConstraint: 0 },
  { name: 'is_licensed_major_ip', signConstraint: 0 },
  { name: 'is_meta_system_umbrella', signConstraint: 0 },
  { name: 'early_honeymoon_scarcity', signConstraint: 1 },
  { name: 'uncredited_entry_flag', signConstraint: -1 },
  // 49..66: 18 de-confounded seat support + in-box Best (>=0) + in-box NotRec excess (<=0)
  { name: 'seat_supported_1p', signConstraint: 0 },
  { name: 'seat_supported_2p', signConstraint: 0 },
  { name: 'seat_supported_3p', signConstraint: 0 },
  { name: 'seat_supported_4p', signConstraint: 0 },
  { name: 'seat_supported_5p', signConstraint: 0 },
  { name: 'seat_supported_6p', signConstraint: 0 },
  { name: 'in_box_best_1p', signConstraint: 1 },
  { name: 'in_box_best_2p', signConstraint: 1 },
  { name: 'in_box_best_3p', signConstraint: 1 },
  { name: 'in_box_best_4p', signConstraint: 1 },
  { name: 'in_box_best_5p', signConstraint: 1 },
  { name: 'in_box_best_6p', signConstraint: 1 },
  { name: 'in_box_not_rec_excess_1p', signConstraint: -1 },
  { name: 'in_box_not_rec_excess_2p', signConstraint: -1 },
  { name: 'in_box_not_rec_excess_3p', signConstraint: -1 },
  { name: 'in_box_not_rec_excess_4p', signConstraint: -1 },
  { name: 'in_box_not_rec_excess_5p', signConstraint: -1 },
  { name: 'in_box_not_rec_excess_6p', signConstraint: -1 },
  // 67..72: 6 graph survivorship & playtime scaling
  { name: 'has_reimplementation_lineage', signConstraint: 0 },
  { name: 'log_integrations_count', signConstraint: 0 },
  { name: 'has_compilation_lineage', signConstraint: 0 },
  { name: 'max_over_min_time_ratio', signConstraint: 0 },
  { name: 'minutes_per_extra_player', signConstraint: 0 },
  { name: 'language_dependence_norm', signConstraint: 0 },
  // 73..75: 3 zero-centered LOFO Empirical-Bayes creator/publisher/artist quality halos (0 for debut)
  { name: 'lofo_designer_halo', signConstraint: 1 },
  { name: 'lofo_publisher_halo', signConstraint: 1 },
  { name: 'lofo_artist_halo', signConstraint: 1 },
] as const;

export function buildFullRidgeFeatureSpecs(selectedTags: readonly string[]): CqrFeatureSpec[] {
  return [
    ...CQR_V3_DENSE_FEATURE_SPECS,
    ...selectedTags.map((t) => ({ name: `tag:${t}`, signConstraint: 0 as const })),
  ];
}

/**
 * Deterministic 64-bit FNV-1a hex hash (2x32-bit lanes) over ordered `(name:sign)` pairs so
 * runtime loading fails fast if feature names, order, or sign constraints ever drift.
 */
export function computeFeatureSpecHash(specs: readonly CqrFeatureSpec[]): string {
  let h1 = 0x811c_9dc5;
  let h2 = 0x0100_0193;
  for (let i = 0; i < specs.length; i++) {
    const token = `${String(i)}:${specs[i]!.name}:${String(specs[i]!.signConstraint)};`;
    for (let c = 0; c < token.length; c++) {
      const code = token.charCodeAt(c);
      h1 ^= code;
      h1 = Math.imul(h1, 0x0100_0193) >>> 0;
      h2 ^= code ^ ((i + 1) & 0xff);
      h2 = Math.imul(h2, 0x85eb_ca6b) >>> 0;
    }
  }
  return `${h1.toString(16).padStart(8, '0')}${h2.toString(16).padStart(8, '0')}`;
}

export function encodeV3BaseSpline49(
  d: DeconfoundedDesignFeatures,
  s: BggSelectionCovariates,
  yearPublished = MATURE_STANDALONE_YEAR,
  minAge = MATURE_STANDALONE_MIN_AGE,
): number[] {
  const coreLoopQuality = clamp(
    0.36 * d.agencyControl +
      0.2 * d.briskPacing +
      0.18 * d.multiUseCardCombo +
      0.16 * d.livingSpatialMap +
      0.18 * d.curatedLightTacticalSpark +
      0.18 * d.community2to4Approval -
      0.38 * d.stallApLockoutRisk -
      0.36 * d.arbitraryChaosRisk,
    -0.4,
    1.2,
  );
  const wCentered = (d.weight - 1.95) / 0.55;
  const conflictCentered = d.directConflictTeeth - 0.35;
  const bigGroupFlag = d.maxPlayers >= 5 ? 1 : 0;
  const effYr = clamp(yearPublished > 1800 ? yearPublished : 2010, 1970, 2025);
  const k2010 = Math.max(0, (effYr - 2010) / 10);
  const k2017 = Math.max(0, (effYr - 2017) / 8);
  const k2021 = Math.max(0, (effYr - 2021) / 4);
  const ageNorm = clamp((minAge || 10) - 10, -5, 6) / 4;

  return [
    wCentered,
    (d.playTimeMinutes - 36) / 18,
    Math.log(Math.max(10, d.playTimeMinutes) / 35),
    d.briskPacing,
    bigGroupFlag,
    d.community2to4Approval,
    d.community5to6Approval,
    d.scaleOverclaim,
    d.livingSpatialMap,
    d.multiUseCardCombo,
    d.directConflictTeeth,
    d.peacefulCozySignal,
    d.agencyControl,
    d.curatedLightTacticalSpark,
    d.arbitraryChaosRisk,
    d.stallApLockoutRisk,
    d.craftVisualPresence,
    d.ergonomicLegibility,
    d.characterSatireWarmth,
    d.sterileNamelessAbstract,
    d.fomoWithheldRisk,
    d.honestExpectationFraming,
    Math.max(0, coreLoopQuality) * d.craftVisualPresence,
    Math.max(0, coreLoopQuality) * d.characterSatireWarmth,
    d.agencyControl * (1 - d.arbitraryChaosRisk),
    d.briskPacing * (1 - d.stallApLockoutRisk),
    d.directConflictTeeth * bigGroupFlag * (1 - d.community5to6Approval),
    d.directConflictTeeth * d.peacefulCozySignal,
    wCentered * wCentered,
    Math.max(0, d.weight - 2.15),
    Math.max(0, 1.55 - d.weight),
    conflictCentered * conflictCentered,
    d.multiUseCardCombo * d.agencyControl,
    d.sterileNamelessAbstract * (1 - d.agencyControl),
    s.releaseEraNormalized,
    k2010,
    k2017,
    k2021,
    k2017 * wCentered,
    k2017 * d.directConflictTeeth,
    ageNorm,
    s.pre2005Vintage,
    s.isSequelOrCollector,
    s.isPureCoop,
    s.isCollectibleOrLcg,
    s.isLicensedMajorIp,
    s.isMetaSystemUmbrella,
    s.earlyHoneymoonScarcity,
    s.uncreditedEntryFlag,
  ];
}

/**
 * Encodes the 18-dim de-confounded 1P..6P seat vector:
 * - `0..5`: `seatSupported` in {0, 1} (`minPlayers <= n <= maxPlayers`)
 * - `6..11`: `inBoxBestShare` in [0, 1] (`0` if unsupported; monotone >= 0)
 * - `12..17`: `inBoxNotRecExcess` in [0, 0.85] (`seatSupported * max(0, notRecShare - 0.15)`; monotone <= 0)
 * Because unsupported seats have `inBoxNotRecExcess = 0` instead of `0.96`, prestigious 2P duels and
 * 4P Euros never invert the `notRec` penalty into a positive reward!
 */
export function buildDeconfoundedSeatCurve18(params: {
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly bestShareBySeat: ReadonlyMap<number, number>;
  readonly notRecShareBySeat: ReadonlyMap<number, number>;
}): readonly number[] {
  const supported: number[] = [];
  const inBoxBest: number[] = [];
  const inBoxNotRecExcess: number[] = [];

  for (let n = 1; n <= 6; n++) {
    const isSup = n >= params.minPlayers && n <= params.maxPlayers ? 1 : 0;
    supported.push(isSup);
    if (isSup === 0) {
      inBoxBest.push(0);
      inBoxNotRecExcess.push(0);
    } else {
      const defaultBest = n === 3 || n === 4 ? 0.35 : 0.15;
      const defaultNotRec = n <= 4 ? 0.18 : 0.38;
      const best = clamp01(params.bestShareBySeat.get(n) ?? defaultBest);
      const notRec = clamp01(params.notRecShareBySeat.get(n) ?? defaultNotRec);
      inBoxBest.push(round4(best));
      inBoxNotRecExcess.push(round4(Math.max(0, notRec - 0.15)));
    }
  }

  return [...supported, ...inBoxBest, ...inBoxNotRecExcess];
}

export function buildLabyrinthLifeTagSet(
  board: BoardAxis,
  knowHowMode: EffectiveKnowHowMode,
): ReadonlySet<string> {
  const tags = new Set<string>([
    'm:Hexagon Grid',
    'm:Tile Placement',
    'm:Connections',
    'm:Map Addition',
    'm:Map Deformation',
    'm:Multi-Use Cards',
    'm:Hand Management',
    'm:Variable Player Powers',
    'm:Chaining',
    'm:Take That',
    'm:Race',
    'm:Grid Movement',
    'c:Abstract Strategy',
    'c:Card Game',
    'c:Maze',
    'c:Humor',
    'f:Components: Hexagonal Tiles',
    'f:Components: Multi-Use Cards',
  ]);
  switch (board) {
    case 'open':
      tags.add('m:Modular Board');
      break;
    case 'pm18':
    case 'pm9':
    case 'pm0':
      break;
    default:
      board satisfies never;
  }
  switch (knowHowMode) {
    case 'remove-only':
    case 'remove-and-draw':
      tags.add('m:Map Reduction');
      break;
    case 'sanctuary':
      break;
    default:
      knowHowMode satisfies never;
  }
  return tags;
}

export interface RulesetSummaryTelemetryInput {
  readonly skill: number;
  readonly pacing: number;
  readonly arc: number;
  readonly fairness: number;
  readonly turns: number;
  readonly p95: number;
  readonly sdPct: number;
  readonly lossPct: number;
  readonly ded: number;
  readonly vl: number;
  readonly avgN: number;
  readonly scoringRate?: number;
}

export interface RulesetAudienceSummaryInput {
  readonly lossAversion: number;
  readonly teachMin?: number;
  readonly playTimeMin?: number;
}

export interface ProjectedCqrFeatureBundle {
  readonly design: DeconfoundedDesignFeatures;
  readonly selection: BggSelectionCovariates;
  readonly seatCurve18: readonly number[];
  readonly graphAndTime6: readonly number[];
  readonly creatorHalo3: readonly [number, number, number];
  readonly activeTags: ReadonlySet<string>;
  readonly execution: InternalExecutionDiagnostics;
}

function turnOrderMetrics(turnOrder: TurnOrderAxis): {
  readonly isChoice: boolean;
  readonly baseSec4P: number;
  readonly agencyDelta: number;
  readonly teachTaxMin: number;
  readonly crispDelta: number;
} {
  switch (turnOrder) {
    case 'choice':
      return {
        isChoice: true,
        baseSec4P: 43,
        agencyDelta: 0.02,
        teachTaxMin: 0.45,
        crispDelta: 0.06,
      };
    case 'play-move-power':
      return {
        isChoice: false,
        baseSec4P: 37,
        agencyDelta: 0.01,
        teachTaxMin: 0.1,
        crispDelta: 0.02,
      };
    case 'play-then-move':
      return {
        isChoice: false,
        baseSec4P: 36,
        agencyDelta: 0.005,
        teachTaxMin: 0.05,
        crispDelta: 0,
      };
    case 'move-first':
      return {
        isChoice: false,
        baseSec4P: 35,
        agencyDelta: 0,
        teachTaxMin: 0,
        crispDelta: -0.05,
      };
  }
  return turnOrder satisfies never;
}

function moveStepsMetrics(moveSteps: MoveStepsAxis): {
  readonly extraSecPerTurn: number;
  readonly spatialReachDelta: number;
  readonly crowdBranchChaos: number;
} {
  switch (moveSteps) {
    case '5':
      return { extraSecPerTurn: 0, spatialReachDelta: 0, crowdBranchChaos: 0 };
    case '6':
      return { extraSecPerTurn: 1.8, spatialReachDelta: 0.008, crowdBranchChaos: 0.006 };
    case '7':
      return { extraSecPerTurn: 3.6, spatialReachDelta: 0.01, crowdBranchChaos: 0.016 };
  }
  return moveSteps satisfies never;
}

function powerUseMetrics(powerUse: PowerUseAxis): {
  readonly agencyDelta: number;
  readonly teachDeltaMin: number;
  readonly fizzleRelief: number;
} {
  switch (powerUse) {
    case 'mandatory':
      return { agencyDelta: 0, teachDeltaMin: 0, fizzleRelief: 0 };
    case 'optional':
      return { agencyDelta: 0.02, teachDeltaMin: -0.15, fizzleRelief: 0.015 };
  }
  return powerUse satisfies never;
}

function freshHexMetrics(freshHex: FreshHexAxis): {
  readonly spatialDelta: number;
  readonly agencyDelta: number;
  readonly teachTaxMin: number;
  readonly unprintedMemoryClutter: number;
} {
  switch (freshHex) {
    case 'off':
      return { spatialDelta: 0, agencyDelta: 0, teachTaxMin: 0, unprintedMemoryClutter: 0 };
    case 'once-per-turn':
      return {
        spatialDelta: 0.018,
        agencyDelta: 0.022,
        teachTaxMin: 0.1,
        unprintedMemoryClutter: 0,
      };
    case 'exclude-turn-start':
      return {
        spatialDelta: 0.008,
        agencyDelta: 0.006,
        teachTaxMin: 0.24,
        unprintedMemoryClutter: 0.028,
      };
  }
  return freshHex satisfies never;
}

function goalSwapMetrics(
  voidRule: StrictRulesetAxes['void_rule'],
  goalSwap: GoalSwapAxis,
): {
  readonly agencyDelta: number;
  readonly chaosDelta: number;
  readonly apShoppingTax: number;
  readonly legibilityClutterTax: number;
  readonly teachTaxMin: number;
} {
  if (voidRule === 'auto-replace') {
    return {
      agencyDelta: 0,
      chaosDelta: 0,
      apShoppingTax: 0,
      legibilityClutterTax: 0,
      teachTaxMin: 0,
    };
  }
  switch (goalSwap) {
    case 'blind-top':
      return {
        agencyDelta: 0,
        chaosDelta: 0,
        apShoppingTax: 0,
        legibilityClutterTax: 0,
        teachTaxMin: 0.12,
      };
    case 'draw2-pick1':
      return {
        agencyDelta: 0.032,
        chaosDelta: -0.022,
        apShoppingTax: 0,
        legibilityClutterTax: 0,
        teachTaxMin: 0.22,
      };
    case 'crossroads3':
      return {
        agencyDelta: 0.024,
        chaosDelta: -0.016,
        apShoppingTax: 0.045,
        legibilityClutterTax: 0.042,
        teachTaxMin: 0.38,
      };
  }
  return goalSwap satisfies never;
}

function commandMetrics(command: CommandAxis): {
  readonly sharpness: number;
  readonly activeChaosTax: number;
  readonly crowdChaosFactor: number;
  readonly teachTaxMin: number;
} {
  switch (command) {
    case 'canon5':
      return { sharpness: 0.28, activeChaosTax: 0.07, crowdChaosFactor: 1.28, teachTaxMin: 0 };
    case 'canon3':
      return { sharpness: 0.25, activeChaosTax: 0.025, crowdChaosFactor: 1.12, teachTaxMin: 0 };
    case 'pos5':
      return { sharpness: 0.15, activeChaosTax: 0.02, crowdChaosFactor: 1.05, teachTaxMin: 0.08 };
    case 'pos3':
      return { sharpness: 0.13, activeChaosTax: 0, crowdChaosFactor: 0.96, teachTaxMin: 0.08 };
    case 'target5':
      return { sharpness: 0.2, activeChaosTax: 0.015, crowdChaosFactor: 0.92, teachTaxMin: 0.06 };
    case 'target3':
      return { sharpness: 0.18, activeChaosTax: 0, crowdChaosFactor: 0.85, teachTaxMin: 0.06 };
    case 'target-pos5':
      return { sharpness: 0.12, activeChaosTax: 0, crowdChaosFactor: 0.85, teachTaxMin: 0.12 };
    case 'target-pos3':
      return { sharpness: 0.11, activeChaosTax: 0, crowdChaosFactor: 0.82, teachTaxMin: 0.12 };
    case 'hijack4':
      return { sharpness: 0.23, activeChaosTax: 0.022, crowdChaosFactor: 1.16, teachTaxMin: 0.18 };
    case 'hijack3':
      return { sharpness: 0.21, activeChaosTax: 0.012, crowdChaosFactor: 1.06, teachTaxMin: 0.18 };
  }
  return command satisfies never;
}

function luckMetrics(luck: LuckAxis): {
  readonly filterBonus: number;
  readonly chaosTax: number;
  readonly teachTaxMin: number;
} {
  switch (luck) {
    case 'replace-hand':
      return { filterBonus: 0, chaosTax: 0, teachTaxMin: 0 };
    case 'draw2-keep3':
      return { filterBonus: 0.05, chaosTax: 0, teachTaxMin: 0 };
    case 'draw3-keep3':
      return { filterBonus: 0.052, chaosTax: 0, teachTaxMin: 0 };
    case 'top-deck-power':
      return { filterBonus: 0.02, chaosTax: 0.025, teachTaxMin: 0.1 };
  }
  return luck satisfies never;
}

function deckExhaustionMetrics(deckExhaustion: DeckExhaustionAxis): {
  readonly truncationChaosTax: number;
  readonly teachTaxMin: number;
} {
  switch (deckExhaustion) {
    case 'reshuffle':
      return { truncationChaosTax: 0, teachTaxMin: 0 };
    case 'no-reshuffle-sd':
    case 'sudden-death-only':
      return { truncationChaosTax: 0.025, teachTaxMin: 0.14 };
    case 'no-reshuffle-draw':
      return { truncationChaosTax: 0.018, teachTaxMin: 0.12 };
  }
  return deckExhaustion satisfies never;
}

function boardSpatialBase(board: BoardAxis): {
  readonly infinitePlaymat: boolean;
  readonly spatialBase: number;
  readonly tableBonus: number;
  readonly teachTaxMin: number;
} {
  switch (board) {
    case 'open':
      return { infinitePlaymat: false, spatialBase: 0.94, tableBonus: 0, teachTaxMin: 0 };
    case 'pm18':
      return { infinitePlaymat: true, spatialBase: 0.91, tableBonus: 0.03, teachTaxMin: 0.1 };
    case 'pm9':
      return { infinitePlaymat: true, spatialBase: 0.93, tableBonus: 0.03, teachTaxMin: 0.12 };
    case 'pm0':
      return { infinitePlaymat: true, spatialBase: 0.89, tableBonus: 0.025, teachTaxMin: 0.1 };
  }
  return board satisfies never;
}

function hazardMoveTaxes(
  hazardMove: HazardMoveAxis,
  negVoid: 0 | 1,
  negDeadEnd: 0 | 1,
  voidRule: StrictRulesetAxes['void_rule'],
): {
  readonly blindVoidPenalty: number;
  readonly softWallPenalty: number;
  readonly unprintedLegibilityTax: number;
  readonly teachTaxMin: number;
} {
  switch (hazardMove) {
    case 'stop':
      return {
        blindVoidPenalty: 0,
        softWallPenalty: 0,
        unprintedLegibilityTax: 0,
        teachTaxMin: 0,
      };
    case 'ricochet':
      return {
        blindVoidPenalty: negVoid > 0 || voidRule !== 'auto-replace' ? -0.018 : -0.01,
        softWallPenalty: negDeadEnd === 0 ? -0.025 : 0,
        unprintedLegibilityTax: 0.008,
        teachTaxMin: 0.14,
      };
    case 'ricochet-walls-stop-void':
      return {
        blindVoidPenalty: 0,
        softWallPenalty: negDeadEnd === 0 ? -0.025 : 0,
        unprintedLegibilityTax: 0.014,
        teachTaxMin: 0.22,
      };
  }
  return hazardMove satisfies never;
}

/**
 * Single canonical, strip-invariant projection from ruleset axes + summary telemetry onto
 * CQR v3 design, seat-curve, taxonomy, and within-game execution features.
 * Never depends on mutable detail arrays (`cells`, `poll`), guaranteeing bit-identical scores
 * across summary rows, detail drawers, on-demand surrogates, Stage 2A Sobol audits, and Rust parity.
 */
export function projectRulesetToCqrInputs(
  axes: StrictRulesetAxes,
  ai: RulesetSummaryTelemetryInput,
  audience: RulesetAudienceSummaryInput,
): ProjectedCqrFeatureBundle {
  const turnOrd = turnOrderMetrics(axes.turn_order);
  const stepsM = moveStepsMetrics(axes.move_steps);
  const powerM = powerUseMetrics(axes.power_use);
  const freshM = freshHexMetrics(axes.fresh_hex);
  const swapM = goalSwapMetrics(axes.void_rule, axes.goal_swap);
  const cmdM = commandMetrics(axes.command);
  const luckM = luckMetrics(axes.luck);
  const deckM = deckExhaustionMetrics(axes.deck_exhaustion);
  const boardM = boardSpatialBase(axes.board);

  const haz = resolveHazardChannels(axes.hazards);
  const negChannels = haz.negMismatch + haz.negDeadEnd + haz.negVoid;
  const deductionMagSum = negChannels;
  const hasSanctuary = axes.sanctuary_slot !== 'none';
  const knowHowMode = resolveEffectiveKnowHowMode(axes.sanctuary_slot, axes.know_how_override);
  const hazMoveM = hazardMoveTaxes(axes.hazard_move, haz.negVoid, haz.negDeadEnd, axes.void_rule);

  const sdFrac = clamp01(ai.sdPct / 100);
  const meanSuddenDeath = 0.9 * sdFrac;
  const meanDeadlock = 0.1 * sdFrac;
  const meanFizzle = clamp(
    0.1 - 0.075 * (clamp(ai.fairness, 0, 100) / 100) - powerM.fizzleRelief,
    0.012,
    0.14,
  );
  const empiricalSkillSignal = clamp(0.16 + 0.62 * (clamp(ai.skill, 0, 100) / 100), 0.08, 0.88);
  const lossFrac = clamp01(ai.lossPct / 100);
  const meanHazards = Math.max(0.4, lossFrac * Math.max(8, ai.turns));
  const deadTurnExcess =
    ai.scoringRate !== undefined
      ? clamp(0.55 - ai.scoringRate, 0, 0.35)
      : clamp((90 - clamp(ai.pacing, 30, 100)) / 180, 0, 0.25);

  const secPerTurn4P =
    turnOrd.baseSec4P + stepsM.extraSecPerTurn + (boardM.infinitePlaymat ? -2 : 0);
  // Anchor playtime strictly to simulated `ai.turns` (never legacy rounded `audience.playTimeMin`,
  // which would algebraically cancel `secPerTurn4P` and invert `move_steps` turn-drag penalties).
  const estTurns4P = clamp(ai.turns * 0.93, 10, 160);
  const playTimeMinutes = Math.round(clamp((estTurns4P * secPerTurn4P) / 60, 10, 120));
  const briskPacing = round4(
    clamp01(1 - Math.max(0, playTimeMinutes - 22) / 68 - 0.22 * deadTurnExcess),
  );

  // Deterministic, strip-invariant per-seat (2P..6P) poll estimator anchored to unified secPerTurn
  const bestShareBySeat = new Map<number, number>();
  const notRecShareBySeat = new Map<number, number>();
  let sum24 = 0;
  let sum56 = 0;
  let sweetMax = 2;

  for (const pCount of [2, 3, 4, 5, 6] as const) {
    // Player-count turn scaling around 4P baseline (2P faster in total turns, 5P-6P slightly more total turns)
    const turnsScale =
      pCount === 2 ? 0.84 : pCount === 3 ? 0.93 : pCount === 4 ? 1.0 : pCount === 5 ? 1.06 : 1.15;
    const seatTurns = Math.max(8, estTurns4P * turnsScale);
    const seatSecPerTurn = secPerTurn4P * 0.72 + Math.max(0, pCount - 3) * 2.1;
    const seatMin = (seatTurns * seatSecPerTurn * 1.18) / 60;
    const waitSec = (pCount - 1) * seatSecPerTurn;
    const downtimePen = clamp((waitSec - 120) / 110, 0, 1);
    const durationPen = clamp((seatMin - 45) / 40, 0, 1);
    const sdPen = clamp(1.85 * sdFrac, 0, 1);
    const twoPSolitaire = pCount === 2 ? 0.1 - 0.35 * freshM.spatialDelta : 0;
    const crowdChaos =
      pCount >= 5
        ? 0.115 * (pCount - 4) * cmdM.crowdChaosFactor + stepsM.crowdBranchChaos * (pCount - 4)
        : 0;

    const quality = clamp(
      0.78 +
        0.22 * empiricalSkillSignal -
        0.34 * downtimePen -
        0.24 * durationPen -
        0.48 * sdPen -
        twoPSolitaire -
        crowdChaos -
        0.35 * swapM.apShoppingTax,
      0.04,
      0.96,
    );
    const notRecPct = clamp((1 - quality) * 100 * 0.92, 2, 92);
    const remaining = 100 - notRecPct;
    const bestRatio = clamp(
      (quality - 0.42) * 1.35 * (pCount === 3 || pCount === 4 ? 1.12 : 0.85),
      0.05,
      0.76,
    );
    const bestPct = remaining * bestRatio;
    const recPct = Math.max(0, 100 - notRecPct - bestPct);

    if (bestPct + recPct >= 68) sweetMax = Math.max(sweetMax, pCount);
    const seatApproval = clamp01((bestPct + 0.8 * recPct) / 100);
    if (pCount <= 4) sum24 += seatApproval;
    else sum56 += seatApproval;

    bestShareBySeat.set(pCount, bestPct / 100);
    notRecShareBySeat.set(pCount, notRecPct / 100);
  }

  const approval2to4 = round4(sum24 / 3);
  const approval5to6 = round4(sum56 / 2);
  const scaleOverclaim = round4(clamp01(Math.max(0, 6 - sweetMax) / 4));
  const seatCurve18 = buildDeconfoundedSeatCurve18({
    minPlayers: 2,
    maxPlayers: 6,
    bestShareBySeat,
    notRecShareBySeat,
  });

  const excessLiveVoidPer100t = Math.max(0, ai.vl - 0.58);
  const wallDodgeTerm = 0.16 * clamp(ai.ded / 1.1, 0, 1.6);
  const liveVoidExploitTerm = 0.22 * clamp(excessLiveVoidPer100t / 1.0, 0, 1.6);
  const scaledExploitPenalty = clamp(wallDodgeTerm + liveVoidExploitTerm, 0, 0.45);

  const scaledFlatnessPenalty =
    haz.negDeadEnd === 0 && haz.negMismatch === 0 && haz.negVoid === 0
      ? 0.36
      : haz.negDeadEnd === 0 && haz.negMismatch === 0
        ? 0.25
        : haz.negDeadEnd === 0
          ? 0.12
          : haz.negVoid === 0 && haz.negMismatch === 0
            ? 0.03
            : 0;

  // Bind lossPenalty monotonically to BOTH audience.lossAversion and simulated lossPct so increasing lossPct always hurts
  const derivedLossPenalty = clamp(
    0.45 * lossFrac + 0.65 * clamp(audience.lossAversion, 0, 1),
    0,
    0.95,
  );

  // Derive teach time & unprinted exception load purely from all 16 normalized v10 axes
  // (never masked by legacy `audience.teachMin` edit-distance approximations).
  const computedTeachMin = Math.max(
    2.5,
    4.64 +
      turnOrd.teachTaxMin +
      boardM.teachTaxMin +
      hazMoveM.teachTaxMin +
      (knowHowMode === 'remove-and-draw' ? 0.28 : 0) +
      (axes.sanctuary_slot === 'know-how' ? 0.18 : axes.sanctuary_slot === 'deviance' ? 0.14 : 0) +
      cmdM.teachTaxMin +
      luckM.teachTaxMin +
      powerM.teachDeltaMin +
      freshM.teachTaxMin +
      swapM.teachTaxMin +
      deckM.teachTaxMin +
      0.16 * Math.max(0, negChannels - 2),
  );
  const teachExtra = Math.max(0, computedTeachMin - 4.64);

  const excessLiveVoidRatio = clamp(excessLiveVoidPer100t / 1.0, 0, 1.8);
  const unprintedExceptionLegibilityTax =
    (knowHowMode === 'remove-and-draw' ? 0.032 : 0) +
    hazMoveM.unprintedLegibilityTax +
    freshM.unprintedMemoryClutter +
    swapM.legibilityClutterTax;
  const unprintedExceptionHesitationTax =
    (knowHowMode === 'remove-and-draw' ? 0.016 : 0) +
    (negChannels >= 3 ? 0.024 : 0) +
    0.6 * freshM.unprintedMemoryClutter;

  const weight = round4(
    clamp(
      1.5 +
        0.025 * 16 +
        (turnOrd.isChoice ? 0.11 : 0) +
        (hasSanctuary ? 0.03 : 0) +
        0.025 * Math.min(2, negChannels) +
        (boardM.infinitePlaymat ? 0.02 : 0) +
        0.08 * teachExtra +
        0.35 * unprintedExceptionLegibilityTax,
      1.2,
      3.2,
    ),
  );

  const livingSpatialMap = round4(
    clamp(
      boardM.spatialBase +
        freshM.spatialDelta +
        stepsM.spatialReachDelta -
        0.34 * scaledExploitPenalty -
        0.42 * scaledFlatnessPenalty,
      0.35,
      0.96,
    ),
  );

  const agencyControl = round4(
    clamp(
      0.42 +
        0.38 * empiricalSkillSignal +
        turnOrd.agencyDelta +
        (hasSanctuary ? 0.02 : 0) +
        powerM.agencyDelta +
        freshM.agencyDelta +
        swapM.agencyDelta +
        luckM.filterBonus +
        hazMoveM.blindVoidPenalty +
        hazMoveM.softWallPenalty -
        0.18 * deadTurnExcess -
        0.35 * meanSuddenDeath -
        0.25 * meanFizzle -
        0.16 * derivedLossPenalty -
        0.36 * scaledExploitPenalty -
        0.38 * scaledFlatnessPenalty,
      0.08,
      0.98,
    ),
  );

  const stallApLockoutRisk = round4(
    clamp(
      0.04 +
        0.55 * meanDeadlock +
        0.38 * meanSuddenDeath +
        0.28 * clamp((estTurns4P + stepsM.extraSecPerTurn * 0.8 - 36) / 28, 0, 1) +
        0.32 * derivedLossPenalty +
        0.05 * Math.max(0, deductionMagSum - 1) * clamp(meanHazards / 6, 0, 1) +
        0.07 * Math.max(0, 5 - sweetMax) +
        0.14 * excessLiveVoidRatio +
        swapM.apShoppingTax +
        unprintedExceptionHesitationTax,
      0.02,
      0.95,
    ),
  );

  const theftSharpness = 0.2 + (axes.sanctuary_slot === 'deviance' ? 0 : 0.08);
  const wallTrapTeethFactor =
    scaledFlatnessPenalty >= 0.3
      ? 0.56
      : scaledFlatnessPenalty >= 0.2
        ? 0.68
        : scaledFlatnessPenalty >= 0.1
          ? 0.86
          : 1;
  const directConflictTeeth = round4(
    clamp((0.24 + cmdM.sharpness + theftSharpness) * wallTrapTeethFactor, 0.08, 0.95),
  );
  const peacefulCozySignal = round4(clamp(0.08 + 1.55 * scaledFlatnessPenalty, 0.08, 0.72));

  const arbitraryChaosRisk = round4(
    clamp(
      0.08 +
        0.32 * meanSuddenDeath +
        0.22 * derivedLossPenalty +
        0.32 * scaledExploitPenalty +
        (hasSanctuary ? 0 : 0.025) +
        cmdM.activeChaosTax +
        luckM.chaosTax +
        deckM.truncationChaosTax +
        stepsM.crowdBranchChaos +
        swapM.chaosDelta -
        luckM.filterBonus,
      0.03,
      0.88,
    ),
  );

  const coreLoopHealth = clamp01(
    0.45 * agencyControl +
      0.25 * briskPacing +
      0.3 * livingSpatialMap -
      0.35 * stallApLockoutRisk -
      0.28 * arbitraryChaosRisk,
  );
  const craftLoopCouplingAlpha = 0.5;
  const couplingMultiplier =
    1 - craftLoopCouplingAlpha * (1 - clamp(0.35 + 0.72 * coreLoopHealth, 0.35, 1.05));
  const effectiveCraft = clamp((0.9 + boardM.tableBonus) * couplingMultiplier, 0.15, 0.98);
  const alignedCraft = round4(clamp(0.12 + 0.84 * effectiveCraft, 0.12, 0.92));
  const characterSatireWarmth = round4(clamp(0.84 * (0.5 + 0.5 * couplingMultiplier), 0.15, 0.96));
  const multiUseCardCombo = round4(clamp(0.72 + 0.012 * 16, 0.4, 0.95));

  const curatedLightTacticalSpark = round4(
    clamp01(
      briskPacing *
        (0.32 * multiUseCardCombo +
          0.26 * agencyControl +
          0.22 * alignedCraft +
          0.16 * characterSatireWarmth),
    ),
  );

  const ergonomicLegibility = round4(
    clamp(0.91 + boardM.tableBonus * 0.5 - unprintedExceptionLegibilityTax, 0.2, 0.98),
  );

  const ruleClutterIncidence = round4(
    clamp01(
      0.03 +
        0.11 * teachExtra +
        2.1 * unprintedExceptionLegibilityTax +
        (negChannels >= 3 ? 0.14 : 0),
    ),
  );
  const flatToothlessIncidence = round4(
    clamp01(1.15 * scaledFlatnessPenalty + (haz.negDeadEnd === 0 && haz.negVoid === 0 ? 0.12 : 0)),
  );
  const tacticalComboCrispnessCentered = round4(
    clamp(
      empiricalSkillSignal -
        0.58 +
        1.1 * luckM.filterBonus +
        turnOrd.crispDelta +
        (hasSanctuary ? 0.04 : -0.04) +
        0.8 * swapM.agencyDelta -
        0.4 * meanFizzle -
        0.3 * meanSuddenDeath,
      -0.45,
      0.45,
    ),
  );

  return {
    design: {
      weight,
      playTimeMinutes,
      briskPacing,
      minPlayers: 2,
      maxPlayers: 6,
      community2to4Approval: approval2to4,
      community5to6Approval: approval5to6,
      scaleOverclaim,
      livingSpatialMap,
      multiUseCardCombo,
      directConflictTeeth,
      peacefulCozySignal,
      agencyControl,
      curatedLightTacticalSpark,
      arbitraryChaosRisk,
      stallApLockoutRisk,
      craftVisualPresence: alignedCraft,
      ergonomicLegibility,
      characterSatireWarmth,
      sterileNamelessAbstract: 0,
      fomoWithheldRisk: 0,
      honestExpectationFraming: 0.94,
    },
    selection: STANDALONE_MATURE_COMPETITIVE_COVARIATES,
    seatCurve18,
    graphAndTime6: STANDALONE_GRAPH_AND_TIME_6,
    creatorHalo3: NEUTRAL_DEBUT_CREATOR_HALO_3,
    activeTags: buildLabyrinthLifeTagSet(axes.board, knowHowMode),
    execution: {
      apTurnDragIncidence: stallApLockoutRisk,
      arbitraryChaosIncidence: round4(
        clamp01(
          arbitraryChaosRisk +
            0.12 * excessLiveVoidRatio +
            (hazMoveM.blindVoidPenalty < 0 ? 0.035 : 0),
        ),
      ),
      ruleClutterIncidence,
      flatToothlessIncidence,
      meanTakeThatIncidence: round4(clamp01(directConflictTeeth * (hasSanctuary ? 0.42 : 0.78))),
      tacticalComboCrispnessCentered,
      craftLoopCouplingAlpha,
    },
  };
}

export function assembleDense76Vector(
  bundle: Pick<
    ProjectedCqrFeatureBundle,
    'design' | 'selection' | 'seatCurve18' | 'graphAndTime6' | 'creatorHalo3'
  >,
  yearPublished = MATURE_STANDALONE_YEAR,
  minAge = MATURE_STANDALONE_MIN_AGE,
): number[] {
  const base49 = encodeV3BaseSpline49(bundle.design, bundle.selection, yearPublished, minAge);
  return [...base49, ...bundle.seatCurve18, ...bundle.graphAndTime6, ...bundle.creatorHalo3];
}

export function computeWithinGameExecutionDeltaPts(
  exec: InternalExecutionDiagnostics,
  rm: WithinGameReviewModel,
): number {
  const dAp = clamp(exec.apTurnDragIncidence, 0, 1) - clamp(rm.baselineApRate, 0.02, 0.25);
  const dChaos =
    clamp(exec.arbitraryChaosIncidence, 0, 1) - clamp(rm.baselineChaosRate, 0.02, 0.28);
  const dClutter =
    clamp(exec.ruleClutterIncidence, 0, 1) - clamp(rm.baselineClutterRate, 0.02, 0.25);
  const dFlat = clamp(exec.flatToothlessIncidence, 0, 1) - clamp(rm.baselineFlatRate, 0.01, 0.2);
  const dMean = Math.max(
    0,
    clamp(exec.meanTakeThatIncidence, 0, 1) - clamp(rm.baselineMeanTakeThatRate, 0.05, 0.35),
  );
  const crisp = clamp(exec.tacticalComboCrispnessCentered, -0.5, 0.5);
  const alpha = clamp01(exec.craftLoopCouplingAlpha);

  const direct =
    rm.apDowntimeBeta * dAp +
    rm.chaosRandomBeta * dChaos +
    rm.ruleClutterBeta * dClutter +
    rm.flatToothlessBeta * dFlat +
    rm.takeThatMeanBeta * dMean +
    (rm.agencyComboBeta + 0.25 * rm.goodChaosFunBeta) * crisp;

  const excessDefectLoad = clamp01(
    0.32 * Math.max(0, dChaos) +
      0.28 * Math.max(0, dAp) +
      0.22 * Math.max(0, dFlat) +
      0.18 * Math.max(0, dClutter),
  );
  const craftCancel = -alpha * (1.25 * Math.max(0, rm.visualPraiseBeta)) * excessDefectLoad;
  const compoundCollapse = -0.55 * Math.max(0, excessDefectLoad - 0.24) ** 1.35;

  return round4(direct + craftCancel + compoundCollapse);
}
