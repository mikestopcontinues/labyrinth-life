import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ConfigAxes, JointRecord } from '~/lib/domain/schemas';
import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
import { PlaytestShortlistPlate } from './PlaytestShortlistPlate';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof PlaytestShortlistPlate>) {
  const host = document.createElement('div');
  document.body.append(host);
  const dispose = render(view, host);
  disposers.push(() => {
    dispose();
    host.remove();
  });
  return host;
}

afterEach(() => {
  while (disposers.length > 0) {
    disposers.pop()?.();
  }
});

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

function makeRecord(key: string, joint5: number, patch: Partial<ConfigAxes> = {}): JointRecord {
  return {
    key,
    id: key,
    label: key,
    tags: [],
    axes: { ...BASE_AXES, ...patch },
    coherent: true,
    okAll: true,
    jointParetoStd: true,
    jointScore: joint5,
    ai: {
      raw: joint5,
      raw246: joint5,
      eb246: joint5,
      eb5: joint5,
      avgN: 36,
      skill: 80,
      pacing: 85,
      arc: 82,
      fairness: 90,
      turns: 22,
      p95: 34,
      sdPct: 0,
      lossPct: 10,
      ded: 0.72,
      vl: 0.4,
    },
    audience: {
      coalition: 7.5,
      cqrBgg: 7.6,
      cqr80: [7.2, 7.9],
      bggNorm100: 93,
      coreBgg: 7.9,
      addrBgg: 7.6,
      buyerBgg: 7.5,
      strategy24p: 7.5,
      social46p: 7.4,
      lossAversion: 0.08,
      weight: 2.1,
      sweetMaxP: 5,
      paretoAudience: true,
      bestAt: 'Best: 3P/4P',
      teachMin: 5.4,
      playTimeMin: 24,
      churnPct: 4.2,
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

describe('PlaytestShortlistPlate', () => {
  it('renders curated shortlist items with compact Playtest deep links and Inspect actions', () => {
    const records = [
      makeRecord('open-1', 91.5),
      makeRecord('open-2', 90.0, { market_mode: 'open-3', sanctuary_slot: 'deviance' }),
      makeRecord('pm18-1', 89.2, { board: 'pm18' }),
      makeRecord('pm9-1', 88.4, { board: 'pm9' }),
    ];
    const items = curatePlaytestShortlist(records, records[0]);
    const onSelect = vi.fn();

    const host = mount(() => (
      <PlaytestShortlistPlate
        items={items}
        selectedKey="open-1"
        onSelectKey={onSelect}
        subtitle="4 distinct rulesets ready to play"
      />
    ));

    expect(host.querySelector('h2')?.textContent).toBe('Playtest Shortlist');
    expect(host.textContent).toContain('Open Table Pick');
    expect(host.textContent).toContain('Open Variant');
    expect(host.textContent).toContain('Mat · 18 Loops');
    expect(host.textContent).toContain('Mat · 9 Loops');

    const playLinks = [...host.querySelectorAll('a')].filter((a) =>
      a.getAttribute('aria-label')?.startsWith('Play '),
    );
    expect(playLinks).toHaveLength(4);
    expect(playLinks[1]!.getAttribute('href')).toContain('mk=open-3');
    expect(playLinks[2]!.getAttribute('href')).toContain('bd=pm18');
    expect(playLinks[3]!.getAttribute('href')).toContain('bd=pm9');

    const inspectButtons = [...host.querySelectorAll('button')];
    expect(inspectButtons[0]!.getAttribute('aria-pressed')).toBe('true');
    inspectButtons[2]!.click();
    expect(onSelect).toHaveBeenCalledWith('pm18-1');
  });

  it('renders nothing when shortlist is empty', () => {
    const host = mount(() => <PlaytestShortlistPlate items={[]} />);
    expect(host.textContent).toBe('');
  });
});
