import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  assert as fcAssert,
  constantFrom,
  property as fcProperty,
  record as fcRecord,
} from 'fast-check';
import { describe, expect, it } from 'vitest';
import * as v from 'valibot';
import {
  BggConfidenceStudyV3Schema,
  BOARD_AXES,
  buildFullRidgeFeatureSpecs,
  COMMAND_AXES,
  computeFeatureSpecHash,
  CQR_V3_DENSE_FEATURE_SPECS,
  evaluateCqrRuleset,
  FRESH_HEX_AXES,
  GOAL_SWAP_AXES,
  HAZARD_MOVE_AXES,
  HAZARDS_AXES,
  LUCK_AXES,
  MOVE_STEPS_AXES,
  POWER_USE_AXES,
  SANCTUARY_MODE_AXES,
  SANCTUARY_SLOT_AXES,
  TURN_ORDER_AXES,
  VOID_RULE_AXES,
  type SerializedBggCqrModelV3,
  type SerializedRidgeWeights,
} from '@labyrinth-life/audience';
import type { JointRecord } from '~/lib/domain/schemas';
import { projectRulesCalibration } from './audienceLoader';
import {
  computeCqrModelFingerprint,
  enrichRecordWithCqr,
  getLoadedCqrRuntimeModel,
  scoreJointRecordCqr,
} from './cqrRuntimeScorer';
import { enrichUiRecordsWithCqr, stripRecordDetail } from './jointLoader';

function makeZeroRidge(intercept: number, len: number): SerializedRidgeWeights {
  return {
    intercept,
    means: Array.from<number>({ length: len }).fill(0),
    sds: Array.from<number>({ length: len }).fill(1),
    betaStd: Array.from<number>({ length: len }).fill(0),
  };
}

function buildDeterministicV3FixtureModel(): SerializedBggCqrModelV3 {
  const selectedTags = [
    'c:Abstract Strategy',
    'c:Card Game',
    'c:Humor',
    'c:Maze',
    'f:Components: Hexagonal Tiles',
    'f:Components: Multi-Use Cards',
    'm:Chaining',
    'm:Connections',
    'm:Grid Movement',
    'm:Hand Management',
    'm:Hexagon Grid',
    'm:Map Addition',
    'm:Map Deformation',
    'm:Map Reduction',
    'm:Modular Board',
    'm:Multi-Use Cards',
    'm:Race',
    'm:Take That',
    'm:Tile Placement',
    'm:Variable Player Powers',
  ];
  const specs = buildFullRidgeFeatureSpecs(selectedTags);
  const featureNames = specs.map((s) => s.name);
  const featureSpecHash = computeFeatureSpecHash(specs);
  const p = specs.length;

  const betaStd = specs.map((s) => {
    if (s.name === 'agency_control') return 0.14;
    if (s.name === 'brisk_pacing') return 0.08;
    if (s.name === 'living_spatial_map') return 0.07;
    if (s.name === 'ergonomic_legibility') return 0.06;
    if (s.name === 'arbitrary_chaos_risk') return -0.09;
    if (s.name === 'stall_ap_lockout_risk') return -0.11;
    if (s.name.startsWith('in_box_best_')) return 0.025;
    if (s.name.startsWith('in_box_not_rec_excess_')) return -0.035;
    return 0;
  });

  const denseLen = CQR_V3_DENSE_FEATURE_SPECS.length;
  const xtLen = 1 + denseLen + 6;
  const makeQHead = (offset: number) => ({
    irlsRidge: makeZeroRidge(offset, xtLen),
    gbdtEnsemble: {
      learningRate: 0.05,
      baseValues: [offset],
      bagTreeOffsets: [0, 1],
      treeRoots: [0],
      nodeFeature: [-1],
      nodeRight: [0],
      nodeVal: [0],
    },
  });

  return {
    version: 3,
    generatedAt: '2026-12-23T00:00:00.000Z',
    featureSpecHash,
    featureNames,
    corpusSize: 1078,
    transferCatalogSize: 4373,
    standaloneCompetitiveCount: 914,
    cvPearsonR: 0.75,
    cvSpearmanRho: 0.75,
    cvRSquared: 0.56,
    cvMae: 0.275,
    cvRmse: 0.36,
    oofCoverage80Pct: 80.1,
    oofCoverage90Pct: 90.2,
    residualGbdtWeight: 0.9,
    cqrPad80Pts: 0.05,
    cqrPad90Pts: 0.08,
    cqrPadLo10Pts: 0.05,
    cqrPadHi90Pts: 0.05,
    cqrPadLo05Pts: 0.08,
    cqrPadHi95Pts: 0.08,
    selectedTags,
    voterArrivalHeads: [0.14, 0.2, 0.19, 0.25, 0.12, 0.1].map((w) => makeZeroRidge(w, denseLen)),
    withinGameReviewModel: {
      totalRatingsDemeaned: 1_080_454,
      totalSubstantiveComments: 177_487,
      apDowntimeBeta: -0.35,
      chaosRandomBeta: -0.52,
      ruleClutterBeta: -0.39,
      flatToothlessBeta: -0.78,
      takeThatMeanBeta: -0.12,
      visualPraiseBeta: 0.26,
      agencyComboBeta: 0.09,
      goodChaosFunBeta: 0.35,
      baselineApRate: 0.065,
      baselineChaosRate: 0.085,
      baselineClutterRate: 0.05,
      baselineFlatRate: 0.03,
      baselineMeanTakeThatRate: 0.13,
    },
    fullMultRidge: {
      intercept: 7.42,
      means: Array.from<number>({ length: p }).fill(0.5),
      sds: Array.from<number>({ length: p }).fill(0.25),
      betaStd,
    },
    fullResidualGbdt: {
      learningRate: 0.06,
      baseValues: [0, 0],
      bagTreeOffsets: [0, 1, 2],
      treeRoots: [0, 3],
      nodeFeature: [0, -1, -1, 13, -1, -1],
      nodeRight: [2, 0, 0, 5, 0, 0],
      nodeVal: [7.35, -0.1, 0.08, 0.6, -0.06, 0.05],
    },
    residualQ05Head: makeQHead(-0.54),
    residualQ10Head: makeQHead(-0.41),
    residualQ50Head: makeQHead(0.0),
    residualQ90Head: makeQHead(0.42),
    residualQ95Head: makeQHead(0.55),
    fullStddevRidge: makeZeroRidge(1.32, xtLen),
    fullChurnRidge: makeZeroRidge(0.014, xtLen),
  };
}

function makeFixtureRecord(overrides?: {
  board?: JointRecord['axes']['board'];
  hazards?: JointRecord['axes']['hazards'];
  turnOrder?: JointRecord['axes']['turn_order'];
  goalSwap?: JointRecord['axes']['goal_swap'];
  freshHex?: JointRecord['axes']['fresh_hex'];
  moveSteps?: JointRecord['axes']['move_steps'];
  powerUse?: JointRecord['axes']['power_use'];
  turns?: number;
  sdPct?: number;
  lossPct?: number;
  avgN?: number;
  surrogate?: boolean;
  withRichDetail?: boolean;
}): JointRecord {
  const withDetail = overrides?.withRichDetail ?? false;
  return {
    key: 'open|choice|physical-only|optional-swap|stop|draw3-keep3|know-how|self-and-perim|canon5|||0',
    id: 'fix-1',
    label: 'Open · choice · physical-only',
    tags: [],
    coherent: true,
    okAll: true,
    axes: {
      board: overrides?.board ?? 'open',
      turn_order: overrides?.turnOrder ?? 'choice',
      hazards: overrides?.hazards ?? 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'stop',
      luck: 'draw3-keep3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      command: 'canon5',
      rules_weight: 5,
      move_steps: overrides?.moveSteps ?? '5',
      power_use: overrides?.powerUse ?? 'optional',
      fresh_hex: overrides?.freshHex ?? 'once-per-turn',
      goal_swap: overrides?.goalSwap ?? 'draw2-pick1',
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
      teachMin: 5.8,
      weight: 2.16,
      playTimeMin: 25,
      sweetMaxP: 5,
      bestAt: 'Best: 3P/4P',
      paretoAudience: true,
      frictions: withDetail ? ['Minor 6P downtime'] : [],
      cohorts: withDetail ? [{ id: 'C1', bgg: 8.1, churn: 0.9 }] : [],
      poll: withDetail
        ? [
            { p: 2, min: 22, waitSec: 28, best: 34, rec: 50, notRec: 16, verdict: 'recommended' },
            { p: 3, min: 24, waitSec: 58, best: 65, rec: 27, notRec: 8, verdict: 'best' },
            { p: 4, min: 26, waitSec: 90, best: 61, rec: 29, notRec: 10, verdict: 'best' },
            { p: 5, min: 30, waitSec: 128, best: 21, rec: 50, notRec: 29, verdict: 'recommended' },
            {
              p: 6,
              min: 39,
              waitSec: 175,
              best: 3,
              rec: 39,
              notRec: 58,
              verdict: 'not_recommended',
            },
          ]
        : [],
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
    cells: withDetail
      ? [
          {
            p: 4,
            t: 18,
            n: 80,
            pm: 88,
            sk: 84,
            pc: 95,
            ar: 82,
            fr: 88,
            tr: 32,
            p95: 52,
            sd: 1,
            ls: 9,
            vl: 0.12,
            de: 0,
            ok: true,
          },
        ]
      : [],
    jointParetoStd: true,
  };
}

describe('cqrRuntimeScorer (CQR v3 thin server adapter)', () => {
  const MOCK_V3 = buildDeterministicV3FixtureModel();

  it('computes nested CQR v3 intervals, updates CQR-aligned JointScore, and fails loudly on malformed model files', () => {
    const healthy = makeFixtureRecord();
    const punishingSlog = makeFixtureRecord({
      hazards: 'mismatch-only',
      turnOrder: 'move-first',
      turns: 125,
      sdPct: 72,
      lossPct: 52,
    });
    const surrogate = makeFixtureRecord({ avgN: 0, surrogate: true });

    const hEval = scoreJointRecordCqr(healthy, MOCK_V3);
    const sEval = scoreJointRecordCqr(punishingSlog, MOCK_V3);
    const uEval = scoreJointRecordCqr(surrogate, MOCK_V3);

    expect(hEval.cqr90[0]).toBeLessThan(hEval.cqr80[0]);
    expect(hEval.cqr80[0]).toBeLessThan(hEval.cqrBgg);
    expect(hEval.cqrBgg).toBeLessThan(hEval.cqr80[1]);
    expect(hEval.cqr80[1]).toBeLessThan(hEval.cqr90[1]);
    expect(hEval.probBgg750).toBeGreaterThan(hEval.probBgg785);

    expect(sEval.cqrExecDelta).toBeLessThan(-0.75);
    expect(sEval.cqrBgg).toBeLessThan(hEval.cqrBgg - 0.8);

    const measuredWidth90 = hEval.cqr90[1] - hEval.cqr90[0];
    const surrogateWidth90 = uEval.cqr90[1] - uEval.cqr90[0];
    expect(surrogateWidth90).toBeGreaterThan(measuredWidth90 + 0.04);

    const enriched = enrichRecordWithCqr(healthy, MOCK_V3);
    expect(enriched.audience.coalition).toBe(7.79);
    expect(enriched.audience.cqrBgg).toBe(hEval.cqrBgg);
    expect(enriched.audience.bggNorm100).toBe(hEval.bggNorm100);
    expect(enriched.jointScore).toBeCloseTo(0.55 * 84.5 + 0.45 * hEval.bggNorm100, 1);

    // Fail-loud contract test: corrupted model file must throw instead of silently returning null!
    const tmpFile = path.join(os.tmpdir(), `bad-cqr-${String(process.pid)}.json`);
    fs.writeFileSync(tmpFile, JSON.stringify({ ...MOCK_V3, featureSpecHash: 'corrupted' }), 'utf8');
    try {
      expect(() => getLoadedCqrRuntimeModel(tmpFile)).toThrow(/Invalid CQR v3 runtime model/);
    } finally {
      fs.unlinkSync(tmpFile);
    }
  });

  it('guarantees bit-exact stripRecordDetail invariance across 80 randomized fast-check v10 records', async () => {
    const arbV10Axes = fcRecord({
      board: constantFrom(...BOARD_AXES),
      turn_order: constantFrom(...TURN_ORDER_AXES),
      move_steps: constantFrom(...MOVE_STEPS_AXES),
      power_use: constantFrom(...POWER_USE_AXES),
      hazards: constantFrom(...HAZARDS_AXES),
      void_rule: constantFrom(...VOID_RULE_AXES),
      goal_swap: constantFrom(...GOAL_SWAP_AXES),
      fresh_hex: constantFrom(...FRESH_HEX_AXES),
      hazard_move: constantFrom(...HAZARD_MOVE_AXES),
      luck: constantFrom(...LUCK_AXES),
      sanctuary_slot: constantFrom(...SANCTUARY_SLOT_AXES),
      sanctuary_mode: constantFrom(...SANCTUARY_MODE_AXES),
      command: constantFrom(...COMMAND_AXES),
    });

    await fcAssert(
      fcProperty(arbV10Axes, (ax) => {
        const fullRec: JointRecord = {
          ...makeFixtureRecord({ withRichDetail: true }),
          axes: {
            ...ax,
            rules_weight: 6,
          },
        };
        const strippedRec = stripRecordDetail(fullRec);
        expect(strippedRec.audience.poll).toHaveLength(0);
        expect(fullRec.audience.poll).toHaveLength(5);
        expect(scoreJointRecordCqr(strippedRec, MOCK_V3)).toEqual(
          scoreJointRecordCqr(fullRec, MOCK_V3),
        );
      }),
      { numRuns: 80 },
    );
  });

  it('loads the tracked repo CQR v3 runtime model and reproduces all golden parity fixtures bit-for-bit', () => {
    const live = getLoadedCqrRuntimeModel();
    expect(live).not.toBeNull();
    if (!live) return;

    expect(live.version).toBe(3);
    expect(live.corpusSize).toBeGreaterThanOrEqual(1078);
    expect(live.transferCatalogSize).toBeGreaterThan(4000);
    // Honest hermetically zero-leakage + monotone-tree OOF R² (~0.5185, r ~ 0.726, nearly 3x legacy 0.187)
    expect(live.cvRSquared).toBeGreaterThan(0.5);
    expect(live.cvPearsonR).toBeGreaterThan(0.72);

    const goldenPath = path.resolve(
      import.meta.dirname,
      '../../../../../data/audience/bgg-cqr-golden-parity.json',
    );
    expect(fs.existsSync(goldenPath)).toBe(true);
    const golden = JSON.parse(fs.readFileSync(goldenPath, 'utf8')) as {
      readonly featureSpecHash: string;
      readonly cases: ReadonlyArray<{
        readonly caseId: string;
        readonly key: string;
        readonly axes: JointRecord['axes'];
        readonly ai: JointRecord['ai'];
        readonly audience: { lossAversion: number; teachMin?: number; playTimeMin?: number };
        readonly avgN: number;
        readonly isSurrogate: boolean;
        readonly expected: ReturnType<typeof scoreJointRecordCqr>;
      }>;
    };
    expect(golden.featureSpecHash).toBe(live.featureSpecHash);

    for (const tc of golden.cases) {
      const base = makeFixtureRecord({ avgN: tc.avgN, surrogate: tc.isSurrogate });
      const rec: JointRecord = {
        ...base,
        key: tc.key,
        axes: { ...tc.axes, rules_weight: tc.axes.rules_weight ?? 5 },
        ai: { ...base.ai, ...tc.ai, avgN: tc.avgN },
        audience: {
          ...base.audience,
          lossAversion: tc.audience.lossAversion,
          teachMin: tc.audience.teachMin ?? base.audience.teachMin,
          playTimeMin: tc.audience.playTimeMin ?? base.audience.playTimeMin,
        },
        bayes: undefined,
      };
      const actual = scoreJointRecordCqr(rec, live);
      expect(actual.cqrBgg).toBe(tc.expected.cqrBgg);
      expect(actual.cqr80).toEqual(tc.expected.cqr80);
      expect(actual.cqr90).toEqual(tc.expected.cqr90);
      expect(actual.probBgg750).toBe(tc.expected.probBgg750);
      expect(actual.probBgg785).toBe(tc.expected.probBgg785);
    }

    // Verify exact Critic #4 regression on REAL 800-tree shipped model: increasing lossPct must NEVER increase cqrBgg!
    const m01 = golden.cases[0]!;
    const lowLossRes = evaluateCqrRuleset(
      live,
      m01.axes,
      { ...m01.ai, lossPct: 4.9 },
      m01.audience,
      { isSurrogate: false, avgN: m01.avgN },
    );
    const highLossRes = evaluateCqrRuleset(
      live,
      m01.axes,
      { ...m01.ai, lossPct: 5.0 },
      m01.audience,
      { isSurrogate: false, avgN: m01.avgN },
    );
    expect(lowLossRes.ok && highLossRes.ok).toBe(true);
    if (lowLossRes.ok && highLossRes.ok) {
      expect(highLossRes.value.cqrBgg).toBeLessThanOrEqual(lowLossRes.value.cqrBgg);
      expect(highLossRes.value.cqrCatalogBgg).toBeLessThanOrEqual(lowLossRes.value.cqrCatalogBgg);
    }

    // Perturb every single golden case on the real 800-tree model: higher lossPct / sdPct / lower skill must NEVER improve cqrBgg
    for (const tc of golden.cases) {
      const base = evaluateCqrRuleset(live, tc.axes, tc.ai, tc.audience, {
        isSurrogate: tc.isSurrogate,
        avgN: tc.avgN,
      });
      const worseLoss = evaluateCqrRuleset(
        live,
        tc.axes,
        { ...tc.ai, lossPct: Math.min(95, tc.ai.lossPct + 2.5) },
        tc.audience,
        { isSurrogate: tc.isSurrogate, avgN: tc.avgN },
      );
      const worseSd = evaluateCqrRuleset(
        live,
        tc.axes,
        { ...tc.ai, sdPct: Math.min(95, tc.ai.sdPct + 4.0) },
        tc.audience,
        { isSurrogate: tc.isSurrogate, avgN: tc.avgN },
      );
      const betterSkill = evaluateCqrRuleset(
        live,
        tc.axes,
        { ...tc.ai, skill: Math.min(99, tc.ai.skill + 6.0) },
        tc.audience,
        { isSurrogate: tc.isSurrogate, avgN: tc.avgN },
      );
      expect(base.ok && worseLoss.ok && worseSd.ok && betterSkill.ok).toBe(true);
      if (base.ok && worseLoss.ok && worseSd.ok && betterSkill.ok) {
        expect(worseLoss.value.cqrBgg).toBeLessThanOrEqual(base.value.cqrBgg + 1e-6);
        expect(worseSd.value.cqrBgg).toBeLessThanOrEqual(base.value.cqrBgg + 1e-6);
        expect(betterSkill.value.cqrBgg).toBeGreaterThanOrEqual(base.value.cqrBgg - 1e-6);
      }
    }

    // Verify writer-to-reader schema parity on tracked bgg-confidence-calibration-study.json
    const studyPath = path.resolve(
      import.meta.dirname,
      '../../../../../data/audience/bgg-confidence-calibration-study.json',
    );
    expect(fs.existsSync(studyPath)).toBe(true);
    const rawStudy: unknown = JSON.parse(fs.readFileSync(studyPath, 'utf8'));
    const parsedStudy = v.parse(BggConfidenceStudyV3Schema, rawStudy);
    const projected = projectRulesCalibration(rawStudy as Record<string, unknown>, null, null);
    expect(projected.corpusSummary).not.toBeNull();
    expect(projected.groupedCvBenchmarks.length).toBeGreaterThanOrEqual(4);
    expect(projected.rankStability).not.toBeNull();
    expect(parsedStudy.stage1Calibration.corpusSummary.standaloneInteractiveTop10).toHaveLength(10);

    // Verify fingerprint-gated enrichUiRecordsWithCqr re-scores stale pre-enriched records and fast-skips matching ones
    const stalePreEnriched: JointRecord = {
      ...makeFixtureRecord(),
      audience: {
        ...makeFixtureRecord().audience,
        cqrBgg: 6.111,
        cqr80: [5.8, 6.4],
        cqr90: [5.6, 6.6],
        probBgg750: 0.01,
        probBgg785: 0.001,
      },
    };
    const refreshed = enrichUiRecordsWithCqr([stalePreEnriched], 'stale-model-fingerprint')[0]!;
    expect(refreshed.audience.cqrBgg).not.toBe(6.111);
    const skipped = enrichUiRecordsWithCqr(
      [stalePreEnriched],
      computeCqrModelFingerprint(live),
    )[0]!;
    expect(skipped).toBe(stalePreEnriched);
  });
});
