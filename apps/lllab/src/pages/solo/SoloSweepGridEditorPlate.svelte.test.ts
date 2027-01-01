import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SoloOptionPerfMap } from '~/lib/domain/optionPerfSchemas';
import {
  computeSoloSweepStats,
  type SoloSweepConfig,
  type SoloWave6SpaceMeta,
} from '~/lib/domain/soloTunerSchemas';
import SoloSweepGridEditorPlate from './SoloSweepGridEditorPlate.svelte';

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

const SPACE_META: SoloWave6SpaceMeta = {
  sharedAxes: ['deck_size'],
  totalCoherentCells: 4,
  modes: [
    {
      modeId: 'shadow-hunt',
      label: 'Shadow Hunt',
      shortDescription: 'Evade the stalking hunter while banking goals.',
      totalCoherentCells: 4,
      forbiddenPairs: [],
      interactions: [],
      axes: [
        {
          name: 'torches',
          label: 'Torches',
          group: 'mode',
          description: 'Number of strikes tolerated.',
          options: [
            { value: '2', label: '2 Torches', hint: 'Tight margin' },
            { value: '3', label: '3 Torches', hint: 'Balanced' },
          ],
        },
        {
          name: 'deck_size',
          label: 'Deck Size',
          group: 'shared',
          description: 'Cards in the solo clock deck.',
          options: [
            { value: '24', label: '24 Cards', hint: 'Brisk' },
            { value: '30', label: '30 Cards', hint: 'Standard' },
          ],
        },
      ],
    },
  ],
};

const DRAFT: SoloSweepConfig = {
  schemaVersion: 1,
  updatedAt: '2027-01-01T00:00:00Z',
  updatedBy: 'test',
  enabledModes: ['shadow-hunt'],
  modes: { 'shadow-hunt': { torches: ['2', '3'], deck_size: ['24', '30'] } },
  sampler: { screenBudget: 12, promoteBudget: 4, minPerModeScreen: 2, frontierAlpha: 0.55 },
};

describe('SoloSweepGridEditorPlate option performance', () => {
  it('renders solo option delta chips, confidence meters, and family spread', () => {
    const stats = computeSoloSweepStats(DRAFT, SPACE_META);
    const optionPerformance: SoloOptionPerfMap = {
      'shadow-hunt': {
        torches: {
          axis: 'torches',
          metricLabel: 'Solo Score',
          leaderValue: '3',
          spread: 3.4,
          totalMeasured: 180,
          options: {
            '3': {
              value: '3',
              meanScore: 81.2,
              deltaVsMean: 1.7,
              deltaVsLeader: 0.0,
              deltaSe: 0.42,
              pBest: 0.94,
              confidence: 'high',
              measuredCount: 92,
              highFidelityCount: 41,
              bestObserved: 85.6,
            },
            '2': {
              value: '2',
              meanScore: 77.8,
              deltaVsMean: -1.7,
              deltaVsLeader: -3.4,
              deltaSe: 0.45,
              pBest: 0.06,
              confidence: 'moderate',
              measuredCount: 88,
              highFidelityCount: 12,
              bestObserved: 81.4,
            },
          },
        },
      },
    };

    const host = mountHost();
    const app = mount(SoloSweepGridEditorPlate, {
      target: host,
      props: {
        draft: DRAFT,
        spaceMeta: SPACE_META,
        stats,
        optionPerformance,
        onToggleMode: vi.fn(),
        onToggleAxisOption: vi.fn(),
        onUpdateSampler: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.textContent).toContain('± pts vs family avg');
    expect(host.textContent).toContain('Δ 3.4');
    expect(host.querySelectorAll('[data-confidence]')).toHaveLength(2);
    expect(host.textContent).toContain('+1.7');
    expect(host.textContent).toContain('−1.7');
  });
});
