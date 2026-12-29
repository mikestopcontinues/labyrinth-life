import { AXIS_OPTION_VALUES, SWEEP_AXIS_OPTION_VALUES } from '@lablife/contract';
import * as v from 'valibot';
import { SweepConfigSchema } from './sweepSchemas';
import { ScreenFingerprintsSchema } from './syncRouting';

export const DatasetEpochSchema = v.picklist(['mp']);
export type DatasetEpoch = v.InferOutput<typeof DatasetEpochSchema>;

const optionalOrEmpty = <T extends readonly [string, ...string[]]>(values: T) =>
  v.optional(v.union([v.picklist(values), v.literal('')]));

const AxesSchema = v.object({
  board: v.picklist(AXIS_OPTION_VALUES.board),
  turn_order: v.picklist(AXIS_OPTION_VALUES.turn_order),
  hazards: v.picklist(AXIS_OPTION_VALUES.hazards),
  void_rule: v.picklist(SWEEP_AXIS_OPTION_VALUES.void_rule),
  hazard_move: v.picklist(AXIS_OPTION_VALUES.hazard_move),
  luck: v.picklist(AXIS_OPTION_VALUES.luck),
  sanctuary_slot: v.picklist(AXIS_OPTION_VALUES.sanctuary_slot),
  sanctuary_mode: v.picklist(AXIS_OPTION_VALUES.sanctuary_mode),
  command: v.picklist(AXIS_OPTION_VALUES.command),
  rules_weight: v.number(),
  know_how_override: optionalOrEmpty(AXIS_OPTION_VALUES.know_how_override),
  target_offset: v.nullish(v.number()),
  deck_exhaustion: optionalOrEmpty(AXIS_OPTION_VALUES.deck_exhaustion),
  move_steps: v.optional(v.picklist(['5'] as const)),
  power_use: v.optional(v.picklist(AXIS_OPTION_VALUES.power_use)),
  fresh_hex: v.optional(v.picklist(AXIS_OPTION_VALUES.fresh_hex)),
  goal_swap: v.optional(v.picklist(AXIS_OPTION_VALUES.goal_swap)),
  market_mode: optionalOrEmpty(AXIS_OPTION_VALUES.market_mode),
  chapters_mode: optionalOrEmpty(AXIS_OPTION_VALUES.chapters_mode),
  side_hustle_mode: optionalOrEmpty(AXIS_OPTION_VALUES.side_hustle_mode),
  greed_reinvention: optionalOrEmpty(AXIS_OPTION_VALUES.greed_reinvention),
  last_lap_finale: optionalOrEmpty(AXIS_OPTION_VALUES.last_lap_finale),
  mid_stride_play: optionalOrEmpty(AXIS_OPTION_VALUES.mid_stride_play),
  creativity_mode: optionalOrEmpty(AXIS_OPTION_VALUES.creativity_mode),
  faith_mode: optionalOrEmpty(AXIS_OPTION_VALUES.faith_mode),
  two_player_mode: optionalOrEmpty(AXIS_OPTION_VALUES.two_player_mode),
});

export type ConfigAxes = v.InferOutput<typeof AxesSchema>;

const IntervalTupleSchema = v.tuple([v.number(), v.number()]);
const FourTargetsTupleSchema = v.tuple([v.number(), v.number(), v.number(), v.number()]);

const AiMetricsSchema = v.object({
  raw: v.number(),
  raw246: v.number(),
  eb246: v.number(),
  eb5: v.optional(v.number()),
  se: v.optional(v.number()),
  stratumMu0: v.optional(v.number()),
  ci90Lo: v.optional(v.number()),
  ci90Hi: v.optional(v.number()),
  ci95Lo: v.optional(v.number()),
  ci95Hi: v.optional(v.number()),
  pGatePass: v.optional(v.number()),
  avgN: v.number(),
  skill: v.number(),
  pacing: v.number(),
  arc: v.number(),
  fairness: v.number(),
  turns: v.number(),
  p95: v.number(),
  sdPct: v.number(),
  lossPct: v.number(),
  ded: v.number(),
  vl: v.number(),
});

const TargetOptSchema = v.object({
  optimal: v.tuple([v.number(), v.number(), v.number(), v.number(), v.number()]),
  monotonic: v.tuple([v.number(), v.number(), v.number(), v.number(), v.number()]),
  atBounds: v.tuple([v.boolean(), v.boolean(), v.boolean(), v.boolean(), v.boolean()]),
  range: v.tuple([v.number(), v.number()]),
});

export type TargetOpt = v.InferOutput<typeof TargetOptSchema>;

const TargetCurvePointSchema = v.object({
  players: v.number(),
  target: v.number(),
  n: v.number(),
  isOpt: v.boolean(),
  pm: v.number(),
  se: v.number(),
  ci90Lo: v.number(),
  ci90Hi: v.number(),
  turns: v.number(),
  p95: v.optional(v.number()),
  sdPct: v.number(),
  skill: v.number(),
  pacing: v.number(),
  arc: v.number(),
  fairness: v.number(),
  lossPct: v.number(),
  pOk: v.number(),
  bggDelta: v.optional(v.number()),
  jointP: v.number(),
  cellKey: v.optional(v.string()),
});

export type TargetCurvePoint = v.InferOutput<typeof TargetCurvePointSchema>;

const TargetBellPointSchema = v.object({
  target: v.number(),
  densityPct: v.number(),
});

const PlayerTargetPosteriorSchema = v.object({
  players: v.number(),
  targets: v.array(v.number()),
  probByTarget: v.record(v.string(), v.number()),
  bellCurve: v.array(TargetBellPointSchema),
  modeTarget: v.number(),
  modeProb: v.number(),
  meanTarget: v.number(),
  sdTarget: v.number(),
  ci90: IntervalTupleSchema,
  withinOneProb: v.number(),
  confidenceLevel: v.picklist(['high', 'moderate', 'low']),
  maxDensityPct: v.number(),
});

export type PlayerTargetPosterior = v.InferOutput<typeof PlayerTargetPosteriorSchema>;

export const PriorityRequestSchema = v.object({
  id: v.string(),
  axes: AxesSchema,
  players: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(5)),
  target: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(50)),
  minGames: v.pipe(v.number(), v.integer(), v.minValue(4), v.maxValue(360)),
  requestedAt: v.string(),
  cellKey: v.optional(v.string()),
});

export type PriorityRequest = v.InferOutput<typeof PriorityRequestSchema>;

export const PriorityRequestsFileSchema = v.object({
  version: v.literal(1),
  requests: v.array(PriorityRequestSchema),
});

const BayesRecordSchema = v.object({
  source: v.picklist(['surrogate', 'measured']),
  joint5Mean: v.number(),
  joint5Sd: v.number(),
  joint5Ci90: IntervalTupleSchema,
  joint5Ci95: IntervalTupleSchema,
  bggCi90: IntervalTupleSchema,
  pGatePass: v.number(),
  pPareto: v.number(),
  pTopK: v.number(),
  acquisitionScore: v.number(),
  acquisitionBucket: v.picklist(['lucb', 'coverage', 'settled', 'pruned', 'verified', 'surrogate']),
  nextTargetP: v.optional(v.number()),
  minCellN: v.number(),
  maxCellN: v.number(),
  totalGames: v.number(),
  targetOpt: v.optional(TargetOptSchema),
});

export const BayesianRunSchema = v.object({
  status: v.picklist(['idle', 'seeding', 'running', 'paused', 'complete']),
  iteration: v.number(),
  activeGridSize: v.number(),
  measuredConfigs: v.number(),
  totalGames: v.number(),
  totalLeaves: v.number(),
  throughputEvalsPerSec: v.number(),
  paretoHypervolume: v.number(),
  paretoFrontierCount: v.number(),
  topJoint5: v.number(),
  topJoint5Ci90: IntervalTupleSchema,
  topConfigKey: v.string(),
  acquisitionMix: v.object({
    lucbFrac: v.number(),
    coverageFrac: v.number(),
  }),
  updatedAt: v.string(),
});

const CohortScoreSchema = v.object({
  id: v.string(),
  bgg: v.number(),
  churn: v.number(),
});

const PollEntrySchema = v.object({
  p: v.number(),
  min: v.number(),
  waitSec: v.number(),
  best: v.number(),
  rec: v.number(),
  notRec: v.number(),
  verdict: v.union([
    v.literal('best'),
    v.literal('recommended'),
    v.literal('situational'),
    v.literal('not_recommended'),
  ]),
});

const AudienceMetricsSchema = v.object({
  coalition: v.number(),
  bggNorm100: v.number(),
  coreBgg: v.number(),
  addrBgg: v.number(),
  buyerBgg: v.number(),
  churnPct: v.number(),
  strategy24p: v.number(),
  social46p: v.number(),
  lossAversion: v.number(),
  teachMin: v.number(),
  weight: v.number(),
  playTimeMin: v.number(),
  sweetMaxP: v.number(),
  bestAt: v.string(),
  paretoAudience: v.boolean(),
  cqrBgg: v.optional(v.number()),
  cqrCatalogBgg: v.optional(v.number()),
  cqrExecDelta: v.optional(v.number()),
  cqr80: v.optional(IntervalTupleSchema),
  cqr90: v.optional(IntervalTupleSchema),
  probBgg750: v.optional(v.number()),
  probBgg785: v.optional(v.number()),
  frictions: v.array(v.string()),
  cohorts: v.array(CohortScoreSchema),
  poll: v.array(PollEntrySchema),
});

const PlayerCellSchema = v.object({
  p: v.number(),
  t: v.number(),
  n: v.number(),
  pm: v.number(),
  sk: v.number(),
  pc: v.number(),
  ar: v.number(),
  fr: v.number(),
  tr: v.number(),
  p95: v.number(),
  sd: v.number(),
  ls: v.number(),
  vl: v.number(),
  de: v.number(),
  ok: v.boolean(),
  se: v.optional(v.number()),
  ci90: v.optional(IntervalTupleSchema),
  pOk: v.optional(v.number()),
});

export const JointRecordSchema = v.object({
  key: v.string(),
  id: v.string(),
  label: v.string(),
  tags: v.array(v.string()),
  coherent: v.boolean(),
  okAll: v.boolean(),
  axes: AxesSchema,
  ai: AiMetricsSchema,
  audience: AudienceMetricsSchema,
  bayes: v.optional(BayesRecordSchema),
  jointScore: v.number(),
  jointScore5p: v.optional(v.number()),
  cells: v.array(PlayerCellSchema),
  cellCount: v.optional(v.number()),
  jointParetoStd: v.boolean(),
});

export type JointRecord = v.InferOutput<typeof JointRecordSchema>;

export const JointConfigDetailSchema = v.object({
  key: v.string(),
  cells: v.array(PlayerCellSchema),
  cohorts: v.array(CohortScoreSchema),
  poll: v.array(PollEntrySchema),
  frictions: v.array(v.string()),
  targetOpt: v.optional(TargetOptSchema),
  targetCurves: v.optional(v.array(TargetCurvePointSchema)),
  targetPosteriors: v.optional(v.array(PlayerTargetPosteriorSchema)),
});

export type JointConfigDetail = v.InferOutput<typeof JointConfigDetailSchema>;

const TargetOverrideSummarySchema = v.object({
  dAi5: v.number(),
  dBgg: v.number(),
  dJoint5: v.number(),
  dTurns: v.number(),
  activeTargets: FourTargetsTupleSchema,
});

export type TargetOverrideSummary = v.InferOutput<typeof TargetOverrideSummarySchema>;

export const AppliedTargetOverridesSchema = v.object({
  record: JointRecordSchema,
  detail: v.nullable(JointConfigDetailSchema),
  isOverridden: v.boolean(),
  activeTargets: v.nullable(FourTargetsTupleSchema),
  overrideSummary: v.nullable(TargetOverrideSummarySchema),
});

export type AppliedTargetOverrides = v.InferOutput<typeof AppliedTargetOverridesSchema>;

export const RulesPayloadSchema = v.object({
  ready: v.boolean(),
  epoch: DatasetEpochSchema,
  availableEpochs: v.array(DatasetEpochSchema),
  bayesianRun: v.nullable(BayesianRunSchema),
  model: v.nullable(v.string()),
  sourceFile: v.nullable(v.string()),
  records: v.array(JointRecordSchema),
  topPeakKey: v.nullable(v.string()),
  initialDetails: v.record(v.string(), JointConfigDetailSchema),
  activeSweepConfig: v.nullable(SweepConfigSchema),
  generatedAt: v.nullable(v.string()),
  snapshotVersion: v.optional(v.nullable(v.string())),
});

export type RulesPayload = v.InferOutput<typeof RulesPayloadSchema>;

export const TunerNeighborhoodPayloadSchema = v.object({
  records: v.array(JointRecordSchema),
  details: v.record(v.string(), JointConfigDetailSchema),
  synthesizedKeys: v.array(v.string()),
});

export type TunerNeighborhoodPayload = v.InferOutput<typeof TunerNeighborhoodPayloadSchema>;

const ConvergencePointSchema = v.object({
  iteration: v.number(),
  cumulativeGames: v.number(),
  measuredConfigs: v.number(),
  paretoHypervolume: v.number(),
  topEb5: v.number(),
  topJoint5: v.number(),
  topJoint5Ci90: IntervalTupleSchema,
  frontierWidthMean: v.number(),
  timestamp: v.string(),
  eventNote: v.optional(v.string()),
});

export type ConvergencePoint = v.InferOutput<typeof ConvergencePointSchema>;

const LoopEntrySchema = v.object({
  loop: v.number(),
  name: v.string(),
  model: v.optional(v.string()),
  completedAt: v.string(),
  totalConfigs: v.number(),
  cumulativeGames: v.number(),
  datasetFile: v.optional(v.string()),
  audienceModelCommit: v.optional(v.string()),
  epoch: v.optional(v.string()),
  mode: v.optional(v.picklist(['factorial', 'asha', 'bayesian-streaming'])),
  paretoHypervolume: v.optional(v.number()),
  topEb5: v.optional(v.number()),
  topJoint5: v.optional(v.number()),
  topJoint5Ci90: v.optional(IntervalTupleSchema),
  bestConfigKey: v.optional(v.string()),
  configsEvaluated: v.optional(v.number()),
  activeGridSize: v.optional(v.number()),
  promotedCount: v.optional(v.number()),
  prunedCount: v.optional(v.number()),
  acquisitionStrategy: v.optional(v.string()),
  convergenceHistory: v.optional(v.array(ConvergencePointSchema)),
  summary: v.string(),
  keyDiscoveries: v.array(v.string()),
  nextOpportunities: v.array(v.string()),
});

export const LoopsFileSchema = v.object({
  schemaVersion: v.number(),
  updatedAt: v.string(),
  loops: v.array(LoopEntrySchema),
});

/* Extensible Peer Manifest & Dynamic Page Contract */

const ManifestDatasetSchema = v.object({
  id: v.string(),
  file: v.string(),
  title: v.string(),
  owner: v.optional(v.string()),
  kind: v.optional(v.string()),
  description: v.optional(v.string()),
  updatedAt: v.optional(v.string()),
});

const ResolvedManifestDatasetSchema = v.object({
  ...ManifestDatasetSchema.entries,
  size: v.nullable(v.number()),
  mtimeIso: v.nullable(v.string()),
});

const ReportSectionSchema = v.picklist(['rules', 'audience']);
export type ReportSection = v.InferOutput<typeof ReportSectionSchema>;

const ManifestPageSchema = v.object({
  slug: v.string(),
  title: v.string(),
  section: v.optional(ReportSectionSchema),
  subsection: v.optional(v.string()),
  owner: v.optional(v.string()),
  summary: v.optional(v.string()),
  generatedAt: v.optional(v.string()),
  supersededBy: v.optional(v.string()),
  specFile: v.optional(v.string()),
  route: v.optional(v.string()),
});
export type ManifestPage = v.InferOutput<typeof ManifestPageSchema>;

export const ResolvedManifestSchema = v.object({
  dataDir: v.string(),
  fingerprint: v.string(),
  screens: ScreenFingerprintsSchema,
  updatedAt: v.nullable(v.string()),
  datasets: v.array(ResolvedManifestDatasetSchema),
  pages: v.array(ManifestPageSchema),
  hasManifestFile: v.boolean(),
});

export type ResolvedManifest = v.InferOutput<typeof ResolvedManifestSchema>;

export const LoopsPayloadSchema = v.object({
  loops: v.nullable(LoopsFileSchema),
  loopsMtime: v.nullable(v.string()),
  datasets: v.array(
    v.object({
      ...ResolvedManifestDatasetSchema.entries,
      sizeLabel: v.string(),
    }),
  ),
  dataDir: v.string(),
});

export type LoopsPayload = v.InferOutput<typeof LoopsPayloadSchema>;

export function resolveReportSection(page: {
  readonly section?: string | undefined;
  readonly owner?: string | undefined;
}): ReportSection {
  if (page.section === 'rules' || page.section === 'audience') return page.section;
  if (page.owner?.toLowerCase().includes('rule')) return 'rules';
  return 'audience';
}

const DynamicBlockSchema = v.union([
  v.object({
    type: v.literal('prose'),
    title: v.optional(v.string()),
    body: v.string(),
  }),
  v.object({
    type: v.literal('callout'),
    tone: v.optional(v.union([v.literal('note'), v.literal('caution'), v.literal('finding')])),
    title: v.string(),
    body: v.string(),
  }),
  v.object({
    type: v.literal('facts'),
    title: v.optional(v.string()),
    items: v.array(
      v.object({
        label: v.string(),
        value: v.string(),
        note: v.optional(v.string()),
      }),
    ),
  }),
  v.object({
    type: v.literal('table'),
    title: v.string(),
    caption: v.optional(v.string()),
    columns: v.array(
      v.object({
        key: v.string(),
        label: v.string(),
        numeric: v.optional(v.boolean()),
      }),
    ),
    rows: v.array(v.record(v.string(), v.union([v.string(), v.number(), v.boolean(), v.null()]))),
  }),
  v.object({
    type: v.literal('bar'),
    title: v.string(),
    caption: v.optional(v.string()),
    xLabel: v.optional(v.string()),
    yLabel: v.optional(v.string()),
    data: v.array(v.object({ label: v.string(), value: v.number(), note: v.optional(v.string()) })),
  }),
  v.object({
    type: v.literal('scatter'),
    title: v.string(),
    caption: v.optional(v.string()),
    xLabel: v.string(),
    yLabel: v.string(),
    points: v.array(
      v.object({
        label: v.string(),
        x: v.number(),
        y: v.number(),
        highlight: v.optional(v.boolean()),
      }),
    ),
  }),
]);

export type DynamicBlock = v.InferOutput<typeof DynamicBlockSchema>;

export const DynamicPageSpecSchema = v.object({
  schemaVersion: v.optional(v.number()),
  slug: v.string(),
  title: v.string(),
  section: v.optional(ReportSectionSchema),
  subsection: v.optional(v.string()),
  eyebrow: v.optional(v.string()),
  owner: v.optional(v.string()),
  summary: v.optional(v.string()),
  generatedAt: v.optional(v.string()),
  updatedAt: v.optional(v.string()),
  supersededBy: v.optional(v.string()),
  lead: v.string(),
  blocks: v.array(DynamicBlockSchema),
});

export type DynamicPageSpec = v.InferOutput<typeof DynamicPageSpecSchema>;
