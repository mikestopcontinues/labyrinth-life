import { diffAxes, jointScoreValue } from './landscape';
import { formatCompactAxisValue } from './ruleset';
import type { JointRecord } from './schemas';

type ShortlistSlotKey = 'open-primary' | 'open-variant' | 'pm18-top' | 'pm18-variant' | 'alt';

export interface PlaytestShortlistItem {
  readonly key: string;
  readonly slot: ShortlistSlotKey;
  readonly slotLabel: string;
  readonly rationale: string;
  readonly record: JointRecord;
  readonly diffsFromReference: readonly string[];
}

function healthRank(r: JointRecord): number {
  if (r.coherent && r.okAll) return 0;
  if (r.coherent) return 1;
  return 2;
}

function compareByTradeoff(a: JointRecord, b: JointRecord): number {
  const rankDiff = healthRank(a) - healthRank(b);
  if (rankDiff !== 0) return rankDiff;
  const scoreDiff = jointScoreValue(b) - jointScoreValue(a);
  if (Math.abs(scoreDiff) > 1e-6) return scoreDiff;
  return b.ai.avgN - a.ai.avgN || a.key.localeCompare(b.key);
}

function countAxisDiffs(a: JointRecord, b: JointRecord): number {
  return diffAxes(a, b).length;
}

function axisDiffRank(axis: string): number {
  if (axis === 'board') return 0;
  if (axis === 'hazard_move') return 1;
  if (axis === 'sanctuary_slot' || axis === 'sanctuary_mode') return 2;
  if (axis === 'command' || axis === 'stealth_mode' || axis === 'charm_mode') return 3;
  if (axis === 'goal_swap' || axis === 'philosophy_mode' || axis === 'luck') return 4;
  if (axis === 'target_offset') return 9;
  return 5;
}

/**
 * Produces up to `maxDiffs` concise, plain-English rule differences between `candidate`
 * and `reference` (never raw slugs).
 */
export function summarizeRuleDiffs(
  candidate: JointRecord,
  reference: JointRecord | null,
  maxDiffs = 3,
): readonly string[] {
  if (!reference || candidate.key === reference.key) return [];
  const raw = diffAxes(reference, candidate);
  const prioritized = raw.toSorted((a, b) => axisDiffRank(a.axis) - axisDiffRank(b.axis));
  return prioritized.slice(0, maxDiffs).map((d) => {
    if (d.axis === 'target_offset') {
      return `Targets ${formatCompactAxisValue(d.axis, d.candVal)}`;
    }
    return formatCompactAxisValue(d.axis, d.candVal);
  });
}

/**
 * Curates up to 4 structurally distinct, high-value MP rulesets for immediate human
 * playtesting: top Open table pick, a structurally distinct Open table variant (>=2 rule
 * differences when available), top Play Mat (18 loops), and top Play Mat (9 loops).
 * Never duplicates keys or fabricates missing boards.
 */
export function curatePlaytestShortlist(
  records: readonly JointRecord[],
  referenceRecord?: JointRecord | null,
  maxItems = 4,
): readonly PlaytestShortlistItem[] {
  if (records.length === 0 || maxItems <= 0) return [];
  const pool = records;
  const chosen: {
    readonly slot: ShortlistSlotKey;
    readonly slotLabel: string;
    readonly rationale: string;
    readonly record: JointRecord;
  }[] = [];
  const usedKeys = new Set<string>();

  const pickBest = (
    list: readonly JointRecord[],
    slot: ShortlistSlotKey,
    slotLabel: string,
    rationale: string,
  ): JointRecord | null => {
    const sorted = list.filter((r) => !usedKeys.has(r.key)).toSorted(compareByTradeoff);
    const hit = sorted[0] ?? null;
    if (!hit) return null;
    usedKeys.add(hit.key);
    chosen.push({ slot, slotLabel, rationale, record: hit });
    return hit;
  };

  const openPool = pool.filter((r) => r.axes.board === 'open');
  const openTop = pickBest(
    openPool,
    'open-primary',
    'Open Table Pick',
    'Highest overall trade-off on the unbounded table',
  );

  if (chosen.length < maxItems && openTop) {
    const distinctTwo = openPool.filter(
      (r) => !usedKeys.has(r.key) && countAxisDiffs(openTop, r) >= 2,
    );
    const distinctOne = openPool.filter(
      (r) => !usedKeys.has(r.key) && countAxisDiffs(openTop, r) >= 1,
    );
    pickBest(
      distinctTwo.length > 0 ? distinctTwo : distinctOne,
      'open-variant',
      'Open Variant',
      distinctTwo.length > 0
        ? 'Distinct rules feel vs. Open Table Pick'
        : 'Closest alternative on Open Table',
    );
  }

  const pm18Pool = pool.filter((r) => r.axes.board === 'pm18');
  let pm18Top: JointRecord | null = null;
  if (chosen.length < maxItems) {
    pm18Top = pickBest(
      pm18Pool,
      'pm18-top',
      'Mat · 18 Loops',
      'Top bounded Play Mat (18 rim loops)',
    );
  }

  if (chosen.length < maxItems && pm18Top) {
    const basePm = pm18Top;
    const distinctPm = pm18Pool.filter(
      (r) => !usedKeys.has(r.key) && countAxisDiffs(basePm, r) >= 2,
    );
    const anyPm = pm18Pool.filter((r) => !usedKeys.has(r.key) && countAxisDiffs(basePm, r) >= 1);
    pickBest(
      distinctPm.length > 0 ? distinctPm : anyPm,
      'pm18-variant',
      'Mat Variant',
      distinctPm.length > 0
        ? 'Distinct rules feel on Play Mat (18 loops)'
        : 'Closest alternative on Play Mat (18 loops)',
    );
  }

  if (chosen.length < maxItems) {
    const remaining = pool.filter((r) => !usedKeys.has(r.key)).toSorted(compareByTradeoff);
    for (const rec of remaining) {
      if (chosen.length >= maxItems) break;
      if (chosen.some((item) => countAxisDiffs(item.record, rec) === 0)) continue;
      usedKeys.add(rec.key);
      chosen.push({
        slot: 'alt',
        slotLabel: `Option ${chosen.length + 1}`,
        rationale: 'Next distinct trade-off candidate',
        record: rec,
      });
    }
  }

  const ref = referenceRecord ?? chosen[0]?.record ?? null;
  return chosen.map((item) => ({
    key: item.record.key,
    slot: item.slot,
    slotLabel: item.slotLabel,
    rationale: item.rationale,
    record: item.record,
    diffsFromReference: summarizeRuleDiffs(item.record, ref, 3),
  }));
}
