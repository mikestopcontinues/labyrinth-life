import * as v from 'valibot';
import type { BoardFilterValue } from '~/lib/client/rulesViewPrefs';
import type { JumpTargetMeta } from '~/lib/components/RulesetSentence';
import {
  aiMetricValue,
  bggRatingValue,
  jointScoreValue,
  type DeltaMetricKey,
  type EligibilityFilter,
  type LandscapeIndex,
} from '~/lib/domain/landscape';
import { formatRulesetRowLabel, type EditableAxisKey } from '~/lib/domain/ruleset';
import type { JointRecord, TargetOpt } from '~/lib/domain/schemas';
import type { SweepConfig } from '~/lib/domain/sweep';
import type { TargetOverrideMap } from '~/lib/domain/targetOverrides';

export const RULES_STORAGE_KEY = 'lllab-tuner-state-v1';

export const TurnSearchSchema = v.picklist(['all', 'choice', 'play-then-move', 'move-first']);

export const RulesStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
  deltaMetric: v.optional(v.picklist(['eb5', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore'])),
  filter: v.optional(
    v.object({
      requireCoherent: v.optional(v.boolean()),
      requireGatePass: v.optional(v.boolean()),
      maxDeadEndDodge: v.optional(v.nullable(v.number())),
      turnOrderFilter: v.optional(v.string()),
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
    turn_order: cfg.axes.turn_order,
    power_use: cfg.axes.power_use,
    fresh_hex: cfg.axes.fresh_hex,
    mid_stride_play: cfg.axes.mid_stride_play,
    two_player_mode: cfg.axes.two_player_mode,
    hazards: cfg.axes.hazards,
    hazard_move: cfg.axes.hazard_move,
    void_rule: cfg.axes.void_rule,
    goal_swap: cfg.axes.goal_swap,
    market_mode: cfg.axes.market_mode,
    luck: cfg.axes.luck,
    sanctuary_slot: cfg.axes.sanctuary_slot,
    sanctuary_mode: cfg.axes.sanctuary_mode,
    know_how_override: cfg.axes.know_how_override,
    command: cfg.axes.command,
    side_hustle_mode: cfg.axes.side_hustle_mode,
    greed_reinvention: cfg.axes.greed_reinvention,
    creativity_mode: cfg.axes.creativity_mode,
    faith_mode: cfg.axes.faith_mode,
    deck_exhaustion: cfg.axes.deck_exhaustion,
    chapters_mode: cfg.axes.chapters_mode,
    last_lap_finale: cfg.axes.last_lap_finale,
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
    (r) =>
      r.coherent &&
      r.okAll &&
      r.tags.includes('W3') &&
      r.axes.board === 'open' &&
      r.axes.hazards === 'physical-only',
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
  turn?: 'choice' | 'play-then-move' | 'move-first';
  minN?: string;
}

export function resolveRulesHydrationState(args: {
  readonly searchParams: {
    readonly board?: string;
    readonly key?: string;
    readonly base?: string;
    readonly delta?: string;
    readonly turn?: string;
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
      !searchParams.turn &&
      saved.filter?.turnOrderFilter &&
      saved.filter.turnOrderFilter !== 'all'
    ) {
      const parsedTurn = v.safeParse(TurnSearchSchema, saved.filter.turnOrderFilter);
      if (parsedTurn.success && parsedTurn.output !== 'all') {
        patch.turn = parsedTurn.output;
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

export function buildInspectGlobalBestPatch(
  topKey: string,
  rec: JointRecord | undefined,
  filter: EligibilityFilter,
): {
  key: string;
  targets: undefined;
  board?: undefined;
  turn?: undefined;
  minN?: undefined;
} {
  const patch: {
    key: string;
    targets: undefined;
    board?: undefined;
    turn?: undefined;
    minN?: undefined;
  } = {
    key: topKey,
    targets: undefined,
  };
  if (rec) {
    if (filter.boardFilter !== 'all' && filter.boardFilter !== rec.axes.board) {
      patch.board = undefined;
    }
    if (filter.turnOrderFilter !== 'all' && filter.turnOrderFilter !== rec.axes.turn_order) {
      patch.turn = undefined;
    }
    if (filter.minAvgN > 0 && rec.ai.avgN < filter.minAvgN) {
      patch.minN = undefined;
    }
  }
  return patch;
}
