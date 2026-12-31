import * as v from 'valibot';
import { SoloBayesStatusSchema } from './soloSchemas';

const SoloWave6OptionMetaSchema = v.object({
  value: v.string(),
  label: v.string(),
  hint: v.string(),
});

const SoloWave6AxisMetaSchema = v.object({
  name: v.string(),
  label: v.string(),
  group: v.string(),
  description: v.string(),
  options: v.array(SoloWave6OptionMetaSchema),
});

const PairTupleSchema = v.tuple([v.string(), v.string(), v.string(), v.string()]);

const SoloWave6ModeMetaSchema = v.object({
  modeId: v.string(),
  label: v.string(),
  shortDescription: v.string(),
  totalCoherentCells: v.number(),
  axes: v.array(SoloWave6AxisMetaSchema),
  forbiddenPairs: v.array(PairTupleSchema),
  interactions: v.array(PairTupleSchema),
});
export type SoloWave6ModeMeta = v.InferOutput<typeof SoloWave6ModeMetaSchema>;

const SoloWave6SpaceMetaSchema = v.object({
  sharedAxes: v.array(v.string()),
  totalCoherentCells: v.number(),
  modes: v.array(SoloWave6ModeMetaSchema),
});
export type SoloWave6SpaceMeta = v.InferOutput<typeof SoloWave6SpaceMetaSchema>;

const SoloTunerPillarsSchema = v.object({
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
});

const SoloTunerEvalSchema = v.object({
  cellKey: v.string(),
  source: v.picklist(['measured', 'surrogate']),
  fidelity: v.picklist(['high', 'screen', 'surrogate']),
  configId: v.nullable(v.string()),
  label: v.string(),
  activeInSweep: v.boolean(),
  soloScore: v.number(),
  soloScoreSd: v.number(),
  soloBgg: v.number(),
  soloBggSd: v.number(),
  combinedBoxBgg: v.number(),
  sharedBoxUplift: v.number(),
  winRate: v.nullable(v.number()),
  avgTurns: v.nullable(v.number()),
  gamesTested: v.number(),
  passPhase0: v.nullable(v.boolean()),
  pillars: v.nullable(SoloTunerPillarsSchema),
});
export type SoloTunerEval = v.InferOutput<typeof SoloTunerEvalSchema>;

const SoloTunerDeltasSchema = v.object({
  soloScore: v.number(),
  soloBgg: v.number(),
  sharedBoxUplift: v.number(),
  combinedBoxBgg: v.number(),
  winRate: v.nullable(v.number()),
});

const SoloTunerOptionSchema = v.object({
  value: v.string(),
  label: v.string(),
  hint: v.string(),
  isCurrent: v.boolean(),
  coherent: v.boolean(),
  forbiddenReason: v.optional(v.string()),
  cellKey: v.optional(v.string()),
  source: v.optional(v.picklist(['measured', 'surrogate'])),
  fidelity: v.optional(v.picklist(['high', 'screen', 'surrogate'])),
  configId: v.optional(v.nullable(v.string())),
  activeInSweep: v.boolean(),
  soloScore: v.optional(v.number()),
  soloScoreSd: v.optional(v.number()),
  soloBgg: v.optional(v.number()),
  soloBggSd: v.optional(v.number()),
  deltaSoloScore: v.optional(v.nullable(v.number())),
  deltaSoloBgg: v.optional(v.nullable(v.number())),
  winRate: v.optional(v.nullable(v.number())),
  deltaWinRate: v.optional(v.nullable(v.number())),
});
export type SoloTunerOption = v.InferOutput<typeof SoloTunerOptionSchema>;

const SoloTunerAxisSchema = v.object({
  name: v.string(),
  label: v.string(),
  group: v.string(),
  description: v.string(),
  currentValue: v.string(),
  options: v.array(SoloTunerOptionSchema),
});
export type SoloTunerAxis = v.InferOutput<typeof SoloTunerAxisSchema>;

const SoloJumpTargetDtoSchema = v.object({
  modeId: v.string(),
  cellKey: v.string(),
  configId: v.string(),
  label: v.string(),
  soloScore: v.number(),
  soloBgg: v.number(),
  fidelity: v.picklist(['high', 'screen']),
});

const SoloJumpTargetsSchema = v.object({
  bestScore: v.nullable(SoloJumpTargetDtoSchema),
  bestAppeal: v.nullable(SoloJumpTargetDtoSchema),
  bestTradeoff: v.nullable(SoloJumpTargetDtoSchema),
});

export const SoloTunerResponseSchema = v.object({
  supported: v.boolean(),
  coherent: v.boolean(),
  dataset: v.optional(v.string()),
  reason: v.optional(v.string()),
  forbiddenReason: v.optional(v.string()),
  modeId: v.optional(v.string()),
  modeLabel: v.optional(v.string()),
  baseMpBgg: v.optional(v.number()),
  baseMpBggSource: v.optional(v.string()),
  soloVoterShare: v.optional(v.number()),
  measuredCellCount: v.optional(v.number()),
  selected: v.optional(SoloTunerEvalSchema),
  baseline: v.optional(v.nullable(SoloTunerEvalSchema)),
  deltas: v.optional(v.nullable(SoloTunerDeltasSchema)),
  axes: v.optional(v.array(SoloTunerAxisSchema)),
  jumpTargets: v.optional(SoloJumpTargetsSchema),
  globalJumpTargets: v.optional(SoloJumpTargetsSchema),
  spaceMeta: SoloWave6SpaceMetaSchema,
});
export type SoloTunerResponse = v.InferOutput<typeof SoloTunerResponseSchema>;

const SoloSweepSamplerConfigSchema = v.object({
  screenBudget: v.number(),
  promoteBudget: v.number(),
  minPerModeScreen: v.number(),
  frontierAlpha: v.number(),
});

const SoloSweepConfigSchema = v.object({
  schemaVersion: v.number(),
  updatedAt: v.string(),
  updatedBy: v.string(),
  enabledModes: v.array(v.string()),
  modes: v.record(v.string(), v.record(v.string(), v.array(v.string()))),
  sampler: SoloSweepSamplerConfigSchema,
});
export type SoloSweepConfig = v.InferOutput<typeof SoloSweepConfigSchema>;

export const SoloSweepConfigPayloadSchema = v.object({
  config: SoloSweepConfigSchema,
  configExists: v.boolean(),
  configError: v.nullable(v.string()),
  spaceMeta: SoloWave6SpaceMetaSchema,
  status: v.nullable(SoloBayesStatusSchema),
  cosmoHost: v.nullable(v.string()),
  activeGridSize: v.number(),
  totalCoherentCells: v.number(),
  modeActiveCells: v.record(v.string(), v.number()),
});
export type SoloSweepConfigPayload = v.InferOutput<typeof SoloSweepConfigPayloadSchema>;

export const SaveSoloSweepConfigResponseSchema = v.object({
  ok: v.literal(true),
  config: SoloSweepConfigSchema,
  activeGridSize: v.number(),
  totalCoherentCells: v.number(),
  modeActiveCells: v.record(v.string(), v.number()),
  cosmoSynced: v.boolean(),
  cosmoError: v.nullable(v.string()),
});
export type SaveSoloSweepConfigResponse = v.InferOutput<typeof SaveSoloSweepConfigResponseSchema>;

export const SoloCosmoSyncResponseSchema = v.object({
  ok: v.literal(true),
  output: v.string(),
  syncedAt: v.string(),
});
export type SoloCosmoSyncResponse = v.InferOutput<typeof SoloCosmoSyncResponseSchema>;

export interface SoloSweepStats {
  readonly totalActiveCells: number;
  readonly totalCoherentCells: number;
  readonly enabledModeCount: number;
  readonly modeActiveCells: Readonly<Record<string, number>>;
  readonly validationErrors: readonly string[];
}

function countCoherentCellsForMode(
  mode: SoloWave6ModeMeta,
  axisSelections: Readonly<Record<string, readonly string[]>> | undefined,
): number {
  if (!axisSelections) return 0;
  const counts: number[] = [];
  const sets: ReadonlySet<string>[] = [];
  for (const ax of mode.axes) {
    const picked = axisSelections[ax.name] ?? [];
    if (picked.length === 0) return 0;
    const valid = new Set(ax.options.map((o) => o.value));
    const chosen = new Set(picked.filter((val) => valid.has(val)));
    if (chosen.size === 0) return 0;
    counts.push(chosen.size);
    sets.push(chosen);
  }
  const totalProduct = counts.reduce((acc, n) => acc * n, 1);
  if (mode.forbiddenPairs.length === 0) return totalProduct;

  const axisIdx = new Map(mode.axes.map((ax, i) => [ax.name, i]));
  let forbidden = 0;
  for (const [axA, lvA, axB, lvB] of mode.forbiddenPairs) {
    const ia = axisIdx.get(axA);
    const ib = axisIdx.get(axB);
    if (ia === undefined || ib === undefined || ia === ib) continue;
    if (sets[ia]!.has(lvA) && sets[ib]!.has(lvB)) {
      let overlap = 1;
      for (let i = 0; i < counts.length; i += 1) {
        if (i !== ia && i !== ib) overlap *= counts[i]!;
      }
      forbidden += overlap;
    }
  }
  return Math.max(0, totalProduct - forbidden);
}

/** Exact client-side mirror of `MultiModeFactorSpace::compile_active_mask` validation & counts. */
export function computeSoloSweepStats(
  config: SoloSweepConfig,
  spaceMeta: SoloWave6SpaceMeta,
): SoloSweepStats {
  const errors: string[] = [];
  const modeActiveCells: Record<string, number> = {};
  let totalActiveCells = 0;

  if (config.enabledModes.length === 0) {
    errors.push('Enable at least 1 solo mode for continuous testing.');
  }

  for (const mode of spaceMeta.modes) {
    if (!config.enabledModes.includes(mode.modeId)) {
      modeActiveCells[mode.modeId] = 0;
      continue;
    }
    const axisSelections = config.modes[mode.modeId];
    for (const ax of mode.axes) {
      const picked = axisSelections?.[ax.name] ?? [];
      if (picked.length === 0) {
        errors.push(`${mode.label}: select at least 1 option for ${ax.label}.`);
      }
    }
    const count = countCoherentCellsForMode(mode, axisSelections);
    modeActiveCells[mode.modeId] = count;
    totalActiveCells += count;
    if (count === 0 && mode.axes.every((ax) => (axisSelections?.[ax.name]?.length ?? 0) > 0)) {
      errors.push(
        `${mode.label}: selected options leave 0 compatible combinations after forbidden-pair filtering.`,
      );
    }
  }

  if (
    !Number.isFinite(config.sampler.frontierAlpha) ||
    config.sampler.frontierAlpha < 0 ||
    config.sampler.frontierAlpha > 1
  ) {
    errors.push('Frontier vs. uniform balance must be between 0% and 100%.');
  }
  if (config.sampler.screenBudget < 1 || config.sampler.screenBudget > 64) {
    errors.push('Screen batch size must be between 1 and 64.');
  }
  if (config.sampler.promoteBudget < 0 || config.sampler.promoteBudget > 32) {
    errors.push('Promote batch size must be between 0 and 32.');
  }

  return {
    totalActiveCells,
    totalCoherentCells: spaceMeta.totalCoherentCells,
    enabledModeCount: config.enabledModes.length,
    modeActiveCells,
    validationErrors: errors,
  };
}

function sortedEq(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  const sa = a.toSorted();
  const sb = b.toSorted();
  return sa.every((val, idx) => val === sb[idx]);
}

export function soloSweepConfigDraftEqual(a: SoloSweepConfig, b: SoloSweepConfig): boolean {
  if (!sortedEq(a.enabledModes, b.enabledModes)) return false;
  if (
    a.sampler.screenBudget !== b.sampler.screenBudget ||
    a.sampler.promoteBudget !== b.sampler.promoteBudget ||
    a.sampler.minPerModeScreen !== b.sampler.minPerModeScreen ||
    Math.abs(a.sampler.frontierAlpha - b.sampler.frontierAlpha) > 1e-6
  ) {
    return false;
  }
  const modeKeys = new Set([...Object.keys(a.modes), ...Object.keys(b.modes)]);
  for (const modeId of modeKeys) {
    const am = a.modes[modeId] ?? {};
    const bm = b.modes[modeId] ?? {};
    const axKeys = new Set([...Object.keys(am), ...Object.keys(bm)]);
    for (const ax of axKeys) {
      if (!sortedEq(am[ax] ?? [], bm[ax] ?? [])) return false;
    }
  }
  return true;
}
