import { describe, expect, it } from 'vitest';
import type { SoloConfigEntry } from './solo';
import {
  buildAllModesSoloParetoOption,
  computeAllModesSoloPareto,
  formatSoloSwapValue,
  humanSoloSwapAxis,
  soloModeColor,
  summarizeBayesStatus,
} from './soloPareto';

function makeConfig(
  configId: string,
  archetype: string,
  total: number,
  soloBgg: number | null,
  isControl = false,
): SoloConfigEntry {
  return {
    configId,
    archetype,
    label: `${archetype}/${configId}`,
    isControl,
    commonAxes: [],
    score: {
      total,
      sk: 80,
      dr: 80,
      tn: 80,
      ae: 80,
      sf: 80,
      mn: 80,
      passPhase0: true,
      notes: '',
    },
    tiers: [
      {
        agentTier: 'az',
        numGames: 64,
        winRate: 0.45,
        avgTurns: 24,
        avgProgressNorm: 0.8,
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
    liveAudience:
      soloBgg === null
        ? null
        : {
            profileTier: 'az',
            soloBgg,
            soloBestPct: 30,
            soloRecPct: 50,
            soloNotRecPct: 20,
            puzzleTacticianBgg: soloBgg,
            briskLunchbreakBgg: soloBgg,
            automaSkepticBgg: soloBgg,
            bounceFlags: [],
            baseMpBgg: 7.4,
            combinedBoxBgg: 7.42,
            soloUpliftDelta: 0.02,
            recommended1POnBox: true,
          },
  };
}

describe('soloPareto domain helpers', () => {
  it('assigns CVD-safe distinct colors per mode with prototype-safe fallback', () => {
    const colors = [
      soloModeColor('shadow-hunt'),
      soloModeColor('usurpers-wake'),
      soloModeColor('the-other-you'),
      soloModeColor('patron-tour'),
    ];
    expect(new Set(colors).size).toBe(4);
    expect(soloModeColor('constructor')).toBe('#5c6970');
  });

  it('formats single-knob swap axis names and scalar values cleanly', () => {
    expect(humanSoloSwapAxis('common.clock.deck-as-clock.deck_size')).toBe('Deck Clock Size');
    expect(humanSoloSwapAxis('archetype.target_points')).toBe('Target Points');
    expect(humanSoloSwapAxis('archetype.custom_new_knob')).toBe('Custom New Knob');
    expect(humanSoloSwapAxis('constructor')).toBe('Constructor');

    expect(formatSoloSwapValue('true')).toBe('On');
    expect(formatSoloSwapValue('false')).toBe('Off');
    expect(formatSoloSwapValue('null')).toBe('None');
    expect(formatSoloSwapValue('30')).toBe('30');
    expect(formatSoloSwapValue('always-one-hex-toward')).toBe('always one hex toward');
  });

  it('computes cross-mode Pareto frontier excluding controls and unrated configs', () => {
    const pareto = computeAllModesSoloPareto([
      makeConfig('sh-1', 'shadow-hunt', 86.2, 7.21),
      makeConfig('uw-1', 'usurpers-wake', 82.0, 7.45),
      makeConfig('pt-dom', 'patron-tour', 79.0, 7.1),
      makeConfig('ctrl', 'shadow-hunt', 90.0, 7.8, true),
      makeConfig('unrated', 'the-other-you', 88.0, null),
    ]);

    expect(pareto.points.map((p) => p.configId)).toEqual(['sh-1', 'uw-1', 'pt-dom', 'ctrl']);
    expect(pareto.frontierLine.map((p) => p.configId)).toEqual(['uw-1', 'sh-1']);
    expect(pareto.hasControls).toBe(true);
    expect(pareto.modesPresent.map((m) => m.archetype)).toEqual([
      'shadow-hunt',
      'patron-tour',
      'usurpers-wake',
    ]);

    const opt = buildAllModesSoloParetoOption(pareto, 'sh-1');
    const series = opt['series'] as Array<{ name: string }>;
    expect(series.map((s) => s.name)).toContain('Cross-Mode Frontier');
    expect(series.map((s) => s.name)).toContain('Shadow Hunt');
    expect(series.map((s) => s.name)).toContain('Shadow Hunt (Control)');

    const tooltip = opt['tooltip'] as { formatter: (raw: unknown) => string };
    expect(tooltip.formatter(null)).toBe('');
    const html = tooltip.formatter({
      data: {
        modeLabel: 'Shadow Hunt',
        shortLabel: '<script>x</script>',
        value: [86.2, 7.21],
        winRatePct: 45,
        isPareto: true,
        isControl: false,
      },
    });
    expect(html).not.toContain('<script>');
    expect(html).toContain('&lt;script&gt;x&lt;/script&gt;');
    expect(html).toContain('Cross-Mode Pareto');
    expect(html).toContain('Win%: 45.0%');
  });

  it('summarizes solo-bayes-status.json entries in priority order with safe formatting', () => {
    const items = summarizeBayesStatus({
      state: 'running',
      iteration: 3,
      completedConfigs: 18,
      totalConfigs: 40,
      bestSoloBgg: 7.4567,
      host: 'cosmo',
      isActive: true,
      nestedObj: { ignore: true },
      blankNote: '   ',
      nanVal: Number.NaN,
    });
    expect(items).toEqual([
      { label: 'State', value: 'running' },
      { label: 'Iteration', value: '3' },
      { label: 'Completed', value: '18' },
      { label: 'Target', value: '40' },
      { label: 'Leading 1P BGG', value: '7.46' },
      { label: 'Host', value: 'cosmo' },
      { label: 'Is Active', value: 'Yes' },
    ]);
  });
});
