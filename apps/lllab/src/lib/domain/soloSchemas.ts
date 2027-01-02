import { THEME_CATALOG } from '@lablife/contract';
import * as v from 'valibot';

export const SoloDatasetKeySchema = v.picklist([
  'bayes-wave65',
  'bayes-wave6',
  'bayes',
  'v7b-cosmo',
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

export const SOLO_DATASET_META: Readonly<
  Record<SoloDatasetKey, { readonly filename: string; readonly label: string }>
> = {
  'bayes-wave65': {
    filename: 'solo-bayes-wave65.sqlite',
    label: 'Wave 6.5 · Extended Space & v3.5 Metrics',
  },
  'bayes-wave6': {
    filename: 'solo-bayes-wave6.sqlite',
    label: 'Wave 6 · Per-Seed Cross-Mode Bayes',
  },
  bayes: { filename: 'solo-bayes.sqlite', label: 'Solo Explorer · Cross-Mode Bayes' },
  'v7b-cosmo': {
    filename: 'solo-v7b-llnn-cosmo.sqlite',
    label: 'Wave 5 Final · solo-v7b Cosmo',
  },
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

/** True for cross-mode Bayes explorer datasets (`bayes-wave65`, `bayes-wave6`, and legacy `bayes`). */
export function isSoloBayesDataset(dataset: SoloDatasetKey | undefined): boolean {
  return dataset === 'bayes-wave65' || dataset === 'bayes-wave6' || dataset === 'bayes';
}

/** Formats a Bayes status `deckMode` wire string into a concise display label. */
export function formatSoloDeckMode(deckMode: string | null | undefined): string | null {
  const trimmed = deckMode?.trim();
  if (!trimmed) return null;
  if (trimmed === 'per-seed') return 'Per-Seed';
  if (trimmed === 'canonical') return 'Canonical';
  return trimmed;
}

export function isSoloOracleTier(tier: string): boolean {
  return tier === 'az_orc' || tier === 'orc128' || tier === 'orc384';
}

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

const Ci80TupleSchema = v.tuple([v.number(), v.number()]);

const SoloRunMetaSchema = v.object({
  runId: v.string(),
  startedAt: v.string(),
  gitSha: v.string(),
  host: v.string(),
  gamesPerTier: v.number(),
  notes: v.string(),
});

const SoloTierEvalSchema = v.object({
  agentTier: v.string(),
  numGames: v.number(),
  winRate: v.number(),
  avgTurns: v.number(),
  avgProgressNorm: v.number(),
  zeroExitRate: v.number(),
  pureRotaryRate: v.number(),
  stallRotaryRate: v.nullable(v.number()),
  uniqueCoordRatio: v.number(),
  charmCmdPickRate: v.number(),
  charmCmdOfferRate: v.number(),
  sanctuaryUseRate: v.number(),
  clutchRate: v.number(),
  walkingDeadFrac: v.number(),
  avgQGap: v.number(),
  avgMaxNoProgress: v.number(),
  minPowerPickRate: v.number(),
  defeatReasons: v.optional(v.record(v.string(), v.number()), {}),
  powerOffered: v.optional(v.array(v.number()), []),
  powerPicked: v.optional(v.array(v.number()), []),
  modeMetrics: v.optional(v.record(v.string(), v.number()), {}),
});
export type SoloTierEval = v.InferOutput<typeof SoloTierEvalSchema>;

const SoloTierDiagnosticsSchema = v.object({
  defeatReasons: v.record(v.string(), v.number()),
  powerOffered: v.array(v.number()),
  powerPicked: v.array(v.number()),
  modeMetrics: v.record(v.string(), v.number()),
});
export type SoloTierDiagnostics = v.InferOutput<typeof SoloTierDiagnosticsSchema>;

export const SoloConfigDetailsResponseSchema = v.object({
  dataset: v.string(),
  configId: v.string(),
  updatedAt: v.optional(v.nullable(v.string())),
  tiers: v.record(v.string(), SoloTierDiagnosticsSchema),
});
export type SoloConfigDetailsResponse = v.InferOutput<typeof SoloConfigDetailsResponseSchema>;

const SoloAudienceCohortScoreSchema = v.object({
  score1To5: v.number(),
  actionApp: v.number(),
});

const SoloAudienceWave2OverlaySchema = v.object({
  unifiedSoloBgg: v.number(),
  unifiedCi80: Ci80TupleSchema,
  poll1PRecPlusPct: v.number(),
  avatarRecPlusPct: v.number(),
  avatarBouncePct: v.number(),
  structuralLiftBgg: v.number(),
  avatarLiftBgg: v.number(),
  byCohortD1To5: v.record(v.string(), v.number()),
});

const SoloAudienceModeOverlaySchema = v.object({
  archetype: v.string(),
  variantId: v.string(),
  unifiedSoloBgg: v.number(),
  baselineSoloBgg: v.optional(v.number()),
  quantSoloCqrBgg: v.number(),
  quantCqr80: v.nullable(Ci80TupleSchema),
  unified1PApprovalPct: v.number(),
  topChoiceSharePct: v.number(),
  pollBestPct: v.optional(v.nullable(v.number())),
  avatarRecPlusPct: v.optional(v.nullable(v.number())),
  avatarBouncePct: v.optional(v.nullable(v.number())),
  mechDeltaBgg: v.optional(v.nullable(v.number())),
  isFinalistUnified: v.optional(v.boolean()),
  isWave2Enhanced: v.optional(v.boolean()),
  r10PolicyUndertrained: v.optional(v.boolean()),
  r10Note: v.optional(v.nullable(v.string())),
  byCohort: v.record(v.string(), SoloAudienceCohortScoreSchema),
  wave2: v.optional(v.nullable(SoloAudienceWave2OverlaySchema)),
});
export type SoloAudienceModeOverlay = v.InferOutput<typeof SoloAudienceModeOverlaySchema>;

const SoloCqrV2FinalistRowSchema = v.object({
  modePrefix: v.string(),
  engineLabel: v.string(),
  archetype: v.string(),
  baselineBgg: v.number(),
  baselineCi80: Ci80TupleSchema,
  baselineRecPlusPct: v.number(),
  baselineAvatarRecPct: v.number(),
  wave2Bgg: v.number(),
  wave2Ci80: Ci80TupleSchema,
  wave2RecPlusPct: v.number(),
  wave2AvatarRecPct: v.number(),
  liftBgg: v.number(),
  avatarLiftBgg: v.number(),
});

const SoloBtTournamentRowSchema = v.object({
  code: v.string(),
  engineLabel: v.string(),
  archetype: v.string(),
  btLogStrength: v.number(),
  meanPairwiseWinRate: v.number(),
  stationarySingleCellAvatarBgg: v.number(),
  btShrinkageAvatarBgg: v.number(),
});

const SoloPortfolioPackageRowSchema = v.object({
  packageId: v.string(),
  label: v.string(),
  modeCount: v.number(),
  soloRulebookPages: v.number(),
  firstNightSmoothStartProb: v.number(),
  directRecPlusProb: v.number(),
  empiricalRulebookBloatDragBgg: v.number(),
  portfolio1PSoloBggV3: v.number(),
  projectedOverall1To6PBoxBgg: v.number(),
});

const SoloCqrV2CalibrationSummarySchema = v.object({
  schemaVersion: v.string(),
  sharedBoxValidation: v.object({
    n: v.number(),
    r2: v.number(),
    mae: v.number(),
    coverage80: v.number(),
    coverage90: v.number(),
  }),
  pollValidation: v.object({
    n: v.number(),
    mae: v.number(),
    spearmanRho: v.number(),
    simplexViolations: v.number(),
  }),
  benchmarkAnchor: v.object({
    n: v.number(),
    r2: v.number(),
    mae: v.number(),
    pearsonR: v.number(),
    spearmanRho: v.number(),
  }),
  hypeAudit: v.object({
    neutralBgg: v.number(),
    hypedBgg: v.number(),
    hypeDeltaBgg: v.number(),
    belowAllFinalists: v.boolean(),
  }),
  finalists: v.array(SoloCqrV2FinalistRowSchema),
  btLeaderboard: v.array(SoloBtTournamentRowSchema),
  portfolioPackages: v.array(SoloPortfolioPackageRowSchema),
});
export type SoloCqrV2CalibrationSummary = v.InferOutput<typeof SoloCqrV2CalibrationSummarySchema>;

const SoloScoreBreakdownSchema = v.object({
  total: v.number(),
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
  passPhase0: v.boolean(),
  notes: v.string(),
});

const SoloAblationEntrySchema = v.object({
  baseConfigId: v.string(),
  ablationConfigId: v.string(),
  ablationKind: v.string(),
  winRateDelta: v.number(),
  progressDelta: v.number(),
  policyJsd: v.number(),
  numSeeds: v.number(),
});
export type SoloAblationEntry = v.InferOutput<typeof SoloAblationEntrySchema>;

const LiveSoloAudienceEvalSchema = v.object({
  profileTier: v.nullable(v.string()),
  soloBgg: v.number(),
  soloBestPct: v.number(),
  soloRecPct: v.number(),
  soloNotRecPct: v.number(),
  puzzleTacticianBgg: v.number(),
  briskLunchbreakBgg: v.number(),
  automaSkepticBgg: v.number(),
  bounceFlags: v.array(v.string()),
  baseMpBgg: v.number(),
  combinedBoxBgg: v.number(),
  soloUpliftDelta: v.number(),
  recommended1POnBox: v.boolean(),
});
export type LiveSoloAudienceEval = v.InferOutput<typeof LiveSoloAudienceEvalSchema>;

const LiveSharedBoxSummarySchema = v.object({
  baseMpBgg: v.number(),
  baseMpBggSource: v.string(),
  soloVoterShare: v.number(),
  bestConfigId: v.string(),
  bestArchetype: v.string(),
  bestLabel: v.string(),
  bestSoloBgg: v.number(),
  combinedBoxBgg: v.number(),
  soloUpliftDelta: v.number(),
  recommended1POnBox: v.boolean(),
  modeCountScored: v.number(),
});
export type LiveSharedBoxSummary = v.InferOutput<typeof LiveSharedBoxSummarySchema>;

const LivePortfolioSingleSchema = v.object({
  configId: v.string(),
  archetype: v.string(),
  label: v.string(),
  soloBgg: v.number(),
  combinedBoxBgg: v.number(),
  soloUpliftDelta: v.number(),
});

const LivePortfolioPairSchema = v.object({
  firstConfigId: v.string(),
  secondConfigId: v.string(),
  firstArchetype: v.string(),
  secondArchetype: v.string(),
  firstLabel: v.string(),
  secondLabel: v.string(),
  envelopeSoloBgg: v.number(),
  pairSoloBgg: v.number(),
  pairCombinedBoxBgg: v.number(),
  pairSoloUpliftDelta: v.number(),
  pairIncrementalUplift: v.number(),
  pairRulesOverheadBgg: v.number(),
  recommendedTwoModes: v.boolean(),
});

const LiveSharedBoxPortfolioSchema = v.object({
  baseMpBgg: v.number(),
  soloVoterShare: v.number(),
  pairRulesOverheadBgg: v.number(),
  candidatesEvaluated: v.number(),
  bestSingle: LivePortfolioSingleSchema,
  bestPair: v.nullable(LivePortfolioPairSchema),
});
export type LiveSharedBoxPortfolio = v.InferOutput<typeof LiveSharedBoxPortfolioSchema>;

const SoloSingleKnobSwapSchema = v.object({
  axis: v.string(),
  fromValue: v.string(),
  toValue: v.string(),
  neighborConfigId: v.string(),
  neighborLabel: v.string(),
  neighborIsControl: v.optional(v.boolean(), false),
  deltaSoloScore: v.number(),
  deltaSoloBgg: v.nullable(v.number()),
  deltaWinRate: v.nullable(v.number()),
});
export type SoloSingleKnobSwap = v.InferOutput<typeof SoloSingleKnobSwapSchema>;

const SoloBayesAudienceResultSchema = v.object({
  modeId: v.string(),
  soloBgg: v.number(),
  soloBestPct: v.number(),
  soloRecPct: v.number(),
  soloNotRecPct: v.number(),
  puzzleTacticianBgg: v.number(),
  briskLunchbreakBgg: v.number(),
  automaSkepticBgg: v.number(),
  bounceFlags: v.array(v.string()),
});

const SoloBayesPortfolioEntrySchema = v.object({
  configId: v.string(),
  archetype: v.string(),
  audience: SoloBayesAudienceResultSchema,
});

const SoloBayesPairUpliftSchema = v.object({
  firstConfigId: v.string(),
  firstArchetype: v.string(),
  secondConfigId: v.string(),
  secondArchetype: v.string(),
  puzzleTacticianBgg: v.number(),
  briskLunchbreakBgg: v.number(),
  automaSkepticBgg: v.number(),
  envelopeSoloBgg: v.number(),
  pairRulesOverheadBgg: v.number(),
  effectivePairSoloBgg: v.number(),
  pairIncrementalUplift: v.number(),
  combinedBoxBgg: v.number(),
  soloUpliftDelta: v.number(),
  recommendedTwoModes: v.boolean(),
});

const SharedBoxPortfolioSummarySchema = v.object({
  baseMpBgg: v.number(),
  soloVoterShare: v.number(),
  pairRulesOverheadBgg: v.number(),
  bestSingle: SoloBayesPortfolioEntrySchema,
  bestSingleCombinedBoxBgg: v.number(),
  bestSingleUpliftDelta: v.number(),
  bestPair: v.nullable(SoloBayesPairUpliftSchema),
  candidatesEvaluated: v.number(),
});

const SoloBayesModeStatusSchema = v.object({
  modeId: v.string(),
  totalCells: v.number(),
  screened: v.number(),
  promoted: v.number(),
  calibrationPairs: v.number(),
  scoreDeltaMean: v.number(),
  scoreDeltaSd: v.number(),
  appealDeltaMean: v.number(),
  appealDeltaSd: v.number(),
  inversionRate: v.optional(v.number()),
  meanHighMinusClb32: v.optional(v.number()),
  deepened: v.optional(v.number()),
  meanHighGames: v.optional(v.number()),
  maxHighGames: v.optional(v.number()),
  activeCells: v.optional(v.number()),
  enabled: v.optional(v.boolean()),
});

const SoloBayesParetoEntrySchema = v.object({
  modeId: v.string(),
  cellKey: v.string(),
  label: v.string(),
  fidelity: v.picklist(['screen', 'high']),
  score: v.number(),
  appeal: v.number(),
});

/** Mirrors `crates/lablife-solo-train/src/bayes/status.rs` `BayesStatusSnapshot`. */
export const SoloBayesStatusSchema = v.object({
  runId: v.string(),
  state: v.optional(v.picklist(['running', 'idle', 'completed', 'stopped'])),
  engineMode: v.optional(v.picklist(['heuristic', 'neural'])),
  deckMode: v.optional(v.string()),
  host: v.optional(v.string()),
  updatedAt: v.optional(v.string()),
  iteration: v.number(),
  totalCoherentCells: v.number(),
  activeGridSize: v.optional(v.number()),
  maxCellGames: v.optional(v.number()),
  deepenedCells: v.optional(v.number()),
  configUpdatedAt: v.nullish(v.string()),
  enabledModes: v.optional(v.array(v.string())),
  warning: v.nullish(v.string()),
  baseMpBgg: v.number(),
  soloVoterShare: v.number(),
  modes: v.array(SoloBayesModeStatusSchema),
  paretoHypervolume: v.number(),
  paretoFrontier: v.array(SoloBayesParetoEntrySchema),
  portfolio: v.nullable(SharedBoxPortfolioSummarySchema),
});
export type SoloBayesStatus = v.InferOutput<typeof SoloBayesStatusSchema>;

const SoloConfigEntrySchema = v.object({
  configId: v.string(),
  archetype: v.string(),
  label: v.string(),
  isControl: v.boolean(),
  commonAxes: v.array(v.string()),
  score: SoloScoreBreakdownSchema,
  tiers: v.array(SoloTierEvalSchema),
  liveAudience: v.optional(v.nullable(LiveSoloAudienceEvalSchema)),
});
export type SoloConfigEntry = v.InferOutput<typeof SoloConfigEntrySchema>;

const SoloWavePointSchema = v.object({
  waveKey: SoloDatasetKeySchema,
  waveLabel: v.string(),
  evalFamily: v.picklist(['neural', 'cpu']),
  gamesPerTier: v.number(),
  configCount: v.number(),
  bestConfigLabel: v.string(),
  bestTotal: v.number(),
  bestBgg: v.nullable(v.number()),
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
  primaryWinRate: v.nullable(v.number()),
  victoryLapFrac: v.nullable(v.number()),
});
export type SoloWavePoint = v.InferOutput<typeof SoloWavePointSchema>;

const SoloEvaluatedVariationSchema = v.object({
  label: v.string(),
  wave: v.optional(v.string(), ''),
  status: v.optional(v.string(), 'tested'),
  change: v.string(),
  finding: v.string(),
});

const SoloUpcomingVariationSchema = v.object({
  name: v.string(),
  hypothesis: v.string(),
  targetMetric: v.optional(v.string(), ''),
});

const SoloRulesModeSchema = v.object({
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

export const SoloDatasetPayloadSchema = v.object({
  ready: v.boolean(),
  dataset: SoloDatasetKeySchema,
  availableDatasets: v.array(SoloDatasetKeySchema),
  datasetLabels: v.record(v.string(), v.string()),
  sourceFile: v.string(),
  updatedAt: v.nullable(v.string()),
  run: v.nullable(SoloRunMetaSchema),
  configs: v.array(SoloConfigEntrySchema),
  ablations: v.array(SoloAblationEntrySchema),
  audienceStudyLabel: v.nullable(v.string()),
  audienceByArchetype: v.record(v.string(), SoloAudienceModeOverlaySchema),
  audienceByVariant: v.record(v.string(), SoloAudienceModeOverlaySchema),
  audienceCalibration: v.nullable(SoloCqrV2CalibrationSummarySchema),
  liveSharedBoxSummary: v.optional(v.nullable(LiveSharedBoxSummarySchema)),
  livePortfolio: v.optional(v.nullable(LiveSharedBoxPortfolioSchema)),
  singleKnobSwapsByConfig: v.optional(v.record(v.string(), v.array(SoloSingleKnobSwapSchema)), {}),
  tierDiagnosticsDeferred: v.optional(v.boolean()),
  bayesStatus: v.optional(v.nullable(SoloBayesStatusSchema)),
  convergenceByArchetype: v.record(v.string(), v.array(SoloWavePointSchema)),
  rulesReport: v.nullable(SoloRulesReportSchema),
});
export type SoloDatasetPayload = v.InferOutput<typeof SoloDatasetPayloadSchema>;
