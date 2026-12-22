import { describe, expect, it } from 'vitest';
import type { JointRecord } from '~/lib/domain/schemas';
import {
  enrichRecordWithCqr,
  getLoadedCqrRuntimeModel,
  scoreJointRecordCqr,
  type SerializedBggCqrRuntimeModel,
} from './cqrRuntimeScorer';

const MOCK_CQR_MODEL: SerializedBggCqrRuntimeModel = {
  version: 1,
  generatedAt: '2026-12-22T03:19:26.458Z',
  corpusSize: 1078,
  standaloneCompetitiveCount: 914,
  cvPearsonR: 0.6694,
  cvRSquared: 0.4413,
  oofCoverage80Pct: 79.96,
  oofCoverage90Pct: 90.26,
  stackAlphaSpline: 0.35,
  cqrPad80Pts: 0.04,
  cqrPad90Pts: 0.06,
  withinGameReviewModel: {
    totalRatingsDemeaned: 1_021_537,
    totalSubstantiveComments: 120_858,
    apDowntimeBeta: -0.374,
    chaosRandomBeta: -0.5925,
    ruleClutterBeta: -0.4459,
    flatToothlessBeta: -0.9369,
    takeThatMeanBeta: -0.1173,
    visualPraiseBeta: 0.2944,
    agencyComboBeta: 0.0829,
    goodChaosFunBeta: 0.3807,
  },
  fullMultRidge: {
    intercept: 7.56,
    means: Array.from<number>({ length: 39 }).fill(0),
    sds: Array.from<number>({ length: 39 }).fill(1),
    betaStd: Array.from<number>({ length: 39 }).fill(0),
  },
  fullGbdtEnsemble: [
    {
      baseValue: 7.55,
      learningRate: 0.08,
      trees: [{ kind: 'leaf', value: 0.1 }],
    },
    {
      baseValue: 7.53,
      learningRate: 0.08,
      trees: [
        {
          kind: 'split',
          featureIdx: 12,
          threshold: 0.5,
          left: { kind: 'leaf', value: -0.2 },
          right: { kind: 'leaf', value: 0.15 },
        },
      ],
    },
  ],
  fullQ05Head: {
    irlsRidge: {
      intercept: 6.72,
      means: Array.from<number>({ length: 39 }).fill(0),
      sds: Array.from<number>({ length: 39 }).fill(1),
      betaStd: Array.from<number>({ length: 39 }).fill(0),
    },
    gbdtEnsemble: [{ baseValue: 6.75, learningRate: 0.08, trees: [{ kind: 'leaf', value: 0 }] }],
  },
  fullQ10Head: {
    irlsRidge: {
      intercept: 6.96,
      means: Array.from<number>({ length: 39 }).fill(0),
      sds: Array.from<number>({ length: 39 }).fill(1),
      betaStd: Array.from<number>({ length: 39 }).fill(0),
    },
    gbdtEnsemble: [{ baseValue: 6.98, learningRate: 0.08, trees: [{ kind: 'leaf', value: 0 }] }],
  },
  fullQ90Head: {
    irlsRidge: {
      intercept: 8.01,
      means: Array.from<number>({ length: 39 }).fill(0),
      sds: Array.from<number>({ length: 39 }).fill(1),
      betaStd: Array.from<number>({ length: 39 }).fill(0),
    },
    gbdtEnsemble: [{ baseValue: 8.03, learningRate: 0.08, trees: [{ kind: 'leaf', value: 0 }] }],
  },
  fullQ95Head: {
    irlsRidge: {
      intercept: 8.11,
      means: Array.from<number>({ length: 39 }).fill(0),
      sds: Array.from<number>({ length: 39 }).fill(1),
      betaStd: Array.from<number>({ length: 39 }).fill(0),
    },
    gbdtEnsemble: [{ baseValue: 8.13, learningRate: 0.08, trees: [{ kind: 'leaf', value: 0 }] }],
  },
};

function makeFixtureRecord(overrides?: {
  hazards?: string;
  turnOrder?: string;
  turns?: number;
  sdPct?: number;
  lossPct?: number;
  avgN?: number;
  surrogate?: boolean;
}): JointRecord {
  return {
    key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-and-perim|canon5|||0',
    id: 'fix-1',
    label: 'Open · choice · physical-only',
    tags: [],
    coherent: true,
    okAll: true,
    axes: {
      board: 'open',
      turn_order: overrides?.turnOrder ?? 'choice',
      hazards: overrides?.hazards ?? 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'stop',
      luck: 'draw3-keep3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      command: 'canon5',
      rules_weight: 5,
    },
    ai: {
      raw: 85.2,
      raw246: 84.5,
      eb246: 84.5,
      eb5: 85.2,
      avgN: overrides?.avgN ?? 80,
      skill: 84,
      pacing: 95,
      arc: 82,
      fairness: 88,
      turns: overrides?.turns ?? 32,
      p95: 52,
      sdPct: overrides?.sdPct ?? 1,
      lossPct: overrides?.lossPct ?? 9,
      ded: 0,
      vl: 0.12,
    },
    audience: {
      coalition: 7.79,
      bggNorm100: 95.8,
      coreBgg: 8.08,
      addrBgg: 7.72,
      buyerBgg: 7.67,
      churnPct: 1.07,
      strategy24p: 7.31,
      social46p: 7.29,
      lossAversion: (overrides?.lossPct ?? 9) > 30 ? 0.52 : 0.044,
      teachMin: 6.1,
      weight: 2.16,
      playTimeMin: 25,
      sweetMaxP: 5,
      bestAt: 'Best: 3P/4P',
      paretoAudience: true,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    bayes: overrides?.surrogate
      ? {
          source: 'surrogate',
          joint5Mean: 88,
          joint5Sd: 1.5,
          joint5Ci90: [85.5, 90.5],
          joint5Ci95: [85, 91],
          bggCi90: [7.35, 7.95],
          pGatePass: 0.9,
          pPareto: 0.2,
          pTopK: 0.1,
          acquisitionScore: 1,
          acquisitionBucket: 'coverage',
          minCellN: 0,
          maxCellN: 0,
          totalGames: 0,
        }
      : undefined,
    jointScore: 89.5,
    jointScore5p: 90.0,
    cells: [],
    jointParetoStd: true,
  };
}

describe('cqrRuntimeScorer', () => {
  it('computes nested CQR 80%/90% intervals, penalizes toothless/slogging rulesets, and widens intervals on 0-game surrogates', () => {
    const healthy = makeFixtureRecord();
    const toothlessSlog = makeFixtureRecord({
      hazards: 'zero-stakes',
      turnOrder: 'move-first',
      turns: 115,
      sdPct: 58,
      lossPct: 42,
    });
    const surrogate = makeFixtureRecord({ avgN: 0, surrogate: true });

    const hEval = scoreJointRecordCqr(healthy, MOCK_CQR_MODEL);
    const sEval = scoreJointRecordCqr(toothlessSlog, MOCK_CQR_MODEL);
    const uEval = scoreJointRecordCqr(surrogate, MOCK_CQR_MODEL);

    expect(hEval.cqr90[0]).toBeLessThan(hEval.cqr80[0]);
    expect(hEval.cqr80[0]).toBeLessThan(hEval.cqrBgg);
    expect(hEval.cqrBgg).toBeLessThan(hEval.cqr80[1]);
    expect(hEval.cqr80[1]).toBeLessThan(hEval.cqr90[1]);
    expect(hEval.probBgg750).toBeGreaterThan(hEval.probBgg785);

    // Toothless 115-turn sudden-death slog incurs large negative within-game execution delta
    expect(sEval.cqrExecDelta).toBeLessThan(-0.75);
    expect(sEval.cqrBgg).toBeLessThan(hEval.cqrBgg - 0.8);

    // Unmeasured surrogate config carries wider combined CQR 90% interval than 80-game measured config
    const measuredWidth90 = hEval.cqr90[1] - hEval.cqr90[0];
    const surrogateWidth90 = uEval.cqr90[1] - uEval.cqr90[0];
    expect(surrogateWidth90).toBeGreaterThan(measuredWidth90 + 0.04);

    const enriched = enrichRecordWithCqr(healthy, MOCK_CQR_MODEL);
    expect(enriched.audience.coalition).toBe(7.79);
    expect(enriched.audience.cqrBgg).toBe(hEval.cqrBgg);
    expect(enriched.audience.cqr80).toEqual(hEval.cqr80);
  });

  it('loads the live exported bgg-cqr-runtime-model.json (v1 or v2) when present on disk', () => {
    const live = getLoadedCqrRuntimeModel();
    if (live) {
      expect(live.corpusSize).toBeGreaterThanOrEqual(500);
      expect(live.cvRSquared).toBeGreaterThan(0.35);
      if (live.version === 2) {
        expect(live.transferCatalogSize).toBeGreaterThan(3000);
        expect(live.cvRSquared).toBeGreaterThan(0.5);
      }
      const scored = scoreJointRecordCqr(makeFixtureRecord(), live);
      expect(scored.cqrBgg).toBeGreaterThan(7.0);
      expect(scored.cqrBgg).toBeLessThan(8.0);
    }
  });
});
