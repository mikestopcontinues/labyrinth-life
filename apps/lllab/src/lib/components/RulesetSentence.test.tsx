import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { buildLandscapeIndex } from '~/lib/domain/landscape';
import type { JointRecord } from '~/lib/domain/schemas';
import { RulesetSentence } from './RulesetSentence';

const disposers: (() => void)[] = [];

afterEach(() => {
  while (disposers.length > 0) disposers.pop()?.();
});

function makeRecord(
  key: string,
  eb5: number,
  cqrBgg: number,
  jointScore5p: number,
  isSurrogate = false,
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
      rules_weight: 2.2,
    },
    ai: {
      raw: eb5,
      raw246: eb5,
      eb246: eb5,
      eb5,
      ci90Lo: eb5 - 1.5,
      ci90Hi: eb5 + 1.5,
      avgN: isSurrogate ? 0 : 180,
      skill: 80,
      pacing: 80,
      arc: 80,
      fairness: 80,
      turns: 34,
      p95: 54,
      sdPct: 12,
      lossPct: 4,
      ded: 0,
      vl: 0.05,
    },
    audience: {
      coalition: cqrBgg,
      bggNorm100: 78,
      coreBgg: cqrBgg,
      addrBgg: cqrBgg,
      buyerBgg: cqrBgg,
      churnPct: 5,
      strategy24p: 4,
      social46p: 4,
      lossAversion: 0.2,
      teachMin: 7,
      weight: 2.2,
      playTimeMin: 45,
      sweetMaxP: 4,
      bestAt: '4P',
      paretoAudience: true,
      cqrBgg,
      cqr90: [cqrBgg - 0.3, cqrBgg + 0.3],
      frictions: [],
      cohorts: [],
      poll: [],
    },
    bayes: {
      source: isSurrogate ? 'surrogate' : 'measured',
      joint5Mean: jointScore5p,
      joint5Sd: isSurrogate ? 2.1 : 0.8,
      joint5Ci90: [jointScore5p - 1.5, jointScore5p + 1.5],
      joint5Ci95: [jointScore5p - 2.0, jointScore5p + 2.0],
      bggCi90: [cqrBgg - 0.3, cqrBgg + 0.3],
      pGatePass: 0.9,
      pPareto: 0.5,
      pTopK: 0.3,
      acquisitionScore: 0.4,
      acquisitionBucket: isSurrogate ? 'surrogate' : 'verified',
      minCellN: isSurrogate ? 0 : 180,
      maxCellN: isSurrogate ? 0 : 180,
      totalGames: isSurrogate ? 0 : 720,
    },
    jointScore: jointScore5p,
    jointScore5p,
    cells: [],
    jointParetoStd: true,
  };
}

describe('RulesetSentence live outcome strip', () => {
  it('renders measured/surrogate badges, CI intervals, deltas vs baseline, and target override badge', () => {
    const base = makeRecord('base-key', 82.0, 7.35, 81.5, false);
    const cur = makeRecord('cur-key', 86.2, 7.58, 85.4, true);
    const index = buildLandscapeIndex([base, cur]);

    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <RulesetSentence
          record={cur}
          effectiveRecord={cur}
          baseline={base}
          targetOverrideActive
          ladder={[]}
          index={index}
          metric="eb5"
          canGoBack={false}
          onSelect={vi.fn()}
          onBack={vi.fn()}
          onTogglePin={vi.fn()}
          onJumpGlobalBest={vi.fn()}
          onJumpBestAudience={vi.fn()}
          onJumpPareto={vi.fn()}
        />
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });
    flush();

    expect(host.querySelector('[aria-label="Active ruleset controls"]')).toBeTruthy();
    expect(host.textContent).toContain('86.2');
    expect(host.textContent).toContain('±1.5');
    expect(host.textContent).toContain('7.58');
    expect(host.textContent).toContain('±0.30');
    expect(host.textContent).toContain('vs baseline');
    expect(host.textContent).toContain('Surrogate estimate · 0g');
    expect(host.textContent).toContain('Target override');
    expect(host.textContent).toContain('Pass');
  });

  it('renders vs prev, Measured badge, Fails checks, and vs T* target override comparison on same key', () => {
    const prev = makeRecord('prev-key', 80.0, 7.2, 79.0, false);
    const cur = makeRecord('same-key', 83.5, 7.45, 82.0, false);
    const curFail: JointRecord = { ...cur, okAll: false };
    const index = buildLandscapeIndex([prev, curFail]);

    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <RulesetSentence
          record={curFail}
          effectiveRecord={curFail}
          previousRecord={prev}
          baseline={null}
          ladder={[]}
          index={index}
          metric="eb5"
          canGoBack
          onSelect={vi.fn()}
          onBack={vi.fn()}
          onTogglePin={vi.fn()}
          onJumpGlobalBest={vi.fn()}
          onJumpBestAudience={vi.fn()}
          onJumpPareto={vi.fn()}
        />
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });
    flush();

    expect(host.textContent).toContain('vs prev');
    expect(host.textContent).toContain('Measured · 180g');
    expect(host.textContent).toContain('Fails checks');

    const hostOverride = document.createElement('div');
    document.body.append(hostOverride);
    const effective = makeRecord('same-key', 85.0, 7.55, 84.0, true);
    const dispose2 = render(
      () => (
        <RulesetSentence
          record={cur}
          effectiveRecord={effective}
          baseline={null}
          targetOverrideActive
          ladder={[]}
          index={index}
          metric="eb5"
          canGoBack={false}
          onSelect={vi.fn()}
          onBack={vi.fn()}
          onTogglePin={vi.fn()}
          onJumpGlobalBest={vi.fn()}
          onJumpBestAudience={vi.fn()}
          onJumpPareto={vi.fn()}
        />
      ),
      hostOverride,
    );
    disposers.push(() => {
      dispose2();
      hostOverride.remove();
    });
    flush();

    expect(hostOverride.textContent).toContain('vs T*');
    expect(hostOverride.textContent).toContain('+1.5');
    expect(hostOverride.textContent).toContain('Target override');
  });
});
