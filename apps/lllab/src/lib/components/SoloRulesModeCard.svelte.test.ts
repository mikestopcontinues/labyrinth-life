import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import type { SoloRulesModeSpec } from '~/lib/domain/solo';
import SoloRulesModeCard from './SoloRulesModeCard.svelte';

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

const SHADOW_V7_SPEC: SoloRulesModeSpec = {
  archetype: 'shadow-hunt',
  name: 'Shadow Hunt',
  tagline: 'Hunt or be hunted.',
  currentChampionLabel: 'v7-shadow/r2-s5-1entry-t11-d30-l3',
  setup: ['Deal 3 face-up goals.'],
  turnStructure: ['1. Choose turn order.'],
  specialRules: ['Gaze dare bonus.'],
  winLoss: {
    win: 'Reach 11 points.',
    loss: 'Lose all 3 torches.',
    difficultyLadder: ['Rung 2: t=11'],
  },
  evaluatedVariations: [],
  upcomingWave3Variations: [],
};

describe('SoloRulesModeCard', () => {
  it('keeps documented v7 rules strictly linked to the matching v7 preset', () => {
    const host = mountHost();
    const app = mount(SoloRulesModeCard, {
      target: host,
      props: { mode: SHADOW_V7_SPEC },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const link = host.querySelector('a');
    expect(link).toBeTruthy();
    expect(link?.textContent?.trim()).toBe('Play v7 Solo');
    expect(link?.getAttribute('href')).toBe(
      'http://localhost:4173/play?mode=solo&solo=shadow-hunt',
    );
    expect(link?.getAttribute('title')).toContain('v7 preset matching these documented rules');
  });

  it('links to the active Wave-1 clean preset when viewing a Bayes dataset', () => {
    const host = mountHost();
    const app = mount(SoloRulesModeCard, {
      target: host,
      props: { mode: SHADOW_V7_SPEC, dataset: 'bayes-wave65' },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const link = host.querySelector('a');
    expect(link?.textContent?.trim()).toBe('Play Solo');
    expect(link?.getAttribute('href')).toBe(
      'http://localhost:4173/play?mode=solo&solo=shadow-hunt-clean',
    );
  });
});
