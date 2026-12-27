import {
  BoardAxisSchema,
  ChaptersModeAxisSchema,
  CommandAxisSchema,
  CreativityModeAxisSchema,
  DeckExhaustionAxisSchema,
  FaithModeAxisSchema,
  FreshHexAxisSchema,
  GoalSwapAxisSchema,
  GreedReinventionAxisSchema,
  HazardMoveAxisSchema,
  HazardsAxisSchema,
  KnowHowOverrideAxisSchema,
  LastLapFinaleAxisSchema,
  LuckAxisSchema,
  MarketModeAxisSchema,
  MidStridePlayAxisSchema,
  MoveStepsAxisSchema,
  PowerUseAxisSchema,
  SanctuaryModeAxisSchema,
  SanctuarySlotAxisSchema,
  SideHustleModeAxisSchema,
  TurnOrderAxisSchema,
  TwoPlayerModeAxisSchema,
  VoidRuleAxisSchema,
} from './axisSchemas';
import * as v from 'valibot';

export const DatasetEpochSchema = v.picklist(['mp', 'v7']);
export type DatasetEpoch = v.InferOutput<typeof DatasetEpochSchema>;

export const AxesSchema = v.object({
  board: BoardAxisSchema,
  turn_order: TurnOrderAxisSchema,
  hazards: HazardsAxisSchema,
  void_rule: VoidRuleAxisSchema,
  hazard_move: HazardMoveAxisSchema,
  luck: LuckAxisSchema,
  sanctuary_slot: SanctuarySlotAxisSchema,
  sanctuary_mode: SanctuaryModeAxisSchema,
  command: CommandAxisSchema,
  rules_weight: v.number(),
  know_how_override: v.optional(v.union([KnowHowOverrideAxisSchema, v.literal('')])),
  target_offset: v.optional(v.number()),
  deck_exhaustion: v.optional(v.union([DeckExhaustionAxisSchema, v.literal('')])),
  move_steps: v.optional(MoveStepsAxisSchema),
  power_use: v.optional(PowerUseAxisSchema),
  fresh_hex: v.optional(FreshHexAxisSchema),
  goal_swap: v.optional(GoalSwapAxisSchema),
  market_mode: v.optional(v.union([MarketModeAxisSchema, v.literal('')])),
  chapters_mode: v.optional(v.union([ChaptersModeAxisSchema, v.literal('')])),
  side_hustle_mode: v.optional(v.union([SideHustleModeAxisSchema, v.literal('')])),
  greed_reinvention: v.optional(v.union([GreedReinventionAxisSchema, v.literal('')])),
  last_lap_finale: v.optional(v.union([LastLapFinaleAxisSchema, v.literal('')])),
  mid_stride_play: v.optional(v.union([MidStridePlayAxisSchema, v.literal('')])),
  creativity_mode: v.optional(v.union([CreativityModeAxisSchema, v.literal('')])),
  faith_mode: v.optional(v.union([FaithModeAxisSchema, v.literal('')])),
  two_player_mode: v.optional(v.union([TwoPlayerModeAxisSchema, v.literal('')])),
});

export type ConfigAxes = v.InferOutput<typeof AxesSchema>;

const IntervalTupleSchema = v.tuple([v.number(), v.number()]);

export const AiMetricsSchema = v.object({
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

export type AiMetrics = v.InferOutput<typeof AiMetricsSchema>;

export const TargetOptSchema = v.object({
  optimal: v.tuple([v.number(), v.number(), v.number(), v.number(), v.number()]),
  monotonic: v.tuple([v.number(), v.number(), v.number(), v.number(), v.number()]),
  atBounds: v.tuple([v.boolean(), v.boolean(), v.boolean(), v.boolean(), v.boolean()]),
  range: v.tuple([v.number(), v.number()]),
});

export type TargetOpt = v.InferOutput<typeof TargetOptSchema>;

export const TargetCurvePointSchema = v.object({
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
});

export type TargetCurvePoint = v.InferOutput<typeof TargetCurvePointSchema>;

export const PriorityRequestSchema = v.object({
  id: v.string(),
  axes: AxesSchema,
  players: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  target: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(50)),
  minGames: v.pipe(v.number(), v.integer(), v.minValue(4), v.maxValue(360)),
  requestedAt: v.string(),
});

export type PriorityRequest = v.InferOutput<typeof PriorityRequestSchema>;

export const PriorityRequestsFileSchema = v.object({
  version: v.literal(1),
  requests: v.array(PriorityRequestSchema),
});

export type PriorityRequestsFile = v.InferOutput<typeof PriorityRequestsFileSchema>;

export const BayesRecordSchema = v.object({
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
  acquisitionBucket: v.picklist(['lucb', 'coverage', 'settled', 'pruned']),
  nextTargetP: v.optional(v.number()),
  minCellN: v.number(),
  maxCellN: v.number(),
  totalGames: v.number(),
  targetOpt: v.optional(TargetOptSchema),
});

export type BayesRecord = v.InferOutput<typeof BayesRecordSchema>;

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

export type BayesianRun = v.InferOutput<typeof BayesianRunSchema>;

export const CohortScoreSchema = v.object({
  id: v.string(),
  bgg: v.number(),
  churn: v.number(),
});

export type CohortScore = v.InferOutput<typeof CohortScoreSchema>;

export const PollEntrySchema = v.object({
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

export type PollEntry = v.InferOutput<typeof PollEntrySchema>;

export const AudienceMetricsSchema = v.object({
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

export type AudienceMetrics = v.InferOutput<typeof AudienceMetricsSchema>;

export const PlayerCellSchema = v.object({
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

export type PlayerCell = v.InferOutput<typeof PlayerCellSchema>;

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

export interface JointConfigDetail {
  readonly key: string;
  readonly cells: readonly PlayerCell[];
  readonly cohorts: readonly CohortScore[];
  readonly poll: readonly PollEntry[];
  readonly frictions: readonly string[];
  readonly targetOpt?: TargetOpt;
  readonly targetCurves?: readonly TargetCurvePoint[];
}

export const JointDatasetSchema = v.object({
  schemaVersion: v.number(),
  generatedAt: v.string(),
  epoch: v.optional(v.string()),
  model: v.optional(v.string()),
  bayesianRun: v.optional(BayesianRunSchema),
  totalConfigs: v.number(),
  standardPlayCoherentPassing: v.number(),
  records: v.array(JointRecordSchema),
});

export type JointDataset = v.InferOutput<typeof JointDatasetSchema>;

export const ConvergencePointSchema = v.object({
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

export const LoopEntrySchema = v.object({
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

export type LoopEntry = v.InferOutput<typeof LoopEntrySchema>;

export const LoopsFileSchema = v.object({
  schemaVersion: v.number(),
  updatedAt: v.string(),
  loops: v.array(LoopEntrySchema),
});

export type LoopsFile = v.InferOutput<typeof LoopsFileSchema>;

/* Extensible Peer Manifest & Dynamic Page Contract */

export const ManifestDatasetSchema = v.object({
  id: v.string(),
  file: v.string(),
  title: v.string(),
  owner: v.optional(v.string()),
  kind: v.optional(v.string()),
  description: v.optional(v.string()),
  updatedAt: v.optional(v.string()),
});

export const ReportSectionSchema = v.picklist(['rules', 'audience']);
export type ReportSection = v.InferOutput<typeof ReportSectionSchema>;

export const ManifestPageSchema = v.object({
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

export function resolveReportSection(page: {
  readonly section?: string | undefined;
  readonly owner?: string | undefined;
}): ReportSection {
  if (page.section === 'rules' || page.section === 'audience') return page.section;
  if (page.owner?.toLowerCase().includes('rule')) return 'rules';
  return 'audience';
}

export const ManifestSchema = v.object({
  schemaVersion: v.optional(v.number()),
  updatedAt: v.optional(v.string()),
  datasets: v.optional(v.array(ManifestDatasetSchema)),
  pages: v.optional(v.array(ManifestPageSchema)),
});

export type ManifestDataset = v.InferOutput<typeof ManifestDatasetSchema>;
export type ManifestPage = v.InferOutput<typeof ManifestPageSchema>;

export const DynamicBlockSchema = v.union([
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
