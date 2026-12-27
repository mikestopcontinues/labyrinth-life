import { THEME_CATALOG } from '@lablife/contract';
import * as v from 'valibot';

export const SoloDatasetKeySchema = v.picklist([
  'v7',
  'wave55',
  'wave5',
  'wave45',
  'wave4',
  'v6',
  'wave35',
  'wave3',
  'phase2',
  'wave25',
  'wave2',
  'phase15',
  'phase1',
  'phase0',
]);
export type SoloDatasetKey = v.InferOutput<typeof SoloDatasetKeySchema>;

export const SOLO_DATASET_KEYS: readonly SoloDatasetKey[] = [
  'v7',
  'wave55',
  'wave5',
  'wave45',
  'wave4',
  'v6',
  'wave35',
  'wave3',
  'phase2',
  'wave25',
  'wave2',
  'phase15',
  'phase1',
  'phase0',
];

export const SOLO_DATASET_META: Readonly<
  Record<SoloDatasetKey, { readonly filename: string; readonly label: string }>
> = {
  v7: { filename: 'solo-v7-final.sqlite', label: 'Wave 5 Final · solo-v7 AZ' },
  wave55: { filename: 'solo-wave55.sqlite', label: 'Wave 5.5 · Centering' },
  wave5: { filename: 'solo-wave5.sqlite', label: 'Wave 5 · 8.00+' },
  wave45: { filename: 'solo-wave45.sqlite', label: 'Wave 4.5 · Stacked' },
  wave4: { filename: 'solo-wave4.sqlite', label: 'Wave 4 · Breakthroughs' },
  v6: { filename: 'solo-v6-final.sqlite', label: 'Wave 3.5 Final · solo-v6 AZ' },
  wave35: { filename: 'solo-wave35.sqlite', label: 'Wave 3.5 · Zero-BFS' },
  wave3: { filename: 'solo-wave3.sqlite', label: 'Wave 3 · Unified' },
  phase2: { filename: 'solo-phase2.sqlite', label: 'Phase 2 · AlphaZero' },
  wave25: { filename: 'solo-wave25.sqlite', label: 'Wave 2.5 · Refined' },
  wave2: { filename: 'solo-wave2.sqlite', label: 'Wave 2 · Enhanced' },
  phase15: { filename: 'solo-phase15.sqlite', label: 'Phase 1.5 · Ablated' },
  phase1: { filename: 'solo-phase1.sqlite', label: 'Phase 1 · Calibrated' },
  phase0: { filename: 'solo-sweep.sqlite', label: 'Sweep · solo-sweep.sqlite' },
};

/** Chronological wave progression for per-game Convergence charts. */
export const SOLO_CONVERGENCE_WAVES: readonly {
  readonly key: SoloDatasetKey;
  readonly shortLabel: string;
}[] = [
  { key: 'phase1', shortLabel: 'P1' },
  { key: 'phase15', shortLabel: 'P1.5' },
  { key: 'wave2', shortLabel: 'W2' },
  { key: 'wave25', shortLabel: 'W2.5' },
  { key: 'phase2', shortLabel: 'v5 AZ' },
  { key: 'wave3', shortLabel: 'W3' },
  { key: 'wave35', shortLabel: 'W3.5' },
  { key: 'v6', shortLabel: 'v6 AZ' },
  { key: 'wave4', shortLabel: 'W4' },
  { key: 'wave45', shortLabel: 'W4.5' },
  { key: 'wave5', shortLabel: 'W5' },
  { key: 'wave55', shortLabel: 'W5.5' },
  { key: 'v7', shortLabel: 'v7 AZ' },
];

export const SOLO_ORACLE_TIERS = ['az_orc', 'orc128', 'orc384'] as const;

export function isSoloOracleTier(tier: string): boolean {
  return tier === 'az_orc' || tier === 'orc128' || tier === 'orc384';
}

export const SOLO_TIER_ORDER = [
  'rnd',
  'grd',
  'clb32',
  'exp128',
  'pol',
  'az',
  'orc128',
  'orc384',
  'az_orc',
] as const;
export type SoloTierKey = (typeof SOLO_TIER_ORDER)[number];

export const SOLO_TIER_LABELS: Readonly<
  Record<string, { readonly short: string; readonly full: string }>
> = {
  rnd: { short: 'Rnd', full: 'Random' },
  grd: { short: 'Grd', full: 'Greedy' },
  clb32: { short: 'Clb32', full: 'Club (32)' },
  exp128: { short: 'Exp128', full: 'Expert (128)' },
  pol: { short: 'Pol', full: 'Neural Policy' },
  az: { short: 'AZ', full: 'AlphaZero' },
  orc128: { short: 'Orc128', full: 'Oracle (128)' },
  orc384: { short: 'Orc384', full: 'Oracle (384)' },
  az_orc: { short: 'AZ-Orc', full: 'AlphaZero Oracle' },
};

/** Canonical Rust `Power::ALL` 16-power index order sourced from `@lablife/contract`. */
export const SOLO_POWER_ORDER: readonly string[] = THEME_CATALOG.powers.map((power) => power.id);

export const SOLO_COHORT_ORDER = [
  { key: 'S1_brisk_spatial_solitaire_addicts', label: 'Brisk Solitaire' },
  { key: 'S2_tactical_combo_threat_battlers', label: 'Tactical Battlers' },
  { key: 'S3_euro_contract_deduction_optimizers', label: 'Euro Optimizers' },
  { key: 'S4_push_your_luck_emergent_delvers', label: 'Push-Your-Luck' },
  { key: 'S5_multiplayer_box_solo_skeptics', label: 'Solo Skeptics' },
] as const;

/** Labyrinth Life C1..C6 shared-box buyer cohorts ordered by effective solo rater share. */
export const SOLO_SHARED_BOX_COHORTS = [
  { key: 'C6_CozySpatial', label: 'Cozy Spatial', sharePct: 31.8 },
  { key: 'C5_EuroPurist', label: 'Euro Purists', sharePct: 21.9 },
  { key: 'C3_ThemeComboist', label: 'Theme Comboists', sharePct: 21.8 },
  { key: 'C4_AbstractStrategist', label: 'Abstract Strategists', sharePct: 10.9 },
  { key: 'C2_SpatialMischief', label: 'Spatial Mischief', sharePct: 7.9 },
  { key: 'C1_PowerTactician', label: 'Power Tacticians', sharePct: 5.7 },
] as const;

export const SOLO_ARCHETYPE_LABELS: Readonly<Record<string, string>> = {
  'usurpers-wake': "Usurper's Wake",
  'devils-arithmetic': "Devil's Arithmetic",
  'the-other-you': 'The Other You',
  'no-honor-among-thieves': 'No Honor Among Thieves',
  'the-ferryman': 'The Ferryman',
  'shadow-hunt': 'Shadow Hunt',
  'ouroboros-hex': 'Ouroboros Hex',
  'patron-tour': 'The Grand Tour',
};

export type SoloPillarKey = 'sk' | 'dr' | 'tn' | 'ae' | 'sf' | 'mn';

export const SOLO_PILLARS: readonly {
  readonly key: SoloPillarKey;
  readonly short: string;
  readonly label: string;
  readonly weightPct: number;
}[] = [
  { key: 'sk', short: 'SK', label: 'Skill', weightPct: 25 },
  { key: 'dr', short: 'DR', label: 'Deck Reuse', weightPct: 20 },
  { key: 'tn', short: 'TN', label: 'Tension', weightPct: 20 },
  { key: 'ae', short: 'AE', label: 'Anti-Exploit', weightPct: 15 },
  { key: 'sf', short: 'SF', label: 'Spatial Flow', weightPct: 10 },
  { key: 'mn', short: 'MN', label: 'Meaningfulness', weightPct: 10 },
];

export interface SoloRunMeta {
  readonly runId: string;
  readonly startedAt: string;
  readonly gitSha: string;
  readonly host: string;
  readonly gamesPerTier: number;
  readonly notes: string;
}

export interface SoloTierEval {
  readonly agentTier: string;
  readonly numGames: number;
  readonly winRate: number;
  readonly avgTurns: number;
  readonly avgProgressNorm: number;
  readonly zeroExitRate: number;
  readonly pureRotaryRate: number;
  readonly stallRotaryRate: number | null;
  readonly uniqueCoordRatio: number;
  readonly charmCmdPickRate: number;
  readonly charmCmdOfferRate: number;
  readonly sanctuaryUseRate: number;
  readonly clutchRate: number;
  readonly walkingDeadFrac: number;
  readonly avgQGap: number;
  readonly avgMaxNoProgress: number;
  readonly minPowerPickRate: number;
  readonly defeatReasons: Readonly<Record<string, number>>;
  readonly powerOffered: readonly number[];
  readonly powerPicked: readonly number[];
  readonly modeMetrics: Readonly<Record<string, number>>;
}

export interface SoloAudienceCohortScore {
  readonly score1To5: number;
  readonly actionApp: number;
}

export interface SoloAudienceWave2Overlay {
  readonly unifiedSoloBgg: number;
  readonly unifiedCi80: readonly [number, number];
  readonly poll1PRecPlusPct: number;
  readonly avatarRecPlusPct: number;
  readonly avatarBouncePct: number;
  readonly structuralLiftBgg: number;
  readonly avatarLiftBgg: number;
  readonly byCohortD1To5: Readonly<Record<string, number>>;
}

export interface SoloAudienceModeOverlay {
  readonly archetype: string;
  readonly variantId: string;
  readonly unifiedSoloBgg: number;
  readonly baselineSoloBgg?: number;
  readonly quantSoloCqrBgg: number;
  readonly quantCqr80: readonly [number, number] | null;
  readonly unified1PApprovalPct: number;
  readonly topChoiceSharePct: number;
  readonly pollBestPct?: number | null;
  readonly avatarRecPlusPct?: number | null;
  readonly avatarBouncePct?: number | null;
  readonly mechDeltaBgg?: number | null;
  readonly isFinalistUnified?: boolean;
  readonly isWave2Enhanced?: boolean;
  readonly r10PolicyUndertrained?: boolean;
  readonly r10Note?: string | null;
  readonly byCohort: Readonly<Record<string, SoloAudienceCohortScore>>;
  readonly wave2?: SoloAudienceWave2Overlay | null;
}

export interface SoloCqrV2FinalistRow {
  readonly modePrefix: string;
  readonly engineLabel: string;
  readonly archetype: string;
  readonly baselineBgg: number;
  readonly baselineCi80: readonly [number, number];
  readonly baselineRecPlusPct: number;
  readonly baselineAvatarRecPct: number;
  readonly wave2Bgg: number;
  readonly wave2Ci80: readonly [number, number];
  readonly wave2RecPlusPct: number;
  readonly wave2AvatarRecPct: number;
  readonly liftBgg: number;
  readonly avatarLiftBgg: number;
}

export interface SoloBtTournamentRow {
  readonly code: string;
  readonly engineLabel: string;
  readonly archetype: string;
  readonly btLogStrength: number;
  readonly meanPairwiseWinRate: number;
  readonly stationarySingleCellAvatarBgg: number;
  readonly btShrinkageAvatarBgg: number;
}

export interface SoloPortfolioPackageRow {
  readonly packageId: string;
  readonly label: string;
  readonly modeCount: number;
  readonly soloRulebookPages: number;
  readonly firstNightSmoothStartProb: number;
  readonly directRecPlusProb: number;
  readonly empiricalRulebookBloatDragBgg: number;
  readonly portfolio1PSoloBggV3: number;
  readonly projectedOverall1To6PBoxBgg: number;
}

export interface SoloCqrV2CalibrationSummary {
  readonly schemaVersion: string;
  readonly sharedBoxValidation: {
    readonly n: number;
    readonly r2: number;
    readonly mae: number;
    readonly coverage80: number;
    readonly coverage90: number;
  };
  readonly pollValidation: {
    readonly n: number;
    readonly mae: number;
    readonly spearmanRho: number;
    readonly simplexViolations: number;
  };
  readonly benchmarkAnchor: {
    readonly n: number;
    readonly r2: number;
    readonly mae: number;
    readonly pearsonR: number;
    readonly spearmanRho: number;
  };
  readonly hypeAudit: {
    readonly neutralBgg: number;
    readonly hypedBgg: number;
    readonly hypeDeltaBgg: number;
    readonly belowAllFinalists: boolean;
  };
  readonly finalists: readonly SoloCqrV2FinalistRow[];
  readonly btLeaderboard: readonly SoloBtTournamentRow[];
  readonly portfolioPackages: readonly SoloPortfolioPackageRow[];
}

export interface SoloScoreBreakdown {
  readonly total: number;
  readonly sk: number;
  readonly dr: number;
  readonly tn: number;
  readonly ae: number;
  readonly sf: number;
  readonly mn: number;
  readonly passPhase0: boolean;
  readonly notes: string;
}

export interface SoloAblationEntry {
  readonly baseConfigId: string;
  readonly ablationConfigId: string;
  readonly ablationKind: string;
  readonly winRateDelta: number;
  readonly progressDelta: number;
  readonly policyJsd: number;
  readonly numSeeds: number;
}

export interface SoloConfigEntry {
  readonly configId: string;
  readonly archetype: string;
  readonly label: string;
  readonly isControl: boolean;
  readonly commonAxes: readonly string[];
  readonly score: SoloScoreBreakdown;
  readonly tiers: readonly SoloTierEval[];
}

export interface SoloWavePoint {
  readonly waveKey: SoloDatasetKey;
  readonly waveLabel: string;
  readonly evalFamily: 'neural' | 'cpu';
  readonly gamesPerTier: number;
  readonly configCount: number;
  readonly bestConfigLabel: string;
  readonly bestTotal: number;
  readonly bestBgg: number | null;
  readonly sk: number;
  readonly dr: number;
  readonly tn: number;
  readonly ae: number;
  readonly sf: number;
  readonly mn: number;
  readonly primaryWinRate: number | null;
  readonly victoryLapFrac: number | null;
}

export const SoloEvaluatedVariationSchema = v.object({
  label: v.string(),
  wave: v.optional(v.string(), ''),
  status: v.optional(v.string(), 'tested'),
  change: v.string(),
  finding: v.string(),
});

export const SoloUpcomingVariationSchema = v.object({
  name: v.string(),
  hypothesis: v.string(),
  targetMetric: v.optional(v.string(), ''),
});

export const SoloRulesModeSchema = v.object({
  archetype: v.string(),
  name: v.string(),
  tagline: v.optional(v.string(), ''),
  currentChampionLabel: v.optional(v.string(), ''),
  setup: v.optional(v.array(v.string()), []),
  turnStructure: v.optional(v.array(v.string()), []),
  specialRules: v.optional(v.array(v.string()), []),
  winLoss: v.object({
    win: v.string(),
    loss: v.string(),
    difficultyLadder: v.optional(v.array(v.string()), []),
  }),
  evaluatedVariations: v.optional(v.array(SoloEvaluatedVariationSchema), []),
  upcomingWave3Variations: v.optional(v.array(SoloUpcomingVariationSchema), []),
});

export const SoloRulesReportSchema = v.object({
  schemaVersion: v.string(),
  updatedAt: v.optional(v.string(), ''),
  title: v.optional(v.string(), '1P Solo Modes · Rules & Variations'),
  modes: v.array(SoloRulesModeSchema),
});

export type SoloRulesModeSpec = v.InferOutput<typeof SoloRulesModeSchema>;
export type SoloRulesReport = v.InferOutput<typeof SoloRulesReportSchema>;

export interface SoloDatasetPayload {
  readonly ready: boolean;
  readonly dataset: SoloDatasetKey;
  readonly availableDatasets: readonly SoloDatasetKey[];
  readonly datasetLabels: Readonly<Record<SoloDatasetKey, string>>;
  readonly sourceFile: string;
  readonly updatedAt: string | null;
  readonly run: SoloRunMeta | null;
  readonly configs: readonly SoloConfigEntry[];
  readonly ablations: readonly SoloAblationEntry[];
  readonly audienceStudyLabel: string | null;
  readonly audienceByArchetype: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly audienceByVariant: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly audienceCalibration: SoloCqrV2CalibrationSummary | null;
  readonly convergenceByArchetype: Readonly<Record<string, readonly SoloWavePoint[]>>;
  readonly rulesReport: SoloRulesReport | null;
}
