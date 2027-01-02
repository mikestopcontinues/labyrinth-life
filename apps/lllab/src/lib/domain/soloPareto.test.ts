import { describe, expect, it } from 'vitest';
import {
  formatSoloDeckMode,
  isSoloBayesDataset,
  SoloDatasetPayloadSchema,
  type SoloConfigEntry,
} from './solo';
import * as v from 'valibot';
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

  it('formats single-knob swap axis names and scalar/enum values cleanly', () => {
    expect(humanSoloSwapAxis('common.clock')).toBe('Clock');
    expect(humanSoloSwapAxis('archetype.scoring')).toBe('Scoring');
    expect(humanSoloSwapAxis('archetype.target_points')).toBe('Target Points');
    expect(humanSoloSwapAxis('archetype.custom_new_knob')).toBe('Custom New Knob');
    expect(humanSoloSwapAxis('constructor')).toBe('Constructor');

    expect(formatSoloSwapValue('true')).toBe('On');
    expect(formatSoloSwapValue('false')).toBe('Off');
    expect(formatSoloSwapValue('null')).toBe('None');
    expect(formatSoloSwapValue('30')).toBe('30');
    expect(formatSoloSwapValue('always-one-hex-toward')).toBe('Hunter steps 1 toward');
    expect(formatSoloSwapValue('deck-as-clock(30)')).toBe('30-card deck');
    expect(formatSoloSwapValue('simple-coup(margin=6,target=10)')).toBe(
      'simple coup (margin=6, target=10)',
    );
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
    const yAxis = opt['yAxis'] as { min: number; max: number };
    expect(Number(((yAxis.min * 100) % 5).toFixed(4))).toBeCloseTo(0, 4);
    expect(Number(((yAxis.max * 100) % 5).toFixed(4))).toBeCloseTo(0, 4);
    const series = opt['series'] as Array<{ name: string; clip?: boolean }>;
    expect(series.map((s) => s.name)).toContain('Cross-Mode Frontier');
    expect(series.map((s) => s.name)).toContain('Shadow Hunt');
    expect(series.map((s) => s.name)).toContain('Shadow Hunt (Control)');
    expect(series.every((s) => s.clip === true)).toBe(true);

    // Far-dominated tail points must not drag the zoomed frontier viewport back out to 35 / 6.7
    const zoomedPareto = computeAllModesSoloPareto([
      makeConfig('sh-top', 'shadow-hunt', 90.9, 7.62),
      makeConfig('pt-top', 'patron-tour', 88.8, 7.6),
      makeConfig('uw-top', 'usurpers-wake', 86.7, 7.58),
      makeConfig('toy-top', 'the-other-you', 83.2, 7.49),
      makeConfig('bad-tail', 'usurpers-wake', 36.0, 6.78),
    ]);
    const zoomedOpt = buildAllModesSoloParetoOption(zoomedPareto, 'sh-top');
    const zx = zoomedOpt['xAxis'] as { min: number; max: number };
    const zy = zoomedOpt['yAxis'] as { min: number; max: number };
    expect(zx.min).toBeGreaterThanOrEqual(78);
    expect(zx.min).toBeLessThanOrEqual(83.2);
    expect(zx.max).toBeGreaterThanOrEqual(90.9);
    expect(zy.min).toBeGreaterThanOrEqual(7.3);
    expect(zy.min).toBeLessThanOrEqual(7.49);
    expect(zy.max).toBeGreaterThanOrEqual(7.62);

    // Even a genuinely separated 4th mode stays visible while far-dominated tails stay clipped
    const separatedPareto = computeAllModesSoloPareto([
      makeConfig('sh-top', 'shadow-hunt', 90.0, 7.8),
      makeConfig('pt-top', 'patron-tour', 89.0, 7.75),
      makeConfig('uw-top', 'usurpers-wake', 88.0, 7.7),
      makeConfig('toy-top', 'the-other-you', 75.0, 7.3),
      makeConfig('bad-tail', 'the-other-you', 36.0, 6.6),
    ]);
    const sepOpt = buildAllModesSoloParetoOption(separatedPareto, 'sh-top');
    const sx = sepOpt['xAxis'] as { min: number; max: number };
    const sy = sepOpt['yAxis'] as { min: number; max: number };
    expect(sx.min).toBeLessThanOrEqual(75.0);
    expect(sx.min).toBeGreaterThan(55.0);
    expect(sy.min).toBeLessThanOrEqual(7.3);
    expect(sy.min).toBeGreaterThan(6.9);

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

  it('summarizes typed BayesStatusSnapshot entries into KPI tiles', () => {
    const items = summarizeBayesStatus({
      runId: 'bayes-r1',
      state: 'running',
      engineMode: 'neural',
      host: 'cosmo',
      iteration: 3,
      totalCoherentCells: 120,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [
        {
          modeId: 'shadow-hunt',
          totalCells: 60,
          screened: 12,
          promoted: 3,
          calibrationPairs: 3,
          scoreDeltaMean: 1.1,
          scoreDeltaSd: 0.4,
          appealDeltaMean: 0.04,
          appealDeltaSd: 0.02,
        },
        {
          modeId: 'patron-tour',
          totalCells: 60,
          screened: 6,
          promoted: 1,
          calibrationPairs: 1,
          scoreDeltaMean: 0.5,
          scoreDeltaSd: 0.3,
          appealDeltaMean: 0.02,
          appealDeltaSd: 0.01,
        },
      ],
      paretoHypervolume: 14.25,
      paretoFrontier: [
        {
          modeId: 'shadow-hunt',
          cellKey: 'k1',
          label: 'sh/top',
          fidelity: 'high',
          score: 86.2,
          appeal: 7.58,
        },
      ],
      portfolio: null,
    });
    expect(items).toEqual([
      { label: 'Iteration', value: '3', note: 'Running · neural' },
      { label: 'Screened', value: '18 / 120', note: '15% explored' },
      { label: 'Promoted (High)', value: '4', note: '2 modes' },
      { label: 'Calibration Pairs', value: '4' },
      { label: 'Pareto Frontier', value: '1', note: 'HV 14.25' },
      { label: 'Leading 1P BGG', value: '7.58', note: 'Shadow Hunt' },
      { label: 'Host / Mode', value: 'cosmo', note: 'neural' },
    ]);

    const withPortfolio = summarizeBayesStatus({
      runId: 'bayes-r2',
      iteration: 5,
      totalCoherentCells: 0,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 8.5,
      paretoFrontier: [],
      portfolio: {
        baseMpBgg: 7.4,
        soloVoterShare: 0.22,
        pairRulesOverheadBgg: 0.06,
        candidatesEvaluated: 4,
        bestSingleCombinedBoxBgg: 7.46,
        bestSingleUpliftDelta: 0.06,
        bestSingle: {
          configId: 'cfg-1',
          archetype: 'patron-tour',
          audience: {
            modeId: 'pt/best',
            soloBgg: 7.64,
            soloBestPct: 50,
            soloRecPct: 40,
            soloNotRecPct: 10,
            puzzleTacticianBgg: 7.6,
            briskLunchbreakBgg: 7.8,
            automaSkepticBgg: 7.4,
            bounceFlags: [],
          },
        },
        bestPair: null,
      },
    });
    expect(withPortfolio.find((i) => i.label === 'Leading 1P BGG')).toEqual({
      label: 'Leading 1P BGG',
      value: '7.64',
      note: 'The Grand Tour',
    });

    const cappedIdle = summarizeBayesStatus({
      runId: 'bayes-cap',
      state: 'idle',
      engineMode: 'neural',
      host: 'cosmo',
      iteration: 9,
      totalCoherentCells: 43_200,
      activeGridSize: 24,
      maxCellGames: 1536,
      deepenedCells: 8,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 9.0,
      paretoFrontier: [],
      portfolio: null,
    });
    expect(cappedIdle[0]?.note).toBe('Idle — 24/24 active cells at 1,536g cap · neural');

    const uncappedIdle = summarizeBayesStatus({
      runId: 'bayes-uncap',
      state: 'idle',
      engineMode: 'neural',
      host: 'cosmo',
      iteration: 10,
      totalCoherentCells: 43_200,
      activeGridSize: 24,
      maxCellGames: 0,
      deepenedCells: 12,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 9.5,
      paretoFrontier: [],
      portfolio: null,
    });
    expect(uncappedIdle[0]?.note).toBe('Idle — 12 cells deepened (uncapped) · neural');
  });

  it('parses bayes-wave65, bayes-wave6, and legacy bayes status schemas and formats deckMode labels', () => {
    expect(isSoloBayesDataset('bayes-wave65')).toBe(true);
    expect(isSoloBayesDataset('bayes-wave6')).toBe(true);
    expect(isSoloBayesDataset('bayes')).toBe(true);
    expect(isSoloBayesDataset('v7')).toBe(false);
    expect(isSoloBayesDataset(undefined)).toBe(false);

    expect(formatSoloDeckMode('per-seed')).toBe('Per-Seed');
    expect(formatSoloDeckMode('canonical')).toBe('Canonical');
    expect(formatSoloDeckMode('  custom  ')).toBe('custom');
    expect(formatSoloDeckMode('   ')).toBeNull();
    expect(formatSoloDeckMode(null)).toBeNull();
    expect(formatSoloDeckMode(undefined)).toBeNull();

    const basePayload = {
      ready: true,
      dataset: 'bayes-wave6',
      availableDatasets: ['bayes-wave6', 'bayes'],
      datasetLabels: {},
      sourceFile: 'solo-bayes-wave6.sqlite',
      updatedAt: null,
      run: null,
      configs: [],
      ablations: [],
      audienceStudyLabel: null,
      audienceByArchetype: {},
      audienceByVariant: {},
      audienceCalibration: null,
      convergenceByArchetype: {},
      rulesReport: null,
    };
    const baseStatus = {
      runId: 'w6-1',
      iteration: 2,
      totalCoherentCells: 120,
      baseMpBgg: 7.4,
      soloVoterShare: 0.22,
      modes: [],
      paretoHypervolume: 10.5,
      paretoFrontier: [],
      portfolio: null,
    };

    const withDeckMode = v.safeParse(SoloDatasetPayloadSchema, {
      ...basePayload,
      bayesStatus: { ...baseStatus, deckMode: 'per-seed' },
    });
    expect(withDeckMode.success).toBe(true);
    if (withDeckMode.success) expect(withDeckMode.output.bayesStatus?.deckMode).toBe('per-seed');

    const legacyWithoutDeckMode = v.safeParse(SoloDatasetPayloadSchema, {
      ...basePayload,
      dataset: 'bayes',
      sourceFile: 'solo-bayes.sqlite',
      bayesStatus: baseStatus,
    });
    expect(legacyWithoutDeckMode.success).toBe(true);
    if (legacyWithoutDeckMode.success) {
      expect(legacyWithoutDeckMode.output.bayesStatus?.deckMode).toBeUndefined();
    }
  });
});
