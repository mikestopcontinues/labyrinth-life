import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  IconStudioPayloadSchema,
  OverviewPayloadSchema,
  RoleStudioPayloadSchema,
  RulesCalibrationPayloadSchema,
} from './apiSchemas';
import { formatAxisValue, readAxisValue } from './ruleset';
import {
  AppliedTargetOverridesSchema,
  LoopsFileSchema,
  ResolvedManifestSchema,
  RulesPayloadSchema,
} from './schemas';
import { DEFAULT_SWEEP_CONFIG } from './sweep';

describe('MP Streaming Bayesian & API Valibot schema contracts', () => {
  it('validates a 25-segment RulesPayload with Wave-A/B axes, bayesianRun, targetPosteriors, and surrogate N=0 row', () => {
    const sampleSurrogateId = 'surrogate-sample-1';
    const sampleRules = {
      ready: true,
      epoch: 'mp' as const,
      availableEpochs: ['mp' as const],
      generatedAt: '2026-12-27T09:00:00.000Z',
      model: 'alphazero-generalist-v12.llnn',
      sourceFile: 'mp-sweep.sqlite',
      topPeakKey:
        'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-only|canon5|||5|optional|once-per-turn|draw2-pick1|open-3|three-act-33-66|luck-only|on|on|on|board-or-market|table-goal-fallback|twin-explorers-sum|opt',
      activeSweepConfig: DEFAULT_SWEEP_CONFIG,
      bayesianRun: {
        status: 'running' as const,
        iteration: 14,
        activeGridSize: 540,
        measuredConfigs: 128,
        totalGames: 18_400,
        totalLeaves: 92_000_000,
        throughputEvalsPerSec: 39_100,
        paretoHypervolume: 814.2,
        paretoFrontierCount: 9,
        topJoint5: 91.42,
        topJoint5Ci90: [90.1, 92.7] as [number, number],
        topConfigKey:
          'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-only|canon5|||5|optional|once-per-turn|draw2-pick1|open-3|three-act-33-66|luck-only|on|on|on|board-or-market|table-goal-fallback|twin-explorers-sum|opt',
        acquisitionMix: { lucbFrac: 0.85, coverageFrac: 0.15 },
        updatedAt: '2026-12-27T09:00:00.000Z',
      },
      records: [
        {
          key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-only|canon5|||5|optional|once-per-turn|draw2-pick1|open-3|three-act-33-66|luck-only|on|on|on|board-or-market|table-goal-fallback|twin-explorers-sum|opt',
          id: 'mp-top-1',
          label: 'Open · Physical-only · Self-only · Open Market (3)',
          tags: ['mp'],
          coherent: true,
          okAll: true,
          axes: {
            board: 'open',
            turn_order: 'choice',
            hazards: 'physical-only',
            void_rule: 'optional-swap',
            hazard_move: 'stop',
            luck: 'draw3-keep3',
            sanctuary_slot: 'know-how',
            sanctuary_mode: 'self-only',
            command: 'canon5',
            rules_weight: 2,
            know_how_override: '',
            deck_exhaustion: 'reshuffle',
            target_offset: 0,
            market_mode: 'open-3',
            chapters_mode: 'three-act-33-66',
            side_hustle_mode: 'luck-only',
            greed_reinvention: 'on',
            last_lap_finale: 'on',
            mid_stride_play: 'on',
            creativity_mode: 'board-or-market',
            faith_mode: 'table-goal-fallback',
            two_player_mode: 'twin-explorers-sum',
          },
          ai: {
            raw: 87.2,
            raw246: 86.1,
            eb246: 85.4,
            eb5: 86.9,
            se: 0.72,
            stratumMu0: 84.3,
            ci90Lo: 85.7,
            ci90Hi: 88.1,
            ci95Lo: 85.5,
            ci95Hi: 88.3,
            pGatePass: 0.98,
            avgN: 96,
            skill: 81,
            pacing: 96,
            arc: 84,
            fairness: 90,
            turns: 34,
            p95: 62,
            sdPct: 0.1,
            lossPct: 7.2,
            ded: 0.01,
            vl: 0.21,
          },
          audience: {
            coalition: 7.86,
            bggNorm100: 97.1,
            coreBgg: 8.12,
            addrBgg: 7.82,
            buyerBgg: 7.75,
            churnPct: 1.1,
            strategy24p: 7.45,
            social46p: 7.52,
            lossAversion: 0.024,
            teachMin: 5.9,
            weight: 2.15,
            playTimeMin: 25,
            sweetMaxP: 5,
            bestAt: 'Best: 3P/4P',
            paretoAudience: true,
            frictions: [],
            cohorts: [],
            poll: [],
          },
          bayes: {
            source: 'measured',
            joint5Mean: 91.42,
            joint5Sd: 0.78,
            joint5Ci90: [90.1, 92.7],
            joint5Ci95: [89.8, 93.0],
            bggCi90: [7.81, 7.91],
            pGatePass: 0.98,
            pPareto: 0.94,
            pTopK: 0.89,
            acquisitionScore: 1.84,
            acquisitionBucket: 'lucb',
            nextTargetP: 2,
            minCellN: 60,
            maxCellN: 180,
            totalGames: 480,
          },
          jointScore: 90.5,
          jointScore5p: 91.42,
          cells: [
            {
              p: 2,
              t: 24,
              n: 60,
              pm: 86.1,
              sk: 81,
              pc: 94,
              ar: 83,
              fr: 89,
              tr: 28,
              p95: 48,
              sd: 0,
              ls: 7,
              vl: 0.18,
              de: 0,
              ok: true,
              se: 1.12,
              ci90: [84.2, 88.0],
              pOk: 0.99,
            },
          ],
          jointParetoStd: true,
        },
        {
          key: sampleSurrogateId,
          id: sampleSurrogateId,
          label: 'Open · Physical-only · Remove & draw',
          tags: [],
          coherent: true,
          okAll: true,
          axes: {
            board: 'open',
            turn_order: 'choice',
            hazards: 'physical-only',
            void_rule: 'auto-replace',
            hazard_move: 'ricochet-walls-stop-void',
            luck: 'draw2-keep3',
            sanctuary_slot: 'none',
            sanctuary_mode: 'none',
            command: 'pos5',
            rules_weight: 2,
            know_how_override: 'remove-and-draw',
            deck_exhaustion: 'reshuffle',
            target_offset: 0,
          },
          ai: {
            raw: 82.0,
            raw246: 81.5,
            eb246: 81.5,
            eb5: 82.1,
            se: 3.4,
            avgN: 0,
            skill: 78,
            pacing: 88,
            arc: 80,
            fairness: 84,
            turns: 33,
            p95: 60,
            sdPct: 0.2,
            lossPct: 8.0,
            ded: 0.02,
            vl: 0.22,
          },
          audience: {
            coalition: 7.72,
            bggNorm100: 94.0,
            coreBgg: 7.98,
            addrBgg: 7.69,
            buyerBgg: 7.61,
            churnPct: 1.4,
            strategy24p: 7.3,
            social46p: 7.4,
            lossAversion: 0.03,
            teachMin: 5.5,
            weight: 2.05,
            playTimeMin: 24,
            sweetMaxP: 5,
            bestAt: 'Best: 3P/4P',
            paretoAudience: false,
            frictions: [],
            cohorts: [],
            poll: [],
          },
          bayes: {
            source: 'surrogate',
            joint5Mean: 86.2,
            joint5Sd: 2.9,
            joint5Ci90: [81.4, 91.0],
            joint5Ci95: [80.5, 91.9],
            bggCi90: [7.62, 7.82],
            pGatePass: 0.78,
            pPareto: 0.21,
            pTopK: 0.09,
            acquisitionScore: 0.64,
            acquisitionBucket: 'coverage',
            minCellN: 0,
            maxCellN: 0,
            totalGames: 0,
          },
          jointScore: 86.0,
          jointScore5p: 86.2,
          cells: [],
          jointParetoStd: false,
        },
      ],
      initialDetails: {
        [sampleSurrogateId]: {
          key: sampleSurrogateId,
          cells: [],
          cohorts: [],
          poll: [],
          frictions: [],
          targetPosteriors: [
            {
              players: 2,
              targets: [20, 22, 24],
              probByTarget: { '20': 0.1, '22': 0.6, '24': 0.3 },
              bellCurve: [{ target: 22, densityPct: 45 }],
              modeTarget: 22,
              modeProb: 0.6,
              meanTarget: 22.2,
              sdTarget: 1.1,
              ci90: [20, 24],
              withinOneProb: 0.75,
              confidenceLevel: 'high',
              maxDensityPct: 45,
            },
          ],
        },
      },
    };

    const parsed = v.parse(RulesPayloadSchema, sampleRules);
    expect(parsed.epoch).toBe('mp');
    expect(parsed.snapshotVersion).toBeUndefined();

    const parsedWithVer = v.parse(RulesPayloadSchema, {
      ...sampleRules,
      snapshotVersion: 'p7:abc:123/none:fp@st',
    });
    expect(parsedWithVer.snapshotVersion).toBe('p7:abc:123/none:fp@st');
    const parsedNullVer = v.parse(RulesPayloadSchema, {
      ...sampleRules,
      snapshotVersion: null,
    });
    expect(parsedNullVer.snapshotVersion).toBeNull();
    expect(parsed.bayesianRun?.activeGridSize).toBe(540);
    expect(parsed.records[0]?.key.split('|')).toHaveLength(25);
    expect(parsed.records[0]?.axes.market_mode).toBe('open-3');
    expect(parsed.records[0]?.bayes?.source).toBe('measured');
    expect(parsed.records[1]?.bayes?.source).toBe('surrogate');
    expect(parsed.initialDetails[sampleSurrogateId]?.targetPosteriors?.[0]?.modeTarget).toBe(22);
    expect(readAxisValue(parsed.records[0]!.axes, 'know_how_override')).toBe('default');
    expect(formatAxisValue('sanctuary_mode', parsed.records[0]!.axes.sanctuary_mode)).toBe('Self');
    expect(formatAxisValue('side_hustle_mode', parsed.records[0]!.axes.side_hustle_mode!)).toBe(
      'Luck follow-up',
    );
    expect(formatAxisValue('know_how_override', parsed.records[1]!.axes.know_how_override!)).toBe(
      'Remove & draw',
    );

    const applied = v.parse(AppliedTargetOverridesSchema, {
      record: parsed.records[0],
      detail: null,
      isOverridden: true,
      activeTargets: [22, 20, 18, 16],
      overrideSummary: {
        dAi5: -0.5,
        dBgg: -0.02,
        dJoint5: -0.4,
        dTurns: -1.5,
        activeTargets: [22, 20, 18, 16],
      },
    });
    expect(applied.activeTargets).toEqual([22, 20, 18, 16]);
  });

  it('validates Loop 5+ Bayesian streaming entries, Manifest, RoleStudio, IconStudio, Overview, and RulesCalibration payloads', () => {
    const sampleLoops = {
      schemaVersion: 2,
      updatedAt: '2026-12-27T09:00:00.000Z',
      loops: [
        {
          loop: 5,
          name: 'MP Streaming Bayesian Explorer',
          completedAt: '2026-12-27T09:00:00.000Z',
          totalConfigs: 540,
          cumulativeGames: 18_400,
          datasetFile: 'mp-sweep.sqlite',
          epoch: 'mp-bayesian',
          mode: 'bayesian-streaming',
          paretoHypervolume: 814.2,
          topEb5: 86.9,
          topJoint5: 91.42,
          topJoint5Ci90: [90.1, 92.7],
          bestConfigKey:
            'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-only|canon5|||5|optional|once-per-turn|draw2-pick1|open-3|three-act-33-66|luck-only|on|on|on|board-or-market|table-goal-fallback|twin-explorers-sum|opt',
          configsEvaluated: 128,
          activeGridSize: 540,
          promotedCount: 9,
          prunedCount: 310,
          acquisitionStrategy: 'rate-shrunk-mc-pareto-lucb-85-15',
          convergenceHistory: [
            {
              iteration: 1,
              cumulativeGames: 240,
              measuredConfigs: 12,
              paretoHypervolume: 740.1,
              topEb5: 84.2,
              topJoint5: 88.9,
              topJoint5Ci90: [86.0, 91.8],
              frontierWidthMean: 4.8,
              timestamp: '2026-12-27T08:50:00.000Z',
            },
            {
              iteration: 14,
              cumulativeGames: 18_400,
              measuredConfigs: 128,
              paretoHypervolume: 814.2,
              topEb5: 86.9,
              topJoint5: 91.42,
              topJoint5Ci90: [90.1, 92.7],
              frontierWidthMean: 1.9,
              timestamp: '2026-12-27T09:00:00.000Z',
            },
          ],
          summary: 'Streaming Bayesian loop converges on 540-config Open-Table grid.',
          keyDiscoveries: ['Self-only Sanctuary competitive across 2P–5P'],
          nextOpportunities: ['Confirm Top-4 with N=120 on 2P'],
        },
      ],
    };

    const parsed = v.parse(LoopsFileSchema, sampleLoops);
    expect(parsed.loops[0]?.convergenceHistory).toHaveLength(2);
    expect(parsed.loops[0]?.mode).toBe('bayesian-streaming');

    expect(
      v.parse(ResolvedManifestSchema, {
        dataDir: '/tmp',
        fingerprint: 'fp',
        screens: {
          overview: '1',
          rules: '2',
          progress: '3',
          ablations: '4',
          solo: '5',
          roles: '6',
          roleRate: '7',
          icons: '8',
          manifest: '9',
        },
        updatedAt: null,
        datasets: [],
        pages: [],
        hasManifestFile: false,
      }).fingerprint,
    ).toBe('fp');

    expect(
      v.parse(RoleStudioPayloadSchema, {
        audit: null,
        auditSource: 'missing',
        writersRoom: null,
        writersRoomMtime: null,
        setGradient: null,
        workingBaselineAudit: null,
        initialDeckHealth: null,
        roleStudies: {
          externalBacktest: null,
          longitudinalFatigue: null,
          cardRanking: null,
          categoryCalibration: null,
        },
      }).auditSource,
    ).toBe('missing');

    expect(
      v.parse(IconStudioPayloadSchema, {
        permutations: null,
        permutationsMtime: null,
        iconStudies: { iconAudit: null, legibilityAudit: null },
      }).permutations,
    ).toBeNull();

    expect(
      v.parse(RulesCalibrationPayloadSchema, {
        modelName: null,
        generatedAt: null,
        cqrCalibrationSummary: null,
        rulesCalibration: {
          corpusSummary: null,
          groupedCvBenchmarks: [],
          conformalCoverageAudit: [],
          rankStability: null,
          cohorts: [],
          coalitionWeights: null,
          bggEmpiricalCorpus: null,
        },
      }).modelName,
    ).toBeNull();

    expect(
      v.parse(OverviewPayloadSchema, {
        ruleset: {
          ready: false,
          epoch: 'mp',
          model: null,
          generatedAt: null,
          bayesianRun: null,
          defaultKey: null,
          candidates: [],
          initialDetails: {},
        },
        sweep: { config: DEFAULT_SWEEP_CONFIG, status: null, pendingPriorityCount: 0 },
        audience: {
          roles: {
            totalCards: 120,
            meanScore: null,
            tierCounts: null,
            workingBaselineObjective: null,
            backupEditedCount: 0,
            backupCustomCount: 0,
            backupQueuedCount: 0,
            backupSavedAt: null,
          },
          icons: null,
        },
        rater: { poolSize: 0, totalRatings: 0, ratersCount: 0, updatedAt: null },
        reports: { rulesCount: 0, audienceCount: 0 },
      }).audience.roles.totalCards,
    ).toBe(120);
  });
});
