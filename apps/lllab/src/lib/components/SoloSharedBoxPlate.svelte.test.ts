import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LiveSharedBoxSummary, LiveSoloAudienceEval } from '~/lib/domain/solo';
import SoloSharedBoxPlate from './SoloSharedBoxPlate.svelte';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

afterEach(() => {
  while (cleanups.length > 0) {
    cleanups.pop()?.();
  }
});

const SUMMARY: LiveSharedBoxSummary = {
  baseMpBgg: 7.42,
  baseMpBggSource: 'mp-snapshot',
  soloVoterShare: 0.22,
  bestConfigId: 'cfg-best',
  bestArchetype: 'shadow-hunt',
  bestLabel: 'v7-shadow/r3-s5',
  bestSoloBgg: 7.75,
  combinedBoxBgg: 7.51,
  soloUpliftDelta: 0.09,
  recommended1POnBox: true,
  modeCountScored: 16,
};

const SELECTED_EVAL: LiveSoloAudienceEval = {
  profileTier: 'az',
  soloBgg: 7.12,
  soloBestPct: 38,
  soloRecPct: 44,
  soloNotRecPct: 18,
  puzzleTacticianBgg: 7.35,
  briskLunchbreakBgg: 7.01,
  automaSkepticBgg: 6.79,
  bounceFlags: ['High bot/upkeep overhead (>0.45) triggers solo table bounce'],
  baseMpBgg: 7.42,
  combinedBoxBgg: 7.35,
  soloUpliftDelta: -0.07,
  recommended1POnBox: true,
};

describe('SoloSharedBoxPlate', () => {
  it('renders live shared-box uplift, buyer archetypes, bounce flags, and top-mode jump', () => {
    const onSelectBest = vi.fn();
    const host = mountHost();
    const app = mount(SoloSharedBoxPlate, {
      target: host,
      props: {
        summary: SUMMARY,
        selectedEval: SELECTED_EVAL,
        selectedConfigId: 'cfg-other',
        selectedLabel: 'v7-rival/r3-wake',
        onSelectBest,
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.querySelector('h2')?.textContent?.trim()).toBe('Shared-Box Impact (1P + 2P–5P)');
    expect(host.textContent).toContain('7.12');
    expect(host.textContent).toContain('7.35');
    expect(host.textContent).toContain('−0.07');
    expect(host.textContent).toContain('Puzzle Tacticians');
    expect(host.textContent).toContain('High bot/upkeep overhead');

    const jumpBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Inspect top mode'),
    );
    expect(jumpBtn).toBeTruthy();
    jumpBtn?.click();
    expect(onSelectBest).toHaveBeenCalledTimes(1);
  });

  it('uses Best 1P BGG fallback label and hides jump row when viewing best config', () => {
    const host = mountHost();
    const app = mount(SoloSharedBoxPlate, {
      target: host,
      props: {
        summary: SUMMARY,
        selectedEval: null,
        selectedConfigId: 'cfg-best',
        selectedLabel: 'v7-shadow/r3-s5',
        onSelectBest: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.textContent).toContain('Best 1P BGG');
    expect(host.textContent).not.toContain('Inspect top mode');
  });
});
