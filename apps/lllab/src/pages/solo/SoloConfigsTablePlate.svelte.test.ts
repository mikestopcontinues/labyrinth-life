import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SoloConfigEntry } from '~/lib/domain/solo';
import SoloConfigsTablePlate from './SoloConfigsTablePlate.svelte';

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
      makeConfig('shadow-hunt-f8cd55a158d18e8e', 'shadow-hunt', 'bx/shadow-clean'),
      makeConfig('usurpers-wake-c776b361aa183094', 'usurpers-wake', 'v7-rival/anchor'),
      makeConfig('patron-tour-nonpreset-cell', 'patron-tour', 'bx/patron-exploratory'),
    ];
    const host = mountHost();
    const app = mount(SoloConfigsTablePlate, {
      target: host,
      props: {
        mode: 'champions',
        distilled: true,
        showPlayAction: true,
        dataset: 'bayes',
        title: 'Archetype Champions',
        configs,
        selectedConfigId: 'shadow-hunt-f8cd55a158d18e8e',
        hasControls: false,
        hasAblations: false,
        hasOracleTier: false,
        hasStallRotary: false,
        primaryTierColLabel: 'AZ%',
        oracleTierColLabel: 'Oracle',
        controlsByArchetype: new Map(),
        ablationByConfig: new Map(),
        audienceByVariant: {},
        onSelectConfig: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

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

  it('humanizes bx/ ruleset labels and uses live 1P BGG instead of stale archetype overlay on bayes', () => {
    const bayesChamp: SoloConfigEntry = {
      ...makeConfig(
        'shadow-hunt-bayes-1',
        'shadow-hunt',
        'bx/shadow-hunt:target_points=9|scoring=goal-only|deck_size=deck-as-clock(26)|torches=3|hunter_motion=distance-scaled(cap=3)',
      ),
      liveAudience: {
        profileTier: 'az',
        soloBgg: 7.69,
        soloBestPct: 62,
        soloRecPct: 30,
        soloNotRecPct: 8,
        puzzleTacticianBgg: 8.0,
        briskLunchbreakBgg: 7.6,
        automaSkepticBgg: 6.9,
        bounceFlags: [],
        baseMpBgg: 7.4,
        combinedBoxBgg: 7.46,
        soloUpliftDelta: 0.06,
        recommended1POnBox: true,
      },
    };
    const host = mountHost();
    const app = mount(SoloConfigsTablePlate, {
      target: host,
      props: {
        mode: 'champions',
        distilled: true,
        showPlayAction: true,
        dataset: 'bayes',
        title: 'Archetype Champions',
        configs: [bayesChamp],
        selectedConfigId: 'shadow-hunt-bayes-1',
        hasControls: false,
        hasAudienceOverlay: true,
        audienceStudyLabel: 'Stale v7 CQR',
        hasAblations: false,
        hasOracleTier: false,
        hasStallRotary: false,
        primaryTierColLabel: 'AZ%',
        oracleTierColLabel: 'Oracle',
        controlsByArchetype: new Map(),
        ablationByConfig: new Map(),
        audienceByVariant: {},
        audienceByArchetype: {
          'shadow-hunt': {
            archetype: 'shadow-hunt',
            variantId: 'v7-old',
            unifiedSoloBgg: 7.92,
            quantSoloCqrBgg: 7.9,
            quantCqr80: null,
            unified1PApprovalPct: 99,
            topChoiceSharePct: 50,
            byCohort: {},
          },
        },
        onSelectConfig: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const rulesetCell = host.querySelector('tbody tr td:nth-child(2)');
    expect(rulesetCell?.textContent).not.toContain('bx/shadow-hunt:');
    expect(rulesetCell?.textContent).toContain('Target 9');
    expect(rulesetCell?.textContent).toContain('26-card deck');
    expect(rulesetCell?.textContent).toContain('3 torches');
    expect(rulesetCell?.getAttribute('title')).toContain('bx/shadow-hunt:target_points=9');
    expect(host.textContent).toContain('7.69');
    expect(host.textContent).toContain('92%');
    expect(host.textContent).not.toContain('7.92');
    expect(host.textContent).not.toContain('99%');
  });

  it('applies identical live-BGG and wave1 fallback rules on bayes-wave6', () => {
    const w6Champ: SoloConfigEntry = {
      ...makeConfig('shadow-hunt-w6-cell', 'shadow-hunt', 'bx/shadow-hunt:target_points=9'),
      liveAudience: {
        profileTier: 'az',
        soloBgg: 7.55,
        soloBestPct: 58,
        soloRecPct: 31,
        soloNotRecPct: 11,
        puzzleTacticianBgg: 7.8,
        briskLunchbreakBgg: 7.5,
        automaSkepticBgg: 6.8,
        bounceFlags: [],
        baseMpBgg: 7.4,
        combinedBoxBgg: 7.44,
        soloUpliftDelta: 0.04,
        recommended1POnBox: true,
      },
    };
    const host = mountHost();
    const app = mount(SoloConfigsTablePlate, {
      target: host,
      props: {
        mode: 'champions',
        distilled: true,
        showPlayAction: true,
        dataset: 'bayes-wave6',
        title: 'Archetype Champions',
        configs: [w6Champ],
        selectedConfigId: 'shadow-hunt-w6-cell',
        hasControls: false,
        hasAudienceOverlay: true,
        audienceStudyLabel: 'Stale v7 CQR',
        hasAblations: false,
        hasOracleTier: false,
        hasStallRotary: false,
        primaryTierColLabel: 'AZ%',
        oracleTierColLabel: 'Oracle',
        controlsByArchetype: new Map(),
        ablationByConfig: new Map(),
        audienceByVariant: {},
        audienceByArchetype: {
          'shadow-hunt': {
            archetype: 'shadow-hunt',
            variantId: 'v7-old',
            unifiedSoloBgg: 7.99,
            quantSoloCqrBgg: 7.9,
            quantCqr80: null,
            unified1PApprovalPct: 98,
            topChoiceSharePct: 50,
            byCohort: {},
          },
        },
        onSelectConfig: vi.fn(),
      },
    });
    cleanups.push(() => {
      void unmount(app);
      host.remove();
    });
    flushSync();

    const link = host.querySelector('tbody tr a');
    expect(link?.textContent?.trim()).toBe('Play Wave 1 preset');
    expect(host.textContent).toContain('7.55');
    expect(host.textContent).toContain('89%');
    expect(host.textContent).not.toContain('7.99');
    expect(host.textContent).not.toContain('98%');
  });
});
