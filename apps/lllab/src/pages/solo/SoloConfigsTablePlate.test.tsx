import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SoloConfigEntry } from '~/lib/domain/solo';
import { SoloConfigsTablePlate } from './SoloConfigsTablePlate';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof SoloConfigsTablePlate>) {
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

function makeConfig(configId: string, archetype: string, label: string): SoloConfigEntry {
  return {
    configId,
    archetype,
    label,
    isControl: false,
    commonAxes: [],
    score: {
      total: 84,
      sk: 84,
      dr: 84,
      tn: 84,
      ae: 84,
      sf: 84,
      mn: 84,
      passPhase0: true,
      notes: '',
    },
    tiers: [
      {
        agentTier: 'az',
        numGames: 64,
        winRate: 0.48,
        avgTurns: 20,
        avgProgressNorm: 0.82,
        zeroExitRate: 0,
        pureRotaryRate: 0.02,
        stallRotaryRate: 0,
        uniqueCoordRatio: 0.9,
        charmCmdPickRate: 0.3,
        charmCmdOfferRate: 0.4,
        sanctuaryUseRate: 0.2,
        clutchRate: 0.4,
        walkingDeadFrac: 0.02,
        avgQGap: 0.1,
        avgMaxNoProgress: 2,
        minPowerPickRate: 0.08,
        defeatReasons: {},
        powerOffered: [],
        powerPicked: [],
        modeMetrics: {},
      },
    ],
  };
}

describe('SoloConfigsTablePlate playtest link accuracy', () => {
  it('labels exact Wave 1, exact v7-in-bayes, and non-preset bayes fallback links truthfully', () => {
    const configs = [
      makeConfig('shadow-hunt-e174b6cf154cd1c3', 'shadow-hunt', 'bx/shadow-clean'),
      makeConfig('usurpers-wake-c776b361aa183094', 'usurpers-wake', 'v7-rival/anchor'),
      makeConfig('patron-tour-nonpreset-cell', 'patron-tour', 'bx/patron-exploratory'),
    ];
    const host = mount(() => (
      <SoloConfigsTablePlate
        mode="champions"
        distilled
        showPlayAction
        dataset="bayes"
        title="Archetype Champions"
        configs={configs}
        selectedConfigId="shadow-hunt-e174b6cf154cd1c3"
        hasControls={false}
        hasAblations={false}
        hasOracleTier={false}
        hasStallRotary={false}
        primaryTierColLabel="AZ%"
        oracleTierColLabel="Oracle"
        controlsByArchetype={new Map()}
        ablationByConfig={new Map()}
        audienceByVariant={{}}
        onSelectConfig={vi.fn()}
      />
    ));

    const links = [...host.querySelectorAll('tbody tr a')];
    expect(links).toHaveLength(3);

    expect(links[0]?.textContent?.trim()).toBe('Play Wave 1');
    expect(links[0]?.getAttribute('href')).toContain('mode=solo&solo=shadow-hunt-clean');
    expect(links[0]?.getAttribute('title')).toContain('exact Wave 1 solo preset');

    expect(links[1]?.textContent?.trim()).toBe('Play v7');
    expect(links[1]?.getAttribute('href')).toContain('mode=solo&solo=usurpers-wake');
    expect(links[1]?.getAttribute('title')).toContain('exact v7 solo preset');

    expect(links[2]?.textContent?.trim()).toBe('Play Wave 1 preset');
    expect(links[2]?.getAttribute('href')).toContain('mode=solo&solo=patron-tour-dual-lens');
    expect(links[2]?.getAttribute('title')).toContain('not a compiled Playtest preset');
  });
});
