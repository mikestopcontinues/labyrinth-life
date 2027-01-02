import * as v from 'valibot';
import type { BoardFilterValue } from '~/lib/client/rulesViewPrefs';

export interface JumpTargetMeta {
  readonly key: string | null;
  readonly scoreText: string | null;
  readonly label?: string;
  readonly title?: string;
}
import {
  aiMetricValue,
  bggRatingValue,
  jointScoreValue,
  type DeltaMetricKey,
  type LandscapeIndex,
} from '~/lib/domain/landscape';
import { formatRulesetRowLabel, type EditableAxisKey } from '~/lib/domain/ruleset';
import type { JointRecord, TargetOpt } from '~/lib/domain/schemas';
import type { SweepConfig } from '~/lib/domain/sweep';
import type { TargetOverrideMap } from '~/lib/domain/targetOverrides';

export const RULES_STORAGE_KEY = 'lllab-tuner-state-v1';

export const HazardMoveSearchSchema = v.picklist(['all', 'stop', 'ricochet']);

export const RulesStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
  deltaMetric: v.optional(v.picklist(['eb5', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore'])),
  filter: v.optional(
    v.object({
      requireCoherent: v.optional(v.boolean()),
      requireGatePass: v.optional(v.boolean()),
      maxDeadEndDodge: v.optional(v.nullable(v.number())),
      hazardMoveFilter: v.optional(v.string()),
      minAvgN: v.optional(v.number()),
    }),
  ),
});

export const DELTA_OPTIONS: readonly { key: DeltaMetricKey; label: string }[] = [
  { key: 'eb5', label: 'Δ AI (2P–5P)' },
  { key: 'cqrBgg', label: 'Δ BGG' },
  { key: 'lossPct', label: 'Δ Setbacks' },
  { key: 'teachMin', label: 'Δ Teach' },
];

export function scrollToTargetCurves(): void {
  if (typeof document === 'undefined') return;
  const reducedMotion =
    typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  document.getElementById('tuner-target-curves')?.scrollIntoView({
    behavior: reducedMotion ? 'auto' : 'smooth',
    block: 'nearest',
  });
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    target.isContentEditable
  );
}

export function extractSweepExtraDomains(
  cfg: SweepConfig | null | undefined,
): Partial<Record<EditableAxisKey, readonly string[]>> {
  if (!cfg) return {};
  return {
    board: cfg.axes.board,
    hazard_move: cfg.axes.hazard_move,
    fresh_hex: cfg.axes.fresh_hex,
    goal_swap: cfg.axes.goal_swap,
    sanctuary_slot: cfg.axes.sanctuary_slot,
    sanctuary_mode: cfg.axes.sanctuary_mode,
    luck: cfg.axes.luck,
    philosophy_mode: cfg.axes.philosophy_mode,
    command: cfg.axes.command,
    stealth_mode: cfg.axes.stealth_mode,
    charm_mode: cfg.axes.charm_mode,
    chapters_mode: cfg.axes.chapters_mode,
    side_hustle_mode: cfg.axes.side_hustle_mode,
    greed_reinvention: cfg.axes.greed_reinvention,
    target_offset: ['opt'],
  };
}

export function mergeNeighborhoodRecords(
  base: readonly JointRecord[],
  baseByKey: ReadonlyMap<string, JointRecord>,
  extra: readonly JointRecord[],
): readonly JointRecord[] {
  if (extra.length === 0) return base;
  const byKey = new Map(baseByKey);
  for (const r of extra) {
    const existing = byKey.get(r.key);
    if (!existing || (existing.bayes?.source === 'surrogate' && r.bayes?.source === 'measured')) {
      byKey.set(r.key, r);
    }
  }
  return [...byKey.values()];
}

export function pickDefaultConfigKey(
  records: readonly JointRecord[],
  index: LandscapeIndex,
  topBayesKey: string | null | undefined,
  topPeakKey: string | null | undefined,
): string {
  if (topBayesKey && index.byKey.has(topBayesKey)) return topBayesKey;
  const w3 = records.find(
    (r) => r.coherent && r.okAll && r.tags.includes('W3') && r.axes.board === 'open',
  );
  return w3?.key ?? topPeakKey ?? records[0]?.key ?? '';
}

export function computeBestAiTarget(pool: readonly JointRecord[]): JumpTargetMeta {
  const best = pool.toSorted((a, b) => {
    const diff = aiMetricValue(b) - aiMetricValue(a);
    if (Math.abs(diff) > 1e-6) return diff;
    return jointScoreValue(b) - jointScoreValue(a);
  })[0];
  if (!best) return { key: null, scoreText: null, label: 'Best AI score' };
  const score = aiMetricValue(best).toFixed(1);
  return {
    key: best.key,
    label: 'Best AI score',
    scoreText: score,
    title: `Highest 2P–5P AI score (${score}): ${formatRulesetRowLabel(best.axes)}`,
  };
}

export function computeBestAudienceTarget(pool: readonly JointRecord[]): JumpTargetMeta {
  const best = pool.toSorted((a, b) => {
    const diff = bggRatingValue(b) - bggRatingValue(a);
    if (Math.abs(diff) > 1e-6) return diff;
    return jointScoreValue(b) - jointScoreValue(a);
  })[0];
  const label = 'Best BGG Rating';
  if (!best) return { key: null, scoreText: null, label };
  const score = bggRatingValue(best).toFixed(3);
  return {
    key: best.key,
    label,
    scoreText: score,
    title: `Highest BGG Rating (${score}): ${formatRulesetRowLabel(best.axes)}`,
  };
}

export function computeBestTradeoffTarget(
  frontier: readonly JointRecord[],
  eligible: readonly JointRecord[],
): JumpTargetMeta {
  const pool = frontier.length > 0 ? frontier : eligible;
  const best = pool.toSorted((a, b) => jointScoreValue(b) - jointScoreValue(a))[0];
  if (!best) return { key: null, scoreText: null, label: 'Best overall trade-off' };
  const score = jointScoreValue(best).toFixed(2);
  return {
    key: best.key,
    label: 'Best overall trade-off',
    scoreText: score,
    title: `Highest 2P–5P combined score (${score}): ${formatRulesetRowLabel(best.axes)}`,
  };
}

export interface RulesHydrationUrlPatch {
  board?: BoardFilterValue;
  key?: string;
  base?: string;
  delta?: DeltaMetricKey;
  hazardMove?: 'stop' | 'ricochet';
  minN?: string;
}

export function resolveRulesHydrationState(args: {
  readonly searchParams: {
    readonly board?: string;
    readonly key?: string;
    readonly base?: string;
    readonly delta?: string;
    readonly hazardMove?: string;
    readonly minN?: string;
  };
  readonly sharedBoardFilter: BoardFilterValue;
  readonly saved: v.InferOutput<typeof RulesStorageSchema> | null;
  readonly isResolvableKey: (key: string) => boolean;
}): {
  readonly requireCoherent?: boolean;
  readonly requireGatePass?: boolean;
  readonly urlPatch: RulesHydrationUrlPatch | null;
} {
  const { searchParams, sharedBoardFilter, saved, isResolvableKey } = args;
  const patch: RulesHydrationUrlPatch = {};
  let hasPatch = false;
  let requireCoherent: boolean | undefined;
  let requireGatePass: boolean | undefined;

  if (!searchParams.board && sharedBoardFilter !== 'all') {
    patch.board = sharedBoardFilter;
    hasPatch = true;
  }

  if (saved) {
    if (saved.filter?.requireCoherent !== undefined) {
      requireCoherent = saved.filter.requireCoherent;
    }
    if (saved.filter?.requireGatePass !== undefined) {
      requireGatePass = saved.filter.requireGatePass;
    }
    if (!searchParams.key && saved.selectedKey && isResolvableKey(saved.selectedKey)) {
      patch.key = saved.selectedKey;
      hasPatch = true;
    }
    if (!searchParams.base && saved.baselineKey && isResolvableKey(saved.baselineKey)) {
      patch.base = saved.baselineKey;
      hasPatch = true;
    }
    if (!searchParams.delta && saved.deltaMetric && saved.deltaMetric !== 'eb5') {
      patch.delta = saved.deltaMetric;
      hasPatch = true;
    }
    if (
      !searchParams.hazardMove &&
      saved.filter?.hazardMoveFilter &&
      saved.filter.hazardMoveFilter !== 'all'
    ) {
      const parsedHm = v.safeParse(HazardMoveSearchSchema, saved.filter.hazardMoveFilter);
      if (parsedHm.success && parsedHm.output !== 'all') {
        patch.hazardMove = parsedHm.output;
        hasPatch = true;
      }
    }
    if (!searchParams.minN && saved.filter?.minAvgN && saved.filter.minAvgN > 0) {
      patch.minN = String(saved.filter.minAvgN);
      hasPatch = true;
    }
  }

  return { requireCoherent, requireGatePass, urlPatch: hasPatch ? patch : null };
}

export function buildMonotonicTargetOverrides(opt: TargetOpt): TargetOverrideMap {
  const next: TargetOverrideMap = {};
  for (let i = 0; i < 4; i++) {
    const p = i + 2;
    const monoT = opt.monotonic[i]!;
    if (monoT !== opt.optimal[i]) next[p] = monoT;
  }
  return next;
}

export function mergeIncomingNeighborhoodRecords(
  prev: readonly JointRecord[],
  baseByKey: ReadonlyMap<string, JointRecord>,
  incoming: readonly JointRecord[],
): readonly JointRecord[] | null {
  if (incoming.length === 0) return null;
  const byKey = new Map<string, JointRecord>();
  for (const r of prev) byKey.set(r.key, r);
  let changed = false;
  for (const r of incoming) {
    const baseRec = baseByKey.get(r.key);
    if (baseRec && !(baseRec.bayes?.source === 'surrogate' && r.bayes?.source === 'measured')) {
      continue;
    }
    const existing = byKey.get(r.key);
    if (!existing || existing.bayes?.source === 'surrogate' || r.bayes?.source === 'measured') {
      byKey.set(r.key, r);
      changed = true;
    }
  }
  return changed ? [...byKey.values()] : null;
}
