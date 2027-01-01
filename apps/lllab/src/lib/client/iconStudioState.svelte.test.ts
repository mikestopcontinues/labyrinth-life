import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { IconStudioPayload } from '~/lib/client/api';

const fetchIconCandidatesForPowerMock = vi.fn();

vi.mock('@lablife/ui/svelte', () => import('@lablife/contract'));
vi.mock('~/lib/client/api', () => ({
  fetchIconCandidatesForPower: (...args: unknown[]) => fetchIconCandidatesForPowerMock(...args),
}));

import { CANONICAL_POWER_META } from '@lablife/contract';
import { useIconCandidateStore } from '~/pages/roles/useIconCandidateStore.svelte';
import {
  buildProductionDefaultIconIds,
  resolveIconSvgPath,
  resolvePresetIconsBySetId,
  type IconCandidate,
} from './iconStudioState';

function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function makeCandidate(overrides: Partial<IconCandidate> = {}): IconCandidate {
  return {
    id: 'logic__c1',
    power: 'logic',
    title: 'Grid',
    svgPathD: 'M0 0 L10 10',
    balancedSvgPathD: 'M1 1 L9 9',
    totalScore100: 92.4,
    rankWithinPower: 1,
    ...overrides,
  };
}

describe('iconStudioState & useIconCandidateStore (Svelte 5 Runes)', () => {
  beforeEach(() => {
    fetchIconCandidatesForPowerMock.mockReset();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('builds production default IDs overriding deviance while preserving other powers', () => {
    const defaults = buildProductionDefaultIconIds({
      logic: 'logic__work_1',
      deviance: 'deviance__old_work',
    });
    expect(defaults).toEqual({
      logic: 'logic__work_1',
      deviance: 'deviance__carbon_baseline__00',
    });
  });

  it('resolves deep-linked preset iconsByPower', () => {
    const rankedSets = [
      {
        setId: 'set_alpha',
        name: 'Alpha',
        strategyTag: 'Balanced',
        description: 'Alpha set',
        rank: 1,
        iconsByPower: { lust: 'lust__a', logic: 'logic__a' },
      },
    ];
    expect(resolvePresetIconsBySetId('LOCKED_CANONICAL', rankedSets, {})).toEqual({});
    expect(resolvePresetIconsBySetId('MIKE_WORKING', rankedSets, {})).toBeNull();
    expect(resolvePresetIconsBySetId('MIKE_WORKING', rankedSets, { lust: 'lust__m' })).toEqual({
      lust: 'lust__m',
    });
    expect(resolvePresetIconsBySetId('set_alpha', rankedSets, {})).toEqual({
      lust: 'lust__a',
      logic: 'logic__a',
    });
    expect(resolvePresetIconsBySetId('unknown_set', rankedSets, {})).toBeNull();
  });

  it('resolves SVG paths preferring balancedSvgPathD, then svgPathD, then canonical meta', () => {
    const byId = new Map<string, Pick<IconCandidate, 'svgPathD' | 'balancedSvgPathD'>>([
      ['logic__bal', { svgPathD: 'M0 0', balancedSvgPathD: 'M2 2' }],
      ['charm__raw', { svgPathD: 'M5 5' }],
    ]);

    expect(resolveIconSvgPath('logic', { logic: 'logic__bal' }, byId)).toBe('M2 2');
    expect(resolveIconSvgPath('charm', { charm: 'charm__raw' }, byId)).toBe('M5 5');
    expect(resolveIconSvgPath('brawn', { brawn: 'missing_id' }, byId)).toBe(
      CANONICAL_POWER_META['brawn']?.iconPath ?? '',
    );
    expect(resolveIconSvgPath('unknown-power', {}, byId)).toBe('');
  });

  it('lazy-loads missing powers, prunes stale selections, and avoids infinite spin on failure', async () => {
    const initialLust: IconCandidate = makeCandidate({
      id: 'lust__c1',
      power: 'lust',
      rankWithinPower: 1,
      svgPathD: 'M10 10',
      balancedSvgPathD: 'M11 11',
    });
    const fetchedLogic2 = makeCandidate({ id: 'logic__c2', power: 'logic', rankWithinPower: 2 });
    const fetchedLogic1 = makeCandidate({ id: 'logic__c1', power: 'logic', rankWithinPower: 1 });

    fetchIconCandidatesForPowerMock
      .mockResolvedValueOnce({ power: 'logic', candidates: [fetchedLogic2, fetchedLogic1] })
      .mockRejectedValueOnce(new Error('network down'));

    const permutations: IconStudioPayload['permutations'] = {
      generatedAt: '2026-12-27T00:00:00Z',
      totalCandidates: 160,
      candidatesPerPower: 10,
      mikeWorkingSelection: { lust: 'lust__c1' },
      rankedSets: [
        {
          setId: 'set-1',
          name: 'Top Set',
          strategyTag: 'Balanced',
          description: 'Clean set',
          rank: 1,
          iconsByPower: { lust: 'lust__c1' },
        },
      ],
      loadedPowers: ['lust'],
      candidates: [initialLust],
    };

    let activePower = $state('lust');
    let initialized = $state(false);
    let selected = $state.raw<Record<string, string>>({
      lust: 'lust__stale_removed',
      logic: 'logic__stale_id',
    });
    let store!: ReturnType<typeof useIconCandidateStore>;

    const stop = $effect.root(() => {
      store = useIconCandidateStore({
        getPermutations: () => permutations,
        getSelectedByPower: () => selected,
        setSelectedByPower: (next) => {
          selected = next;
        },
        getInitialized: () => initialized,
        getActivePower: () => activePower,
        pruneStale: true,
      });
    });

    try {
      flushSync();
      expect(fetchIconCandidatesForPowerMock).not.toHaveBeenCalled();

      initialized = true;
      flushSync();
      await flushMicrotasks();
      flushSync();

      expect(fetchIconCandidatesForPowerMock).toHaveBeenCalledTimes(1);
      expect(fetchIconCandidatesForPowerMock).toHaveBeenCalledWith('logic');
      expect(selected['lust']).toBeUndefined();
      expect(selected['logic']).toBeUndefined();
      expect(store.candidatesByPower.get('logic')?.map((c) => c.id)).toEqual([
        'logic__c1',
        'logic__c2',
      ]);
      expect(store.loadedPowers.has('logic')).toBe(true);

      selected = { logic: 'logic__c1' };
      flushSync();
      expect(store.resolveIconPath('logic')).toBe('M1 1 L9 9');
      expect(store.iconOverrides['logic']).toBe('M1 1 L9 9');

      activePower = 'stealth';
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(fetchIconCandidatesForPowerMock).toHaveBeenCalledTimes(2);

      store.ensurePowerLoaded('stealth');
      store.ensurePowerLoaded('not-a-power');
      await flushMicrotasks();
      expect(fetchIconCandidatesForPowerMock).toHaveBeenCalledTimes(2);
    } finally {
      stop();
    }
  });
});
