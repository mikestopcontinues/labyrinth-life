import * as v from 'valibot';
import type { BadgeTone } from '~/ui';

export const AblationExperimentKindSchema = v.picklist([
  'paired-crn-ablation',
  'cqr-counterfactual',
]);
export type AblationExperimentKind = v.InferOutput<typeof AblationExperimentKindSchema>;

export const AblationIndexEntrySchema = v.object({
  id: v.string(),
  kind: AblationExperimentKindSchema,
  title: v.string(),
  subtitle: v.optional(v.string(), ''),
  file: v.string(),
  generatedAt: v.string(),
  status: v.string(),
  totalGames: v.optional(v.number(), 0),
  headlineMetric: v.optional(v.string(), ''),
});
export type AblationIndexEntry = v.InferOutput<typeof AblationIndexEntrySchema>;

export const AblationsIndexSchema = v.object({
  schemaVersion: v.number(),
  updatedAt: v.string(),
  experiments: v.array(AblationIndexEntrySchema),
});
export type AblationsIndex = v.InferOutput<typeof AblationsIndexSchema>;

export const AblationVariantStatusSchema = v.picklist([
  'baseline',
  'winner',
  'tested',
  'superseded',
  'needs-fix',
  'hold-for-v12',
  'pruned',
  'tainted-by-rat-race',
  'diagnostic',
]);
export type AblationVariantStatus = v.InferOutput<typeof AblationVariantStatusSchema>;

export const AblationVariantCategorySchema = v.picklist(['control', 'isolated', 'combo']);
export type AblationVariantCategory = v.InferOutput<typeof AblationVariantCategorySchema>;

export const AblationPillarsSchema = v.object({
  skill: v.number(),
  arc: v.number(),
  fairness: v.number(),
  pacing: v.number(),
});
export type AblationPillars = v.InferOutput<typeof AblationPillarsSchema>;

export const AblationMetricsSchema = v.object({
  expMinusClbRank: v.number(),
  maxSeatSkewPct: v.number(),
  minPowerHandPlayRatio: v.number(),
  powerBtSpread: v.number(),
  avgLateLeadChanges: v.number(),
  secondHalfClosePct: v.number(),
  avgRunnerUpMargin: v.number(),
  endowmentLossPct: v.number(),
  avgTurns: v.number(),
});
export type AblationMetrics = v.InferOutput<typeof AblationMetricsSchema>;

export const AblationPlayerCountRowSchema = v.object({
  players: v.number(),
  target: v.number(),
  pareto: v.number(),
  skill: v.number(),
  arc: v.number(),
  fairness: v.number(),
  pacing: v.number(),
  maxSeatSkewPct: v.number(),
  physicalSeatWrsPct: v.array(v.number()),
  avgTurns: v.number(),
  hardGatePassed: v.boolean(),
});
export type AblationPlayerCountRow = v.InferOutput<typeof AblationPlayerCountRowSchema>;

export const AblationVariantSchema = v.object({
  id: v.string(),
  name: v.string(),
  board: v.string(),
  status: AblationVariantStatusSchema,
  category: AblationVariantCategorySchema,
  summary: v.string(),
  gamesPerMatch: v.number(),
  hardGatePassed: v.boolean(),
  pareto2to6: v.number(),
  pareto2to5: v.number(),
  deltaPareto2to6: v.number(),
  deltaPareto2to5: v.number(),
  minPareto: v.number(),
  pillars: AblationPillarsSchema,
  deltaSkill: v.number(),
  metrics: AblationMetricsSchema,
  byPlayerCount: v.array(AblationPlayerCountRowSchema),
});
export type AblationVariant = v.InferOutput<typeof AblationVariantSchema>;

export const PairedCrnAblationSchema = v.object({
  schemaVersion: v.number(),
  id: v.string(),
  kind: v.literal('paired-crn-ablation'),
  title: v.string(),
  subtitle: v.optional(v.string(), ''),
  generatedAt: v.string(),
  model: v.string(),
  commit: v.string(),
  branch: v.string(),
  totalGames: v.number(),
  gamesPerMatch: v.number(),
  playerCounts: v.array(v.number()),
  baselineId: v.string(),
  baselineLabel: v.string(),
  keyTakeaways: v.optional(v.array(v.string()), []),
  variants: v.array(AblationVariantSchema),
});
export type PairedCrnAblation = v.InferOutput<typeof PairedCrnAblationSchema>;

const IntervalTupleSchema = v.tuple([v.number(), v.number()]);

export const CqrCounterfactualScenarioSchema = v.object({
  id: v.string(),
  name: v.string(),
  note: v.string(),
  cqrBgg: v.number(),
  deltaBgg: v.number(),
  cqrRidgeBgg: v.number(),
  probBgg750Pct: v.number(),
  probBgg785Pct: v.number(),
  cqr80: IntervalTupleSchema,
  cqr90: IntervalTupleSchema,
  bggNorm100: v.number(),
});
export type CqrCounterfactualScenario = v.InferOutput<typeof CqrCounterfactualScenarioSchema>;

export const CqrCounterfactualSchema = v.object({
  schemaVersion: v.number(),
  id: v.string(),
  kind: v.literal('cqr-counterfactual'),
  title: v.string(),
  subtitle: v.optional(v.string(), ''),
  generatedAt: v.string(),
  championId: v.string(),
  championEb5: v.number(),
  caveat: v.optional(v.string(), ''),
  scenarios: v.array(CqrCounterfactualScenarioSchema),
});
export type CqrCounterfactual = v.InferOutput<typeof CqrCounterfactualSchema>;

export const AblationExperimentSchema = v.variant('kind', [
  PairedCrnAblationSchema,
  CqrCounterfactualSchema,
]);
export type AblationExperiment = v.InferOutput<typeof AblationExperimentSchema>;

export interface AblationsPayload {
  readonly ready: boolean;
  readonly updatedAt: string | null;
  readonly index: readonly AblationIndexEntry[];
  readonly experiments: readonly AblationExperiment[];
}

export const AblationSortKeySchema = v.picklist([
  'pareto2to6',
  'deltaPareto2to6',
  'pareto2to5',
  'deltaSkill',
  'minPareto',
  'seatSkew',
  'turns',
]);
export type AblationSortKey = v.InferOutput<typeof AblationSortKeySchema>;

export function getAblationStatusMeta(status: AblationVariantStatus): {
  readonly label: string;
  readonly tone: BadgeTone;
} {
  switch (status) {
    case 'winner':
      return { label: 'Winner', tone: 'accent' };
    case 'baseline':
      return { label: 'Baseline', tone: 'baseline' };
    case 'hold-for-v12':
      return { label: 'Hold v12', tone: 'caution' };
    case 'needs-fix':
      return { label: 'Needs fix', tone: 'caution' };
    case 'pruned':
      return { label: 'Pruned', tone: 'danger' };
    case 'tainted-by-rat-race':
      return { label: 'Tainted', tone: 'danger' };
    case 'superseded':
      return { label: 'Superseded', tone: 'neutral' };
    case 'tested':
      return { label: 'Tested', tone: 'neutral' };
    case 'diagnostic':
      return { label: 'Diagnostic', tone: 'neutral' };
    default:
      status satisfies never;
      return { label: String(status), tone: 'neutral' };
  }
}

export function formatAblationBoard(board: string): string {
  switch (board) {
    case 'open':
      return 'Open';
    case 'pm9':
      return 'PM9';
    case 'pm18':
      return 'PM18';
    default:
      return board.toUpperCase();
  }
}

export function sortAblationVariants(
  variants: readonly AblationVariant[],
  sortBy: AblationSortKey,
): readonly AblationVariant[] {
  return variants.toSorted((a, b) => {
    let diff = 0;
    switch (sortBy) {
      case 'pareto2to6':
        diff = b.pareto2to6 - a.pareto2to6;
        break;
      case 'deltaPareto2to6':
        diff = b.deltaPareto2to6 - a.deltaPareto2to6;
        break;
      case 'pareto2to5':
        diff = b.pareto2to5 - a.pareto2to5;
        break;
      case 'deltaSkill':
        diff = b.deltaSkill - a.deltaSkill;
        break;
      case 'minPareto':
        diff = b.minPareto - a.minPareto;
        break;
      case 'seatSkew':
        diff = a.metrics.maxSeatSkewPct - b.metrics.maxSeatSkewPct;
        break;
      case 'turns':
        diff = a.metrics.avgTurns - b.metrics.avgTurns;
        break;
      default:
        sortBy satisfies never;
    }
    return diff !== 0 ? diff : b.pareto2to6 - a.pareto2to6 || a.name.localeCompare(b.name);
  });
}

export function formatSignedDelta(value: number, digits = 2): string {
  if (Math.abs(value) < 10 ** -(digits + 1)) return '0.00'.slice(0, digits > 0 ? digits + 2 : 1);
  return `${value > 0 ? '+' : '−'}${Math.abs(value).toFixed(digits)}`;
}
