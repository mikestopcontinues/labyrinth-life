import { describe, expect, it } from 'vitest';
import type {
  SoloConfigEntry,
  SoloParetoFrontierResult,
  SoloTierEval,
  SoloWavePoint,
} from './solo';
import {
  buildSoloConvergenceChartOption,
  buildSoloParetoChartOption,
  buildSoloSkillLadderChartOption,
  formatSoloPct,
  formatSoloPct1,
  formatSoloSigned1,
  formatSoloSigned2,
  formatSoloSignedPct1,
} from './soloCharts';

function makeTier(agentTier: string, winRate: number, avgProgressNorm = 0.72): SoloTierEval {
  return {
    agentTier,
    numGames: 100,
    winRate,
    avgTurns: 28,
    avgProgressNorm,
    zeroExitRate: 0.02,
    pureRotaryRate: 0.04,
    stallRotaryRate: 0.01,
    uniqueCoordRatio: 0.85,
    charmCmdPickRate: 0.3,
    charmCmdOfferRate: 0.4,
    sanctuaryUseRate: 0.25,
    clutchRate: 0.4,
    walkingDeadFrac: 0.05,
    avgQGap: 0.14,
    avgMaxNoProgress: 3.2,
    minPowerPickRate: 0.09,
    defeatReasons: {},
    powerOffered: [],
    powerPicked: [],
    modeMetrics: {},
  };
}

function makeConfig(configId: string, tiers: readonly SoloTierEval[]): SoloConfigEntry {
  return {
    configId,
    archetype: 'usurpers-wake',
    label: `uw/${configId}`,
    isControl: false,
    commonAxes: [],
    score: {
      total: 84.5,
      sk: 85,
      dr: 82,
      tn: 84,
      ae: 86,
      sf: 83,
      mn: 88,
      passPhase0: true,
      notes: '',
    },
    tiers: [...tiers],
  };
}

function makeWavePoint(overrides: Partial<SoloWavePoint> = {}): SoloWavePoint {
  return {
    waveKey: 'wave3',
    waveLabel: 'W3',
    evalFamily: 'neural',
    gamesPerTier: 200,
    configCount: 12,
    bestConfigLabel: 'uw/variant-a',
    bestTotal: 82.34,
    bestBgg: 7.82,
    sk: 84.1,
    dr: 80.2,
    tn: 81.5,
    ae: 85.0,
    sf: 79.4,
    mn: 86.7,
    primaryWinRate: 0.48,
    victoryLapFrac: 0.06,
    ...overrides,
  };
}

describe('soloCharts', () => {
  it('formats percentages and signed deltas consistently', () => {
    expect(formatSoloPct(0.426)).toBe('43%');
    expect(formatSoloPct1(0.426)).toBe('42.6%');
    expect(formatSoloSigned1(1.24)).toBe('+1.2');
    expect(formatSoloSigned1(-1.24)).toBe('−1.2');
    expect(formatSoloSigned2(0.056)).toBe('+0.06');
    expect(formatSoloSigned2(-0.056)).toBe('−0.06');
    expect(formatSoloSignedPct1(0.1234)).toBe('+12.3%');
    expect(formatSoloSignedPct1(-0.0456)).toBe('−4.6%');
  });

  it('builds Pareto chart options for empty, single-point winRate, and multi-point BGG with controls', () => {
    const emptyPareto: SoloParetoFrontierResult = {
      yMode: 'winRate',
      yLabel: 'Win%',
      points: [],
      frontierLine: [],
    };
    const emptyOpt = buildSoloParetoChartOption(emptyPareto, '');
    const emptySeries = emptyOpt['series'] as Array<{ name: string; data: unknown[] }>;
    expect(emptySeries.map((s) => s.name)).toEqual(['Pareto', 'Dominated']);
    const emptyYAxis = emptyOpt['yAxis'] as { axisLabel: { formatter: (v: number) => string } };
    expect(emptyYAxis.axisLabel.formatter(50)).toBe('50%');

    const singlePareto: SoloParetoFrontierResult = {
      yMode: 'winRate',
      yLabel: 'Win%',
      points: [
        {
          configId: 'c1',
          label: 'uw/v1',
          shortLabel: 'v1',
          x: 78.5,
          y: 44.2,
          isControl: false,
          isPareto: true,
          isFinalist: true,
        },
      ],
      frontierLine: [
        {
          configId: 'c1',
          label: 'uw/v1',
          shortLabel: 'v1',
          x: 78.5,
          y: 44.2,
          isControl: false,
          isPareto: true,
          isFinalist: true,
        },
      ],
    };
    const singleOpt = buildSoloParetoChartOption(singlePareto, 'c1');
    const singleSeries = singleOpt['series'] as Array<{ name: string }>;
    // Frontier line requires >= 2 points
    expect(singleSeries.map((s) => s.name)).toEqual(['Pareto', 'Dominated']);

    const fullPareto: SoloParetoFrontierResult = {
      yMode: 'bgg',
      yLabel: 'SoloCQR v3 BGG',
      points: [
        {
          configId: 'p1',
          label: 'uw/p1',
          shortLabel: 'p1',
          x: 86.2,
          y: 7.91,
          isControl: false,
          isPareto: true,
          isFinalist: true,
        },
        {
          configId: 'p2',
          label: 'uw/p2',
          shortLabel: 'p2',
          x: 82.0,
          y: 8.05,
          isControl: false,
          isPareto: true,
          isFinalist: false,
        },
        {
          configId: 'dom',
          label: 'uw/dom',
          shortLabel: 'dom',
          x: 79.1,
          y: 7.65,
          isControl: false,
          isPareto: false,
          isFinalist: false,
        },
        {
          configId: 'ctrl',
          label: 'uw/ctrl',
          shortLabel: 'ctrl',
          x: 71.0,
          y: 7.22,
          isControl: true,
          isPareto: false,
          isFinalist: false,
        },
      ],
      frontierLine: [
        {
          configId: 'p2',
          label: 'uw/p2',
          shortLabel: 'p2',
          x: 82.0,
          y: 8.05,
          isControl: false,
          isPareto: true,
          isFinalist: false,
        },
        {
          configId: 'p1',
          label: 'uw/p1',
          shortLabel: 'p1',
          x: 86.2,
          y: 7.91,
          isControl: false,
          isPareto: true,
          isFinalist: true,
        },
      ],
    };
    const fullOpt = buildSoloParetoChartOption(fullPareto, 'p1');
    const fullSeries = fullOpt['series'] as Array<{
      name: string;
      data: unknown[];
      clip?: boolean;
    }>;
    expect(fullSeries.map((s) => s.name)).toEqual(['Frontier', 'Pareto', 'Dominated', 'Control']);
    expect(fullSeries.every((s) => s.clip === true)).toBe(true);

    // Per-mode scatter zooms onto the Pareto edge (82..86.2 x 7.91..8.05), clipping far control (71 / 7.22)
    const xAxis = fullOpt['xAxis'] as { min: number; max: number };
    const yAxis = fullOpt['yAxis'] as {
      min: number;
      max: number;
      axisLabel: { formatter: (v: number) => string };
    };
    expect(xAxis.min).toBeGreaterThan(75);
    expect(xAxis.min).toBeLessThanOrEqual(82);
    expect(xAxis.max).toBeGreaterThanOrEqual(86.2);
    expect(yAxis.min).toBeGreaterThan(7.7);
    expect(yAxis.min).toBeLessThanOrEqual(7.91);
    expect(yAxis.max).toBeGreaterThanOrEqual(8.05);
    expect(yAxis.axisLabel.formatter(7.9)).toBe('7.90');

    const tooltip = fullOpt['tooltip'] as { formatter: (raw: unknown) => string };
    expect(tooltip.formatter(null)).toBe('');
    expect(
      tooltip.formatter({
        data: { shortLabel: 'p1', value: [86.2, 7.91], isPareto: true, isControl: false },
      }),
    ).toContain('Pareto Frontier');
    expect(
      tooltip.formatter({
        data: { shortLabel: 'ctrl', value: [71.0, 7.22], isPareto: false, isControl: true },
      }),
    ).toContain('Control');
    expect(
      tooltip.formatter({
        data: { shortLabel: 'dom', value: [79.1, 7.65], isPareto: false, isControl: false },
      }),
    ).toContain('Dominated');
  });

  it('builds convergence chart options with single-axis fallback and dual-axis BGG series', () => {
    // Empty points
    const emptyConv = buildSoloConvergenceChartOption([], 'BGG v3');
    expect((emptyConv['yAxis'] as unknown[]).length).toBe(1);
    expect((emptyConv['series'] as Array<{ name: string }>).map((s) => s.name)).toEqual([
      'Best SoloScore',
      'Skill (SK)',
      'Meaningfulness (MN)',
    ]);

    // Single BGG point -> still single yAxis (< 2 BGG values)
    const singleConv = buildSoloConvergenceChartOption(
      [
        makeWavePoint({
          evalFamily: 'cpu',
          bestBgg: 7.65,
          primaryWinRate: null,
          victoryLapFrac: null,
        }),
      ],
      'BGG v2',
    );
    expect((singleConv['yAxis'] as unknown[]).length).toBe(1);
    const singleTooltip = singleConv['tooltip'] as { formatter: (raw: unknown) => string };
    expect(singleTooltip.formatter([{ dataIndex: 0 }])).toContain('(CPU,');
    expect(singleTooltip.formatter([{ dataIndex: 99 }])).toBe('');

    // Dual-axis BGG series (>= 2 non-null BGG points, plus one null gap & >= 12 labels font check)
    const manyPts: SoloWavePoint[] = Array.from({ length: 12 }, (_, idx) =>
      makeWavePoint({
        waveLabel: `W${idx + 1}`,
        bestTotal: 75 + idx,
        bestBgg: idx === 1 ? null : 7.5 + idx * 0.04,
      }),
    );
    const dualConv = buildSoloConvergenceChartOption(manyPts, 'BGG v3');
    const yAxes = dualConv['yAxis'] as Array<{ axisLabel: { formatter?: (v: number) => string } }>;
    expect(yAxes).toHaveLength(2);
    expect(yAxes[1]?.axisLabel.formatter?.(7.84)).toBe('7.8');
    expect((dualConv['series'] as Array<{ name: string }>).map((s) => s.name)).toEqual([
      'Best SoloScore',
      'Best BGG v3',
      'Skill (SK)',
      'Meaningfulness (MN)',
    ]);
    const dualTooltip = dualConv['tooltip'] as { formatter: (raw: unknown) => string };
    const html = dualTooltip.formatter([{ dataIndex: 0 }]);
    expect(html).toContain('Best BGG v3');
    expect(html).toContain('Primary Win:');
    expect(html).toContain('Victory Lap:');
  });

  it('builds skill ladder chart options for null config, imperfect tiers, control, and oracle ceiling', () => {
    const emptyLadder = buildSoloSkillLadderChartOption(null, null, null);
    expect((emptyLadder['series'] as Array<{ name: string }>).map((s) => s.name)).toEqual([
      'Win Rate',
      'Progress',
    ]);
    const yAxis = emptyLadder['yAxis'] as { axisLabel: { formatter: (v: number) => string } };
    expect(yAxis.axisLabel.formatter(75)).toBe('75%');

    const oracleTier = makeTier('az_orc', 0.92, 0.98);
    const sel = makeConfig('champion', [
      makeTier('rnd', 0.04, 0.25),
      makeTier('grd', 0.22, 0.55),
      makeTier('az', 0.58, 0.84),
      oracleTier,
    ]);
    const ctrl = makeConfig('control', [makeTier('rnd', 0.02, 0.2), makeTier('az', 0.35, 0.65)]);

    const fullLadder = buildSoloSkillLadderChartOption(sel, ctrl, oracleTier);
    const series = fullLadder['series'] as Array<{ name: string; data: unknown[] }>;
    expect(series.map((s) => s.name)).toEqual([
      'Win Rate',
      'Progress',
      'Control Win%',
      'AZ-Orc Ceiling',
    ]);
    // Oracle excluded from x-axis tiers; control missing 'grd' produces null gap
    expect(series[0]?.data).toEqual([4, 22, 58]);
    expect(series[2]?.data).toEqual([2, null, 35]);
    expect(series[3]?.data).toEqual([92, 92, 92]);

    // Oracle-only config falls back to displaying oracle tier directly
    const oracleOnly = makeConfig('orc-only', [oracleTier]);
    const oracleOnlyOpt = buildSoloSkillLadderChartOption(oracleOnly, null, oracleTier);
    expect((oracleOnlyOpt['xAxis'] as { data: string[] }).data).toEqual(['AZ-Orc']);
  });

  it('escapes HTML payloads in Pareto and convergence tooltip formatters', () => {
    const xss = '<img src=x onerror=alert(1)>';
    const paretoOpt = buildSoloParetoChartOption(
      {
        yMode: 'bgg',
        yLabel: `Label ${xss}`,
        points: [
          {
            configId: 'xss-1',
            label: `uw/${xss}`,
            shortLabel: xss,
            x: 80,
            y: 7.5,
            isControl: false,
            isPareto: true,
            isFinalist: false,
          },
        ],
        frontierLine: [],
      },
      'xss-1',
    );
    const paretoTooltip = paretoOpt['tooltip'] as { formatter: (raw: unknown) => string };
    const paretoHtml = paretoTooltip.formatter({
      data: { shortLabel: xss, value: [80, 7.5], isPareto: true, isControl: false },
    });
    expect(paretoHtml).not.toContain('<img');
    expect(paretoHtml).toContain('&lt;img src=x onerror=alert(1)&gt;');

    const convOpt = buildSoloConvergenceChartOption(
      [
        makeWavePoint({
          waveLabel: xss,
          bestConfigLabel: `uw/${xss}`,
          bestBgg: 7.75,
        }),
      ],
      xss,
    );
    const convTooltip = convOpt['tooltip'] as { formatter: (raw: unknown) => string };
    const convHtml = convTooltip.formatter([{ dataIndex: 0 }]);
    expect(convHtml).not.toContain('<img');
    expect(convHtml).toContain('&lt;img src=x onerror=alert(1)&gt;');
  });
});
