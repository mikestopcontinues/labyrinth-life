import { diffAxes, jointScoreValue } from './landscape';
import { formatCompactAxisValue } from './ruleset';
import type { JointRecord } from './schemas';

type ShortlistSlotKey = 'open-primary' | 'open-variant' | 'pm18-top' | 'pm9-top' | 'alt';

export interface PlaytestShortlistItem {
  readonly key: string;
  readonly slot: ShortlistSlotKey;
  readonly slotLabel: string;
  readonly rationale: string;
  readonly record: JointRecord;
  readonly diffsFromReference: readonly string[];
}

function compareByTradeoff(a: JointRecord, b: JointRecord): number {
  const scoreDiff = jointScoreValue(b) - jointScoreValue(a);
  if (Math.abs(scoreDiff) > 1e-6) return scoreDiff;
  return b.ai.avgN - a.ai.avgN || a.key.localeCompare(b.key);
}

function preferHealthy(records: readonly JointRecord[]): readonly JointRecord[] {
  const healthy = records.filter((r) => r.coherent && r.okAll);
  if (healthy.length >= 2) return healthy;
  const coherent = records.filter((r) => r.coherent);
  if (coherent.length >= 2) return coherent;
  return records;
}

function countAxisDiffs(a: JointRecord, b: JointRecord): number {
  return diffAxes(a, b).length;
}

function axisDiffRank(axis: string): number {
  if (axis === 'board') return 0;
  if (axis === 'turn_order') return 1;
  if (axis === 'market_mode') return 2;
  if (axis === 'hazards' || axis === 'void_rule') return 3;
  if (axis === 'sanctuary_slot' || axis === 'command') return 4;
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
  const pool = preferHealthy(records);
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

  if (chosen.length < maxItems) {
    pickBest(
      pool.filter((r) => r.axes.board === 'pm18'),
      'pm18-top',
      'Mat · 18 Loops',
      'Top bounded Play Mat (18 rim loops)',
    );
  }

  if (chosen.length < maxItems) {
    pickBest(
      pool.filter((r) => r.axes.board === 'pm9'),
      'pm9-top',
      'Mat · 9 Loops',
      'Top compact Play Mat (9 rim loops)',
    );
  }

  if (chosen.length < maxItems) {
    const remaining = pool.filter((r) => !usedKeys.has(r.key)).toSorted(compareByTradeoff);
    for (const rec of remaining) {
      if (chosen.length >= maxItems) break;
      const anchor = chosen[0]?.record;
      if (anchor && remaining.length > 1 && countAxisDiffs(anchor, rec) === 0) continue;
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
