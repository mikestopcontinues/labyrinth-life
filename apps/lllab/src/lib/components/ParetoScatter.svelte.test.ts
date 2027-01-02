import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_ELIGIBILITY } from '~/lib/domain/landscape';
import type { JointRecord } from '~/lib/domain/schemas';

vi.mock('~/lib/client/echartsCore', () => ({
  echarts: {
    init: () => ({ on: vi.fn(), setOption: vi.fn(), resize: vi.fn(), dispose: vi.fn() }),
  },
}));

import ParetoScatter from './ParetoScatter.svelte';

function makeRecord(key: string, avgN: number): JointRecord {
  return {
    key,
    id: key,
    label: key,
    tags: [],
    coherent: true,
    okAll: true,
    axes: {
      board: 'open',
      hazard_move: 'stop',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-or-perim',
      luck: 'draw3-keep3',
      command: 'hijack3',
      rules_weight: 2,
    },
    ai: {
      raw: 84,
      raw246: 84,
      eb246: 84,
      eb5: 84,
      avgN,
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
      coalition: 7.6,
      bggNorm100: 88,
      coreBgg: 7.6,
      addrBgg: 7.6,
      buyerBgg: 7.6,
      churnPct: 2,
      strategy24p: 7.6,
      social46p: 7.6,
      lossAversion: 0.03,
      teachMin: 5,
      weight: 2,
      playTimeMin: 25,
      sweetMaxP: 5,
      bestAt: '3–4P',
      paretoAudience: false,
      cqrBgg: 7.6,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    jointScore: 84,
    jointScore5p: 84,
    cells: [],
    jointParetoStd: false,
  };
}

const cleanups: (() => void)[] = [];

afterEach(() => {
  while (cleanups.length > 0) cleanups.pop()?.();
});

describe('ParetoScatter empty-filter notice', () => {
  it('shows max tested games and fires onResetFilters when 0 rulesets match', () => {
    const onResetFilters = vi.fn();
    const host = document.createElement('div');
    document.body.append(host);
    const app = mount(ParetoScatter, {
      target: host,
      props: {
        records: [makeRecord('a', 36), makeRecord('b', 84)],
        frontier: [],
        selectedKey: 'a',
        baselineKey: null,
        filter: { ...DEFAULT_ELIGIBILITY, minAvgN: 180, activeSweepOnly: true },
        onSelect: vi.fn(),
        onResetFilters,
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.textContent).toContain('0 rulesets match current filters — max tested is 84g');
    expect(host.textContent).toContain('Active sweep only');
    const resetBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Reset filters'),
    );
    expect(resetBtn).toBeDefined();
    resetBtn?.click();
    expect(onResetFilters).toHaveBeenCalledTimes(1);
  });
});
