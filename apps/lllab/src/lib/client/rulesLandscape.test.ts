import { describe, expect, it } from 'vitest';
import type { JointRecord } from '~/lib/domain/schemas';
import { mergeNeighborhoodRecords } from '~/pages/rules/rulesLandscapeHelpers';

function makeRecord(
  key: string,
  source: 'measured' | 'surrogate',
  cqrBgg: number,
  joint5Mean: number,
): JointRecord {
  return {
    key,
    id: key,
    label: key,
    tags: [],
    coherent: true,
    okAll: true,
    axes: {
      board: 'open',
      turn_order: 'choice',
      hazards: 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'ricochet',
      luck: 'draw2-keep3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-or-perim',
      command: 'hijack3',
      rules_weight: 2,
    },
    ai: {
      raw: 85,
      raw246: 85,
      eb246: 85,
      eb5: 85,
      avgN: source === 'measured' ? 48 : 0,
      skill: 80,
      pacing: 90,
      arc: 82,
      fairness: 88,
      turns: 34,
      p95: 55,
      sdPct: 0.5,
      lossPct: 6,
      ded: 0.01,
      vl: 0.2,
    },
    audience: {
      coalition: cqrBgg,
      bggNorm100: 88,
      coreBgg: cqrBgg,
      addrBgg: cqrBgg,
      buyerBgg: cqrBgg,
      churnPct: 2,
      strategy24p: cqrBgg,
      social46p: cqrBgg,
      lossAversion: 0.03,
      teachMin: 5,
      weight: 2,
      playTimeMin: 25,
      sweetMaxP: 5,
      bestAt: '3–4P',
      paretoAudience: false,
      cqrBgg,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    bayes: {
      source,
      joint5Mean,
      joint5Sd: 0.8,
      joint5Ci90: [joint5Mean - 1.3, joint5Mean + 1.3],
      joint5Ci95: [joint5Mean - 1.6, joint5Mean + 1.6],
      bggCi90: [cqrBgg - 0.2, cqrBgg + 0.2],
      pGatePass: 0.95,
      pPareto: 0.5,
      pTopK: 0.4,
      acquisitionScore: 0.2,
      acquisitionBucket: 'settled',
      minCellN: source === 'measured' ? 32 : 0,
      maxCellN: source === 'measured' ? 64 : 0,
      totalGames: source === 'measured' ? 192 : 0,
    },
    jointScore: joint5Mean,
    jointScore5p: joint5Mean,
    cells: [],
    jointParetoStd: false,
  };
}

describe('mergeNeighborhoodRecords', () => {
  it('never overwrites a fresh measured base record with a cached neighbor while upgrading surrogate base records and adding missing keys', () => {
    const freshMeasured = makeRecord('cfg-measured', 'measured', 7.82, 90.4);
    const baseSurrogate = makeRecord('cfg-surr', 'surrogate', 7.3, 81.0);
    const baseSurrogateStay = makeRecord('cfg-surr-stay', 'surrogate', 7.35, 82.0);
    const base = [freshMeasured, baseSurrogate, baseSurrogateStay];
    const baseByKey = new Map(base.map((r) => [r.key, r]));

    const staleCachedMeasured = makeRecord('cfg-measured', 'measured', 7.41, 83.2);
    const upgradedMeasured = makeRecord('cfg-surr', 'measured', 7.64, 87.5);
    const cachedSurrogate = makeRecord('cfg-surr-stay', 'surrogate', 7.1, 79.0);
    const brandNewNeighbor = makeRecord('cfg-neighbor-only', 'surrogate', 7.55, 85.1);

    const merged = mergeNeighborhoodRecords(base, baseByKey, [
      staleCachedMeasured,
      upgradedMeasured,
      cachedSurrogate,
      brandNewNeighbor,
    ]);
    const byKey = new Map(merged.map((r) => [r.key, r]));

    expect(byKey.size).toBe(4);
    // Fresh measured record in baseByKey MUST win over cached neighbor!
    expect(byKey.get('cfg-measured')?.audience.cqrBgg).toBe(7.82);
    expect(byKey.get('cfg-measured')?.jointScore5p).toBe(90.4);
    // Surrogate base record IS upgraded when same-version neighbor is measured
    expect(byKey.get('cfg-surr')?.bayes?.source).toBe('measured');
    expect(byKey.get('cfg-surr')?.audience.cqrBgg).toBe(7.64);
    // Surrogate base record is NOT overwritten by a cached surrogate neighbor
    expect(byKey.get('cfg-surr-stay')?.audience.cqrBgg).toBe(7.35);
    // Keys missing from baseByKey ARE overlaid
    expect(byKey.get('cfg-neighbor-only')?.audience.cqrBgg).toBe(7.55);
  });
});
