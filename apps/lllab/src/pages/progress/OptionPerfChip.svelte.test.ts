import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  MultiOptionPerfMap,
  OptionFamilyPerf,
  OptionPerfEntry,
} from '~/lib/domain/optionPerfSchemas';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  resolveTargetRange,
} from '~/lib/domain/sweep';
import OptionPerfChip from './OptionPerfChip.svelte';
import SweepGridEditorPlate from './SweepGridEditorPlate.svelte';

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

function mkEntry(overrides: Partial<OptionPerfEntry> = {}): OptionPerfEntry {
  return {
    value: 'hijack3',
    meanScore: 82.4,
    deltaVsMean: 0.8,
    deltaVsLeader: 0.0,
    deltaSe: 0.05,
    pBest: 0.99,
    confidence: 'high',
    measuredCount: 1500,
    highFidelityCount: 220,
    bestObserved: 88.3,
    ...overrides,
  };
}

function mkFamily(options: Record<string, OptionPerfEntry>): OptionFamilyPerf {
  return {
    axis: 'command',
    metricLabel: 'Combined',
    leaderValue: 'hijack3',
    spread: 1.6,
    totalMeasured: 4500,
    options,
  };
}

describe('OptionPerfChip', () => {
  it('renders monochrome delta ±SE text without decorative bars or polarity color tags', () => {
    const pos = mkEntry();
    const neg = mkEntry({
      value: 'canon5',
      deltaVsMean: -0.8,
      deltaVsLeader: -1.6,
      deltaSe: 0.42,
      confidence: 'moderate',
    });
    const low = mkEntry({ value: 'canon3', deltaVsMean: 0.4, deltaSe: 1.4, confidence: 'low' });
    const untested = mkEntry({
      value: 'none',
      meanScore: null,
      deltaVsMean: null,
      deltaVsLeader: null,
      deltaSe: null,
      pBest: null,
      confidence: 'untested',
      measuredCount: 0,
      highFidelityCount: 0,
      bestObserved: null,
    });
    const family = mkFamily({ hijack3: pos, canon5: neg, canon3: low, none: untested });

    for (const [entry, expectedDelta, expectedSe] of [
      [pos, '+0.8', '±0.05'],
      [neg, '−0.8', '±0.4'],
      [low, '+0.4', '±1.4'],
      [untested, '—', null],
    ] as const) {
      const host = mountHost();
      const app = mount(OptionPerfChip, { target: host, props: { entry, family } });
      cleanups.push(() => {
        void unmount(app);
        host.remove();
      });
      flushSync();

      const chip = host.querySelector('[data-confidence]');
      expect(chip?.getAttribute('data-confidence')).toBe(entry.confidence);
      expect(chip?.getAttribute('data-tone')).toBeNull();
      expect(chip?.querySelector('svg')).toBeNull();
      expect(chip?.textContent).toContain(expectedDelta);
      if (expectedSe) {
        expect(chip?.textContent).toContain(expectedSe);
      } else {
        expect(chip?.textContent).not.toContain('±');
      }
      expect(chip?.getAttribute('title')).toBeTruthy();
    }
  });
});

describe('SweepGridEditorPlate option performance', () => {
  it('renders family spread and per-option performance chips on Multi Progress tiles', () => {
    const draft = structuredClone(DEFAULT_SWEEP_CONFIG);
    const stats = computeSweepStats(draft);
    const targetRange = resolveTargetRange(draft);
    const boardWeights = computeBoardWeightSplit(draft.axes.board, draft.sampler.openWeight);
    const optionPerformance: MultiOptionPerfMap = {
      command: mkFamily({
        hijack3: mkEntry({ value: 'hijack3', deltaVsMean: 0.8 }),
        canon3: mkEntry({ value: 'canon3', deltaVsMean: -0.2, deltaVsLeader: -1.0 }),
        canon5: mkEntry({ value: 'canon5', deltaVsMean: -0.6, deltaVsLeader: -1.4 }),
      }),
    };

    const host = mountHost();
    const app = mount(SweepGridEditorPlate, {
      target: host,
      props: {
        draft,
        stats,
        targetRange,
        boardWeights,
        optionPerformance,
        onToggleAxisOption: vi.fn(),
        onUpdateTargetRange: vi.fn(),
        onUpdateSampler: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.textContent).toContain('± pts vs family avg');
    expect(host.textContent).toContain('Δ 1.6');
    expect(host.querySelectorAll('[data-confidence]')).toHaveLength(3);
    expect(host.textContent).toContain('+0.8');
    expect(host.textContent).toContain('−0.6');
  });
});
