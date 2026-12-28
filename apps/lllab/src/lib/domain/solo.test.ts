import { describe, expect, it } from 'vitest';
import {
  computeSoloParetoFrontier,
  extractCommonSoloChips,
  formatSoloModeMetric,
  formatSoloVariantLabel,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanAblationKind,
  humanDefeatReason,
  humanModeMetricKey,
  humanSoloArchetype,
  humanSoloTier,
  isSoloOracleTier,
  mapAblationSummariesByConfig,
  mapControlsByArchetype,
  pickArchetypeChampions,
  sortSoloTiers,
  type SoloAudienceModeOverlay,
  type SoloConfigEntry,
  type SoloTierEval,
} from './solo';

function makeTier(agentTier: string, winRate: number): SoloTierEval {
  return {
    agentTier,
    numGames: 64,
    winRate,
    avgTurns: 27,
    avgProgressNorm: 0.78,
    zeroExitRate: 0.01,
    pureRotaryRate: 0.03,
    stallRotaryRate: 0.01,
    uniqueCoordRatio: 0.84,
    charmCmdPickRate: 0.28,
    charmCmdOfferRate: 0.42,
    sanctuaryUseRate: 0.22,
    clutchRate: 0.39,
    walkingDeadFrac: 0.04,
    avgQGap: 0.13,
    avgMaxNoProgress: 3.1,
    minPowerPickRate: 0.08,
    defeatReasons: {},
    powerOffered: [],
    powerPicked: [],
    modeMetrics: {},
  };
}

function makeConfig(overrides: Partial<SoloConfigEntry> = {}): SoloConfigEntry {
  return {
    configId: 'cfg-1',
    archetype: 'usurpers-wake',
    label: 'uw/variant-1',
    isControl: false,
    commonAxes: [],
    score: {
      total: 84.0,
      sk: 84,
      dr: 82,
      tn: 83,
      ae: 86,
      sf: 81,
      mn: 87,
      passPhase0: true,
      notes: '',
    },
    tiers: [makeTier('rnd', 0.04), makeTier('az', 0.52), makeTier('az_orc', 0.89)],
    ...overrides,
  };
}

function makeOverlay(bgg: number, finalist = false): SoloAudienceModeOverlay {
  return {
    archetype: 'usurpers-wake',
    variantId: 'v',
    unifiedSoloBgg: bgg,
    quantSoloCqrBgg: bgg,
    quantCqr80: null,
    unified1PApprovalPct: 80,
    topChoiceSharePct: 30,
    isFinalistUnified: finalist,
    byCohort: {},
  };
}

describe('solo domain helpers', () => {
  it('formats archetypes, tiers, variants, defeat reasons, mode metrics, and ablations', () => {
    expect(humanSoloArchetype('usurpers-wake')).toBe("Usurper's Wake");
    expect(humanSoloArchetype('new-custom-mode')).toBe('New Custom Mode');
    expect(humanSoloTier('az_orc')).toBe('AZ-Orc');
    expect(humanSoloTier('custom_tier')).toBe('custom_tier');
    expect(isSoloOracleTier('az_orc')).toBe(true);
    expect(isSoloOracleTier('orc128')).toBe(true);
    expect(isSoloOracleTier('orc384')).toBe(true);
    expect(isSoloOracleTier('az')).toBe(false);

    expect(formatSoloVariantLabel('uw/alpha-v3')).toBe('alpha-v3');
    expect(formatSoloVariantLabel('plain-label')).toBe('plain-label');

    expect(humanDefeatReason('DeckExhausted_loss')).toBe('Deck Exhausted loss');
    expect(humanModeMetricKey('victory_lap_frac')).toBe('Victory Lap');
    expect(humanModeMetricKey('custom_metric_rate')).toBe('Custom Metric Rate');
    expect(formatSoloModeMetric('identity_policy_jsd', 0.12345)).toBe('0.1235');
    expect(formatSoloModeMetric('avg_q_consequence', 0.1456)).toBe('0.146');
    expect(formatSoloModeMetric('live_finish_rate', 0.625)).toBe('62.5%');
    expect(formatSoloModeMetric('ended_by_coup', 0.25)).toBe('25.0%');
    expect(formatSoloModeMetric('dares_scored', 3.456)).toBe('3.46');

    expect(humanAblationKind('no-wake-collapse')).toBe('No Wake Collapse');
    expect(humanAblationKind('custom-ablation')).toBe('Custom Ablation');
  });

  it('sorts solo tiers and picks primary and oracle tiers accurately', () => {
    const sorted = sortSoloTiers([
      { agentTier: 'az_orc' },
      { agentTier: 'custom' },
      { agentTier: 'rnd' },
      { agentTier: 'pol' },
      { agentTier: 'az' },
    ]);
    expect(sorted.map((t) => t.agentTier)).toEqual(['rnd', 'pol', 'az', 'az_orc', 'custom']);

    expect(
      getPrimaryEvalTier([makeTier('rnd', 0.1), makeTier('az', 0.5), makeTier('az_orc', 0.9)])
        ?.agentTier,
    ).toBe('az');
    expect(getPrimaryEvalTier([makeTier('clb32', 0.3), makeTier('pol', 0.45)])?.agentTier).toBe(
      'pol',
    );
    expect(getPrimaryEvalTier([makeTier('exp128', 0.4)])?.agentTier).toBe('exp128');
    expect(getPrimaryEvalTier([makeTier('clb32', 0.3)])?.agentTier).toBe('clb32');
    expect(getPrimaryEvalTier([makeTier('orc384', 0.9)])?.agentTier).toBe('orc384');
    expect(getPrimaryEvalTier([])).toBeNull();

    expect(getOracleEvalTier([makeTier('orc128', 0.8), makeTier('az_orc', 0.9)])?.agentTier).toBe(
      'az_orc',
    );
    expect(getOracleEvalTier([makeTier('orc384', 0.85)])?.agentTier).toBe('orc384');
    expect(getOracleEvalTier([makeTier('az', 0.5)])).toBeNull();
  });

  it('summarizes ablations, maps controls per archetype, and selects archetype champions', () => {
    const abMap = mapAblationSummariesByConfig([
      {
        baseConfigId: 'c1',
        ablationConfigId: 'c1#a',
        ablationKind: 'no-wake-collapse',
        winRateDelta: -0.04,
        progressDelta: -0.02,
        policyJsd: 0.05,
        numSeeds: 64,
      },
      {
        baseConfigId: 'c1',
        ablationConfigId: 'c1#b',
        ablationKind: 'dead-charm-command-120',
        winRateDelta: 0.12,
        progressDelta: 0.05,
        policyJsd: 0.09,
        numSeeds: 64,
      },
    ]);
    const c1Ab = abMap.get('c1');
    expect(c1Ab?.primaryKind).toBe('dead-charm-command-120');
    expect(c1Ab?.primaryDelta).toBe(0.12);
    expect(c1Ab?.count).toBe(2);
    expect(c1Ab?.tooltip).toContain('+12.0%');
    expect(c1Ab?.tooltip).toContain('−4.0%');

    const configs = [
      makeConfig({
        configId: 'ctrl-ab',
        label: 'uw/ctrl#ablation',
        isControl: true,
        score: { ...makeConfig().score, total: 75 },
      }),
      makeConfig({
        configId: 'ctrl-base',
        label: 'uw/ctrl',
        isControl: true,
        score: { ...makeConfig().score, total: 70 },
      }),
      makeConfig({
        configId: 'ctrl-hi',
        label: 'uw/ctrl2',
        isControl: true,
        score: { ...makeConfig().score, total: 72 },
      }),
      makeConfig({ configId: 'champ-lo', score: { ...makeConfig().score, total: 82 } }),
      makeConfig({ configId: 'champ-hi', score: { ...makeConfig().score, total: 88 } }),
      makeConfig({
        configId: 'ctrl-only',
        archetype: 'the-ferryman',
        isControl: true,
        score: { ...makeConfig().score, total: 68 },
      }),
    ];

    const controls = mapControlsByArchetype(configs);
    // Prefers non-# baseline over # ablation, and highest total among baselines
    expect(controls.get('usurpers-wake')?.configId).toBe('ctrl-hi');

    const champions = pickArchetypeChampions(configs);
    expect(champions.map((c) => c.configId)).toEqual(['champ-hi', 'ctrl-only']);
  });

  it('extracts human-readable common solo chips across clock and option variants', () => {
    expect(extractCommonSoloChips(null)).toEqual([]);
    expect(extractCommonSoloChips({})).toEqual([]);
    expect(
      extractCommonSoloChips({
        common: {
          board: 'playmat-r3-pm9',
          turn_order: 'Choice',
          clock: { 'deck-as-clock': { deck_size: 40 } },
          defense_slot: 'sanctuary',
          erosion: 'wake-collapse',
          charm_command: 'mode-verb',
          luck_mode: 'top-deck-power',
          restless_labyrinth: true,
        },
      }),
    ).toEqual([
      'Play Mat · 9 loops',
      'Choice',
      '40-card deck clock',
      'Sanctuary',
      'Wake collapse',
      'Charm/Cmd: Mode verb',
      'Luck: Top-deck power',
      'Restless Labyrinth',
    ]);

    expect(
      extractCommonSoloChips({
        common: {
          board: 'custom-board',
          clock: { 'separate-clock': { clock_turns: 18 } },
          erosion: 'none',
        },
      }),
    ).toEqual(['custom-board', '18-turn clock']);
  });

  it('computes 2D solo Pareto frontier using BGG when distinct overlays exist and Win% fallback otherwise', () => {
    const c1 = makeConfig({
      configId: 'c1',
      label: 'uw/c1',
      score: { ...makeConfig().score, total: 88 },
      tiers: [makeTier('az', 0.48)],
    });
    const c2 = makeConfig({
      configId: 'c2',
      label: 'uw/c2',
      score: { ...makeConfig().score, total: 84 },
      tiers: [makeTier('az', 0.62)],
    });
    const dom = makeConfig({
      configId: 'dom',
      label: 'uw/dom',
      score: { ...makeConfig().score, total: 80 },
      tiers: [makeTier('az', 0.4)],
    });
    const ctrl = makeConfig({
      configId: 'ctrl',
      label: 'uw/ctrl',
      isControl: true,
      score: { ...makeConfig().score, total: 90 },
      tiers: [makeTier('az', 0.7)],
    });

    // Win% fallback when no audience overlay
    const winRes = computeSoloParetoFrontier([c1, c2, dom, ctrl], {});
    expect(winRes.yMode).toBe('winRate');
    expect(winRes.yLabel).toBe('Primary Win%');
    expect(winRes.frontierLine.map((p) => p.configId)).toEqual(['c2', 'c1']);

    // BGG mode when >= 2 distinct BGG scores exist
    const bggRes = computeSoloParetoFrontier(
      [c1, c2, dom, ctrl],
      {
        'uw/c1': makeOverlay(7.85, true),
        'uw/c2': makeOverlay(8.02, false),
        'uw/dom': makeOverlay(7.6, false),
        'uw/ctrl': makeOverlay(7.1, false),
      },
      'SoloCQR v3',
    );
    expect(bggRes.yMode).toBe('bgg');
    expect(bggRes.yLabel).toBe('SoloCQR v3 BGG');
    expect(bggRes.frontierLine.map((p) => p.configId)).toEqual(['c2', 'c1']);
    expect(bggRes.points.find((p) => p.configId === 'c1')?.isFinalist).toBe(true);
  });

  it('ignores Object.prototype keys across all solo lookup helpers', () => {
    expect(humanSoloArchetype('constructor')).toBe('Constructor');
    expect(humanSoloTier('toString')).toBe('toString');
    expect(humanModeMetricKey('constructor')).toBe('Constructor');
    expect(humanAblationKind('toString')).toBe('ToString');
    expect(
      sortSoloTiers([{ agentTier: 'constructor' }, { agentTier: 'rnd' }]).map((t) => t.agentTier),
    ).toEqual(['rnd', 'constructor']);
    expect(
      extractCommonSoloChips({
        common: {
          board: 'constructor',
          turn_order: 'toString',
          defense_slot: 'valueOf',
          erosion: 'hasOwnProperty',
          charm_command: 'constructor',
          luck_mode: 'toString',
        },
      }),
    ).toEqual(['constructor', 'toString', 'valueOf', 'hasOwnProperty', 'constructor', 'toString']);

    const protoCfg = makeConfig({
      configId: 'proto',
      label: 'constructor',
      tiers: [makeTier('az', 0.55)],
    });
    const pareto = computeSoloParetoFrontier([protoCfg], {});
    expect(pareto.yMode).toBe('winRate');
    expect(pareto.points[0]?.y).toBe(55);
  });
});
