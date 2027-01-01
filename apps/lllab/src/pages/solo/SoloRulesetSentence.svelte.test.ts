import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SoloTunerOption, SoloTunerResponse } from '~/lib/domain/soloTunerSchemas';
import SoloRulesetSentence from './SoloRulesetSentence.svelte';

const cleanups: (() => void)[] = [];

function mountHost(): HTMLDivElement {
  const host = document.createElement('div');
  document.body.append(host);
  return host;
}

afterEach(() => {
  while (cleanups.length > 0) cleanups.pop()?.();
});

function makeTunerResponse(surrogate = false, coherent = true): SoloTunerResponse {
  return {
    supported: true,
    coherent,
    dataset: 'bayes-wave6',
    modeId: 'shadow-hunt',
    modeLabel: 'Shadow Hunt',
    forbiddenReason: coherent
      ? undefined
      : 'Incompatible combination: Patron motion (Rotate 60°) cannot be paired with Diva selfie (Diva selfie).',
    baseMpBgg: 7.4,
    baseMpBggSource: 'mp-snapshot',
    soloVoterShare: 0.22,
    measuredCellCount: 3,
    selected: coherent
      ? {
          cellKey: 'shadow-hunt:deck_size=28',
          source: surrogate ? 'surrogate' : 'measured',
          fidelity: surrogate ? 'surrogate' : 'high',
          configId: surrogate ? null : 'sh-hi-1',
          label: surrogate ? 'est/shadow-hunt:deck_size=24' : 'bx/sh-hi-1',
          activeInSweep: !surrogate,
          soloScore: surrogate ? 83.4 : 86.0,
          soloScoreSd: surrogate ? 4.2 : 2.1,
          soloBgg: surrogate ? 7.48 : 7.62,
          soloBggSd: surrogate ? 0.14 : 0.04,
          combinedBoxBgg: surrogate ? 7.42 : 7.45,
          sharedBoxUplift: surrogate ? 0.02 : 0.05,
          winRate: surrogate ? null : 0.48,
          avgTurns: surrogate ? null : 22,
          gamesTested: surrogate ? 0 : 64,
          passPhase0: surrogate ? null : true,
          pillars: surrogate ? null : { sk: 86, dr: 84, tn: 85, ae: 85, sf: 84, mn: 82 },
        }
      : undefined,
    baseline: {
      cellKey: 'shadow-hunt:deck_size=26',
      source: 'measured',
      fidelity: 'screen',
      configId: 'sh-sc-1',
      label: 'bx/sh-sc-1',
      activeInSweep: true,
      soloScore: 81.0,
      soloScoreSd: 5.0,
      soloBgg: 7.38,
      soloBggSd: 0.11,
      combinedBoxBgg: 7.4,
      sharedBoxUplift: 0.0,
      winRate: 0.42,
      avgTurns: 20,
      gamesTested: 32,
      passPhase0: true,
      pillars: { sk: 81, dr: 80, tn: 82, ae: 81, sf: 0, mn: 0 },
    },
    deltas: coherent
      ? {
          soloScore: surrogate ? 2.4 : 5.0,
          soloBgg: surrogate ? 0.1 : 0.24,
          sharedBoxUplift: surrogate ? 0.02 : 0.05,
          combinedBoxBgg: surrogate ? 0.02 : 0.05,
          winRate: surrogate ? null : 0.06,
        }
      : null,
    axes: [
      {
        name: 'deck_size',
        label: 'Deck clock size',
        group: 'Shared',
        description: 'Draw deck size.',
        currentValue: '28',
        options: [
          {
            value: '28',
            label: '28 cards',
            hint: 'Balanced',
            isCurrent: true,
            coherent: true,
            cellKey: 'shadow-hunt:deck_size=28',
            source: 'measured',
            fidelity: 'high',
            configId: 'sh-hi-1',
            activeInSweep: true,
            soloScore: 86.0,
            soloScoreSd: 2.1,
            soloBgg: 7.62,
            soloBggSd: 0.04,
            deltaSoloScore: 0,
            deltaSoloBgg: 0,
          },
          {
            value: '24',
            label: '24 cards',
            hint: 'Tight',
            isCurrent: false,
            coherent: true,
            cellKey: 'shadow-hunt:deck_size=24',
            source: 'surrogate',
            fidelity: 'surrogate',
            configId: null,
            activeInSweep: false,
            soloScore: 83.4,
            soloScoreSd: 4.2,
            soloBgg: 7.48,
            soloBggSd: 0.14,
            deltaSoloScore: -2.6,
            deltaSoloBgg: -0.14,
          },
        ],
      },
    ],
    jumpTargets: {
      bestScore: {
        modeId: 'shadow-hunt',
        cellKey: 'shadow-hunt:deck_size=28',
        configId: 'sh-hi-1',
        label: 'bx/sh-hi-1',
        soloScore: 86.0,
        soloBgg: 7.62,
        fidelity: 'high',
      },
      bestAppeal: null,
      bestTradeoff: null,
    },
    spaceMeta: {
      sharedAxes: ['deck_size'],
      totalCoherentCells: 18288,
      modes: [
        {
          modeId: 'shadow-hunt',
          label: 'Shadow Hunt',
          shortDescription: 'Evade Hunter.',
          totalCoherentCells: 3600,
          axes: [],
          forbiddenPairs: [],
          interactions: [],
        },
        {
          modeId: 'patron-tour',
          label: 'The Grand Tour',
          shortDescription: 'Photo tour.',
          totalCoherentCells: 5040,
          axes: [],
          forbiddenPairs: [],
          interactions: [],
        },
      ],
    },
  };
}

describe('SoloRulesetSentence live outcome strip and popover tweaking', () => {
  it('renders measured and surrogate live outcomes, off-grid badges, and invokes selection callbacks', async () => {
    const onSelectOption = vi.fn<(axisName: string, opt: SoloTunerOption) => void>();
    const host = mountHost();
    const app = mount(SoloRulesetSentence, {
      target: host,
      props: {
        tuner: makeTunerResponse(true, true),
        metric: 'soloScore',
        isPinnedBaseline: false,
        hasBaseline: true,
        canGoBack: false,
        onSelectMode: vi.fn(),
        onSelectOption,
        onTogglePin: vi.fn(),
        onBack: vi.fn(),
        onJumpTarget: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.textContent).toContain('83.4');
    expect(host.textContent).toContain('±4.2');
    expect(host.textContent).toContain('Surrogate estimate · 0g');
    expect(host.textContent).toContain('Paused in sweep');
    expect(host.textContent).toContain('vs baseline');

    const trigger = host.querySelector<HTMLButtonElement>('button[aria-label^="Deck clock size:"]');
    expect(trigger).toBeTruthy();
    trigger!.click();
    flushSync();

    await vi.waitFor(() => {
      const btn = [...document.body.querySelectorAll('button')].find((b) =>
        b.textContent?.includes('24 cards'),
      );
      expect(btn).toBeTruthy();
    });
    const opt24Btn = [...document.body.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('24 cards'),
    )!;
    opt24Btn.click();
    flushSync();
    expect(onSelectOption).toHaveBeenCalledTimes(1);
    expect(onSelectOption.mock.calls[0]?.[0]).toBe('deck_size');
    expect(onSelectOption.mock.calls[0]?.[1]).toMatchObject({ value: '24' });
  });

  it('surfaces forbidden-pair incompatibility alerts clearly', () => {
    const host = mountHost();
    const app = mount(SoloRulesetSentence, {
      target: host,
      props: {
        tuner: makeTunerResponse(false, false),
        metric: 'soloScore',
        isPinnedBaseline: false,
        hasBaseline: false,
        canGoBack: false,
        onSelectMode: vi.fn(),
        onSelectOption: vi.fn(),
        onTogglePin: vi.fn(),
        onBack: vi.fn(),
        onJumpTarget: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    expect(host.querySelector('[role="alert"]')?.textContent).toContain('Incompatible combination');
  });
});
