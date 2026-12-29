import { describe, expect, it } from 'vitest';
import type { ConfigAxes, JointRecord } from './schemas';
import { curatePlaytestShortlist, summarizeRuleDiffs } from './shortlist';

const BASE_AXES: ConfigAxes = {
  board: 'open',
  turn_order: 'choice',
  hazards: 'physical-only',
  void_rule: 'optional-swap',
  hazard_move: 'ricochet',
  luck: 'draw2-keep3',
  sanctuary_slot: 'know-how',
  sanctuary_mode: 'self-or-perim',
  command: 'hijack3',
  rules_weight: 5,
  know_how_override: 'remove-only',
  deck_exhaustion: 'reshuffle',
  move_steps: '5',
  power_use: 'optional',
  fresh_hex: 'once-per-turn',
  goal_swap: 'draw2-pick1',
  market_mode: 'blind-deck',
  chapters_mode: 'midlife-50',
  side_hustle_mode: 'luck-only',
  greed_reinvention: 'on',
  last_lap_finale: 'off',
  mid_stride_play: 'off',
  creativity_mode: 'board-only',
  faith_mode: 'table-goal-fallback',
  two_player_mode: 'twin-explorers-sum',
};

function makeRec(
  key: string,
  joint5: number,
  axesPatch: Partial<ConfigAxes> = {},
  opts: { coherent?: boolean; okAll?: boolean } = {},
): JointRecord {
  const axes = { ...BASE_AXES, ...axesPatch };
  return {
    key,
    id: key,
    label: key,
    tags: [],
    axes,
    coherent: opts.coherent ?? true,
    okAll: opts.okAll ?? true,
    jointParetoStd: false,
    jointScore: joint5,
    ai: {
      raw: joint5,
      raw246: joint5,
      eb246: joint5,
      eb5: joint5,
      avgN: 40,
      skill: 80,
      pacing: 85,
      arc: 82,
      fairness: 90,
      turns: 22,
      p95: 34,
      sdPct: 0,
      lossPct: 12,
      ded: 0.7,
      vl: 0.4,
    },
    audience: {
      coalition: 7.4,
      cqrBgg: 7.55,
      cqr80: [7.2, 7.9],
      bggNorm100: 92,
      coreBgg: 7.8,
      addrBgg: 7.5,
      buyerBgg: 7.4,
      strategy24p: 7.5,
      social46p: 7.4,
      lossAversion: 0.08,
      weight: 2.1,
      sweetMaxP: 5,
      paretoAudience: false,
      bestAt: 'Best: 3P/4P',
      teachMin: 5.5,
      playTimeMin: 24,
      churnPct: 4.5,
      cohorts: [],
      poll: [],
      frictions: [],
    },
    cells: [],
    bayes: {
      source: 'measured',
      joint5Mean: joint5,
      joint5Sd: 0.4,
      joint5Ci90: [joint5 - 1, joint5 + 1],
      joint5Ci95: [joint5 - 1.2, joint5 + 1.2],
      bggCi90: [7.2, 7.9],
      pGatePass: 0.99,
      pPareto: 0.8,
      pTopK: 0.7,
      acquisitionScore: 0.2,
      acquisitionBucket: 'verified',
      minCellN: 36,
      maxCellN: 44,
      totalGames: 160,
      targetOpt: {
        optimal: [26, 23, 20, 19, 19],
        monotonic: [26, 23, 20, 19, 19],
        atBounds: [false, false, false, false, false],
        range: [10, 30],
      },
    },
  };
}

describe('curatePlaytestShortlist', () => {
  it('picks top Open, >=2-axis distinct Open variant, top PM18, and top PM9 with zero duplicates', () => {
    const records = [
      makeRec('open-top', 92.0),
      makeRec('open-clone', 91.5, { market_mode: 'open-3' }), // only 1 diff
      makeRec('open-alt', 90.2, { market_mode: 'open-3', sanctuary_slot: 'deviance' }), // 2 diffs
      makeRec('pm18-top', 89.8, { board: 'pm18', hazards: 'all-three' }),
      makeRec('pm18-low', 84.0, { board: 'pm18' }),
      makeRec('pm9-top', 88.9, { board: 'pm9', turn_order: 'move-first' }),
      makeRec('pm9-low', 83.2, { board: 'pm9' }),
    ];

    const list = curatePlaytestShortlist(records, records[0]);
    expect(list.map((i) => i.key)).toEqual(['open-top', 'open-alt', 'pm18-top', 'pm9-top']);
    expect(list.map((i) => i.slotLabel)).toEqual([
      'Open Table Pick',
      'Open Variant',
      'Mat · 18 Loops',
      'Mat · 9 Loops',
    ]);
    expect(list[0]!.diffsFromReference).toEqual([]);
    expect(list[1]!.diffsFromReference.length).toBeGreaterThanOrEqual(2);
    expect(list[2]!.diffsFromReference[0]).toContain('18');
  });

  it('prefers healthy records and handles empty or sparse pools gracefully without fabricating rows', () => {
    expect(curatePlaytestShortlist([])).toEqual([]);
    const sparse = [
      makeRec('bad', 99.0, {}, { coherent: false, okAll: false }),
      makeRec('good-1', 88.0),
      makeRec('good-2', 85.0, { market_mode: 'open-2', void_rule: 'auto-replace' }),
    ];
    const list = curatePlaytestShortlist(sparse);
    expect(list.map((i) => i.key)).toEqual(['good-1', 'good-2']);

    const oneHealthy = [
      makeRec('bad-high', 99.0, {}, { coherent: false, okAll: false }),
      makeRec('good-only', 82.0),
      makeRec('dup-of-good', 81.0, {}, { coherent: false, okAll: false }),
    ];
    expect(curatePlaytestShortlist(oneHealthy).map((i) => i.key)).toEqual(['good-only']);
  });

  it('summarizes plain-English rule differences prioritized by player feel', () => {
    const base = makeRec('base', 90);
    const cand = makeRec('cand', 89, {
      board: 'pm9',
      turn_order: 'move-first',
      market_mode: 'open-3',
      faith_mode: 'own-goal-only',
    });
    const diffs = summarizeRuleDiffs(cand, base, 3);
    expect(diffs).toHaveLength(3);
    expect(diffs.join(' ')).not.toContain('move-first');
    expect(diffs.join(' ')).not.toContain('pm9');
    expect(diffs.join(' ')).not.toContain('open-3');
  });
});
