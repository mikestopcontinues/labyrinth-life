import {
  assert as fcAssert,
  constantFrom,
  double as fcDouble,
  integer as fcInteger,
  property as fcProperty,
  record as fcRecord,
  type Arbitrary,
} from 'fast-check';
import { describe, expect, it } from 'vitest';
import {
  BOARD_AXES,
  buildFullRidgeFeatureSpecs,
  COMMAND_AXES,
  computeFeatureSpecHash,
  CQR_V3_DENSE_FEATURE_SPECS,
  DECK_EXHAUSTION_AXES,
  evaluateCqrFeatureBundle,
  evaluateCqrRuleset,
  exceedanceFromCalibratedQuantiles,
  FRESH_HEX_AXES,
  GOAL_SWAP_AXES,
  HAZARD_MOVE_AXES,
  HAZARDS_AXES,
  KNOW_HOW_OVERRIDE_AXES,
  LUCK_AXES,
  MOVE_STEPS_AXES,
  normalizeStrictRulesetAxes,
  parseAndValidateCqrModelV3,
  POWER_USE_AXES,
  predictFlatGbdtEnsemble,
  predictVoterArrivalShares6,
  projectRulesetToCqrInputs,
  resolveEffectiveKnowHowMode,
  resolveHazardChannels,
  SANCTUARY_MODE_AXES,
  SANCTUARY_SLOT_AXES,
  TURN_ORDER_AXES,
  VOID_RULE_AXES,
  type FlatGbdtEnsemble,
  type RawRulesetAxesInput,
  type RulesetAudienceSummaryInput,
  type RulesetSummaryTelemetryInput,
  type SerializedBggCqrModelV3,
  type SerializedRidgeWeights,
} from './index';
import {
  buildBggTransferPoolV3,
  deriveFranchiseKey,
  fitCombinedReviewAndBipartiteArrival,
  fitSignConstrainedWeightedRidge,
  parseBggDetailedCsv,
  parsePythonStringList,
  supplementToRawGame,
  trainAndAuditBggCqrV3,
  type BggTransferPoolRecordV3,
  type RawBggCatalogGame,
} from './train';

function makeZeroRidge(intercept: number, len: number): SerializedRidgeWeights {
  return {
    intercept,
    means: Array.from<number>({ length: len }).fill(0),
    sds: Array.from<number>({ length: len }).fill(1),
    betaStd: Array.from<number>({ length: len }).fill(0),
  };
}

export function buildDeterministicTestCqrModelV3(): SerializedBggCqrModelV3 {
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
  const fullSpecs = buildFullRidgeFeatureSpecs(selectedTags);
  const featureNames = fullSpecs.map((s) => s.name);
  const featureSpecHash = computeFeatureSpecHash(fullSpecs);
  const p = fullSpecs.length;

  const betaStd = fullSpecs.map((s) => {
    if (s.name === 'agency_control') return 0.14;
    if (s.name === 'brisk_pacing') return 0.08;
    if (s.name === 'living_spatial_map') return 0.07;
    if (s.name === 'community_2to4_approval') return 0.06;
    if (s.name === 'community_5to6_approval') return 0.05;
    if (s.name === 'craft_visual_presence') return 0.05;
    if (s.name === 'ergonomic_legibility') return 0.06;
    if (s.name === 'arbitrary_chaos_risk') return -0.09;
    if (s.name === 'stall_ap_lockout_risk') return -0.11;
    if (s.name === 'scale_overclaim') return -0.05;
    if (s.name.startsWith('in_box_best_')) return 0.025;
    if (s.name.startsWith('in_box_not_rec_excess_')) return -0.035;
    return 0;
  });

  const fullMultRidge: SerializedRidgeWeights = {
    intercept: 7.45,
    means: Array.from<number>({ length: p }).fill(0.5),
    sds: Array.from<number>({ length: p }).fill(0.25),
    betaStd,
  };

  const denseLen = CQR_V3_DENSE_FEATURE_SPECS.length;
  const xtLen = 1 + denseLen + 6;

  const flatGbdt: FlatGbdtEnsemble = {
    learningRate: 0.06,
    baseValues: [0, 0],
    bagTreeOffsets: [0, 1, 2],
    treeRoots: [0, 3],
    // Tree 0: split on feature 0 (`splinePred <= 7.35`), left=-0.10, right=+0.08
    // Tree 1: split on feature 13 (`agency_control <= 0.60`), left=-0.06, right=+0.05
    nodeFeature: [0, -1, -1, 13, -1, -1],
    nodeRight: [2, 0, 0, 5, 0, 0],
    nodeVal: [7.35, -0.1, 0.08, 0.6, -0.06, 0.05],
  };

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
    cvRmse: 0.37,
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
      ruleClutterBeta: -0.38,
      flatToothlessBeta: -0.82,
      takeThatMeanBeta: -0.11,
      visualPraiseBeta: 0.27,
      agencyComboBeta: 0.09,
      goodChaosFunBeta: 0.34,
      baselineApRate: 0.08,
      baselineChaosRate: 0.11,
      baselineClutterRate: 0.07,
      baselineFlatRate: 0.03,
      baselineMeanTakeThatRate: 0.17,
    },
    fullMultRidge,
    fullResidualGbdt: flatGbdt,
    residualQ05Head: makeQHead(-0.56),
    residualQ10Head: makeQHead(-0.43),
    residualQ50Head: makeQHead(0.0),
    residualQ90Head: makeQHead(0.44),
    residualQ95Head: makeQHead(0.58),
    fullStddevRidge: makeZeroRidge(1.32, xtLen),
    fullChurnRidge: makeZeroRidge(0.014, xtLen),
  };
}

const arbAxes: Arbitrary<RawRulesetAxesInput> = fcRecord({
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
  know_how_override: constantFrom(...KNOW_HOW_OVERRIDE_AXES),
  deck_exhaustion: constantFrom(...DECK_EXHAUSTION_AXES),
  rules_weight: fcInteger({ min: 1, max: 10 }),
  target_offset: fcInteger({ min: -3, max: 3 }),
});

const arbTelemetry: Arbitrary<RulesetSummaryTelemetryInput> = fcRecord({
  skill: fcDouble({ min: 25, max: 96, noNaN: true }),
  pacing: fcDouble({ min: 40, max: 99, noNaN: true }),
  arc: fcDouble({ min: 40, max: 96, noNaN: true }),
  fairness: fcDouble({ min: 45, max: 98, noNaN: true }),
  turns: fcDouble({ min: 18, max: 85, noNaN: true }),
  p95: fcDouble({ min: 30, max: 150, noNaN: true }),
  sdPct: fcDouble({ min: 0, max: 45, noNaN: true }),
  lossPct: fcDouble({ min: 1, max: 40, noNaN: true }),
  ded: fcDouble({ min: 0, max: 1.5, noNaN: true }),
  vl: fcDouble({ min: 0, max: 1.8, noNaN: true }),
  avgN: fcInteger({ min: 8, max: 180 }),
  scoringRate: fcDouble({ min: 0.25, max: 0.68, noNaN: true }),
});

const arbAudience: Arbitrary<RulesetAudienceSummaryInput> = fcRecord({
  lossAversion: fcDouble({ min: 0.01, max: 0.55, noNaN: true }),
  teachMin: fcDouble({ min: 3.5, max: 9.0, noNaN: true }),
  playTimeMin: fcInteger({ min: 15, max: 65 }),
});

describe('@labyrinth-life/audience CQR v3 contract & metamorphic property invariants', () => {
  const model = buildDeterministicTestCqrModelV3();

  it('validates clean CQR v3 models and rejects wrong-sign weights, hash drift, or bad tree pointers', () => {
    const valid = parseAndValidateCqrModelV3(model);
    expect(valid.ok).toBe(true);

    // 1. Feature hash mismatch
    const badHash = parseAndValidateCqrModelV3({ ...model, featureSpecHash: 'deadbeefdeadbeef' });
    expect(badHash.ok).toBe(false);

    // 2. Monotonicity violation: positive weight on `in_box_not_rec_excess_3p` (`signConstraint === -1`)
    const badNotRecIdx = model.featureNames.indexOf('in_box_not_rec_excess_3p');
    expect(badNotRecIdx).toBeGreaterThan(0);
    const badBetas = [...model.fullMultRidge.betaStd];
    badBetas[badNotRecIdx] = 0.0434; // exact Bug 1 from CQR v2!
    const badSign = parseAndValidateCqrModelV3({
      ...model,
      fullMultRidge: { ...model.fullMultRidge, betaStd: badBetas },
    });
    expect(badSign.ok).toBe(false);
    if (!badSign.ok) {
      expect(badSign.error).toContain('monotonicity violation on "in_box_not_rec_excess_3p"');
    }

    // 3. Monotonicity violation: negative weight on `agency_control` (`signConstraint === 1`)
    const agencyIdx = model.featureNames.indexOf('agency_control');
    const badAgencyBetas = [...model.fullMultRidge.betaStd];
    badAgencyBetas[agencyIdx] = -0.02;
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullMultRidge: { ...model.fullMultRidge, betaStd: badAgencyBetas },
      }).ok,
    ).toBe(false);

    // 4. Out-of-range tree child pointer
    const badTree = parseAndValidateCqrModelV3({
      ...model,
      fullResidualGbdt: {
        ...model.fullResidualGbdt,
        nodeRight: [999, 0, 0, 5, 0, 0],
      },
    });
    expect(badTree.ok).toBe(false);

    // 5. Rejects unknown axis values cleanly without catch-all fallback
    expect(
      normalizeStrictRulesetAxes({
        board: 'open',
        turn_order: 'choice',
        hazards: 'invented-typo-hazard',
        void_rule: 'optional-swap',
        hazard_move: 'stop',
        luck: 'draw2-keep3',
        sanctuary_slot: 'know-how',
        sanctuary_mode: 'self-and-perim',
        command: 'canon3',
      }).ok,
    ).toBe(false);
  });

  it('satisfies exact interval-endpoint calibration and continuous monotonicity on exceedanceFromCalibratedQuantiles', () => {
    const q05 = 6.95;
    const q10 = 7.12;
    const q50 = 7.58;
    const q90 = 8.06;
    const q95 = 8.24;

    expect(exceedanceFromCalibratedQuantiles(q05, q05, q10, q50, q90, q95)).toBeCloseTo(0.95, 4);
    expect(exceedanceFromCalibratedQuantiles(q10, q05, q10, q50, q90, q95)).toBeCloseTo(0.9, 4);
    expect(exceedanceFromCalibratedQuantiles(q50, q05, q10, q50, q90, q95)).toBeCloseTo(0.5, 4);
    expect(exceedanceFromCalibratedQuantiles(q90, q05, q10, q50, q90, q95)).toBeCloseTo(0.1, 4);
    expect(exceedanceFromCalibratedQuantiles(q95, q05, q10, q50, q90, q95)).toBeCloseTo(0.05, 4);

    // Verify continuity across median (zero split-normal cliff!)
    const leftEps = exceedanceFromCalibratedQuantiles(q50 - 1e-5, q05, q10, q50, q90, q95);
    const rightEps = exceedanceFromCalibratedQuantiles(q50 + 1e-5, q05, q10, q50, q90, q95);
    expect(Math.abs(leftEps - rightEps)).toBeLessThan(1e-3);
  });

  it('enforces directional monotonicity, interval nesting, and empirical v10 rule rankings across 150 fast-check draws', async () => {
    await fcAssert(
      fcProperty(arbAxes, arbTelemetry, arbAudience, (axes, ai, aud) => {
        const baseRes = evaluateCqrRuleset(model, axes, ai, aud, {
          isSurrogate: false,
          avgN: ai.avgN,
        });
        expect(baseRes.ok).toBe(true);
        if (!baseRes.ok) return;
        const base = baseRes.value;

        // 1. Strict interval nesting & probability ordering
        expect(base.cqr90[0]).toBeLessThan(base.cqr80[0]);
        expect(base.cqr80[0]).toBeLessThan(base.cqrMedianBgg);
        expect(base.cqrMedianBgg).toBeLessThan(base.cqr80[1]);
        expect(base.cqr80[1]).toBeLessThan(base.cqr90[1]);
        expect(base.probBgg750).toBeGreaterThanOrEqual(base.probBgg785);

        // 2. Worse sudden-death rate must NEVER increase cqrBgg
        const worseSd = evaluateCqrRuleset(
          model,
          axes,
          { ...ai, sdPct: Math.min(95, ai.sdPct + 25) },
          aud,
          { isSurrogate: false, avgN: ai.avgN },
        );
        if (worseSd.ok) {
          expect(worseSd.value.cqrBgg).toBeLessThanOrEqual(base.cqrBgg + 1e-6);
        }

        // 3. Worse lossPct + lossAversion must NEVER increase cqrBgg
        const worseLoss = evaluateCqrRuleset(
          model,
          axes,
          { ...ai, lossPct: Math.min(85, ai.lossPct + 20) },
          { ...aud, lossAversion: Math.min(0.95, aud.lossAversion + 0.25) },
          { isSurrogate: false, avgN: ai.avgN },
        );
        if (worseLoss.ok) {
          expect(worseLoss.value.cqrBgg).toBeLessThanOrEqual(base.cqrBgg + 1e-6);
        }

        // 4. Higher tactical skill must NEVER decrease cqrBgg
        const betterSkill = evaluateCqrRuleset(
          model,
          axes,
          { ...ai, skill: Math.min(99, ai.skill + 15) },
          aud,
          { isSurrogate: false, avgN: ai.avgN },
        );
        if (betterSkill.ok) {
          expect(betterSkill.value.cqrBgg).toBeGreaterThanOrEqual(base.cqrBgg - 1e-6);
        }

        // 5. Surrogate (0 games) must have strictly wider 90% CQR interval than 120-game measured config
        const meas120 = evaluateCqrRuleset(model, axes, ai, aud, { isSurrogate: false, avgN: 120 });
        const surr0 = evaluateCqrRuleset(model, axes, ai, aud, { isSurrogate: true, avgN: 0 });
        if (meas120.ok && surr0.ok) {
          const wMeas = meas120.value.cqr90[1] - meas120.value.cqr90[0];
          const wSurr = surr0.value.cqr90[1] - surr0.value.cqr90[0];
          expect(wSurr).toBeGreaterThan(wMeas);
        }
      }),
      { numRuns: 150 },
    );

    // Verify Draw2Pick1 beats BlindTop and Crossroads3 holding telemetry constant under optional-swap
    const refAi: RulesetSummaryTelemetryInput = {
      skill: 85,
      pacing: 95,
      arc: 84,
      fairness: 90,
      turns: 35,
      p95: 58,
      sdPct: 0.5,
      lossPct: 9.5,
      ded: 0,
      vl: 0.4,
      avgN: 80,
      scoringRate: 0.53,
    };
    const refAud: RulesetAudienceSummaryInput = {
      lossAversion: 0.05,
      teachMin: 5.5,
      playTimeMin: 25,
    };
    const baseAxes: RawRulesetAxesInput = {
      board: 'open',
      turn_order: 'choice',
      hazards: 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'ricochet-walls-stop-void',
      luck: 'draw2-keep3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      command: 'canon3',
      fresh_hex: 'once-per-turn',
      power_use: 'optional',
      move_steps: '5',
    };
    const d2p1 = evaluateCqrRuleset(
      model,
      { ...baseAxes, goal_swap: 'draw2-pick1' },
      refAi,
      refAud,
    );
    const xroads = evaluateCqrRuleset(
      model,
      { ...baseAxes, goal_swap: 'crossroads3' },
      refAi,
      refAud,
    );
    const optFresh = evaluateCqrRuleset(
      model,
      { ...baseAxes, fresh_hex: 'once-per-turn' },
      refAi,
      refAud,
    );
    const exclStart = evaluateCqrRuleset(
      model,
      { ...baseAxes, fresh_hex: 'exclude-turn-start' },
      refAi,
      refAud,
    );
    expect(d2p1.ok && xroads.ok && optFresh.ok && exclStart.ok).toBe(true);
    if (d2p1.ok && xroads.ok && optFresh.ok && exclStart.ok) {
      expect(d2p1.value.cqrBgg).toBeGreaterThan(xroads.value.cqrBgg);
      expect(optFresh.value.cqrBgg).toBeGreaterThan(exclStart.value.cqrBgg);
    }
  });

  it('trains CQR v3 end-to-end without flipping 3P/5P NotRec weights positive even when 2P-only duels rate 8.2+', () => {
    // Construct a synthetic catalog where 2P-only duels rate 8.25 (the exact confounder that broke CQR v2!)
    const pool: BggTransferPoolRecordV3[] = [];
    for (let i = 0; i < 84; i++) {
      const is2PDuel = i % 4 === 0;
      const u1 = ((i * 17) % 31) / 30;
      const u2 = ((i * 23) % 29) / 28;
      const bad3P = !is2PDuel && i % 3 === 0;
      const agency = 0.3 + 0.65 * u1;
      const chaos = 0.05 + 0.6 * (1 - u2);
      const stall = 0.05 + 0.6 * (1 - u1);
      const trueRating =
        (is2PDuel ? 8.15 : 6.2) + 1.1 * agency - 0.55 * chaos - 0.5 * stall - (bad3P ? 0.45 : 0);

      const bundle = projectRulesetToCqrInputs(
        {
          board: i % 2 === 0 ? 'open' : 'pm9',
          turn_order: u1 > 0.5 ? 'choice' : 'move-first',
          move_steps: '5',
          power_use: 'optional',
          hazards: u1 > 0.2 ? 'physical-only' : 'zero-stakes',
          void_rule: 'optional-swap',
          goal_swap: 'draw2-pick1',
          fresh_hex: 'once-per-turn',
          hazard_move: 'stop',
          luck: 'draw2-keep3',
          sanctuary_slot: 'know-how',
          sanctuary_mode: 'self-and-perim',
          command: 'canon3',
          rules_weight: 5,
          know_how_override: 'default',
          deck_exhaustion: 'reshuffle',
          target_offset: 0,
        },
        {
          skill: 35 + 60 * u1,
          pacing: 55 + 40 * u2,
          arc: 75,
          fairness: 85,
          turns: 28 + 30 * (1 - u2),
          p95: 60,
          sdPct: 20 * (1 - u1),
          lossPct: 10,
          ded: 0,
          vl: 0.3,
          avgN: 60,
        },
        { lossAversion: 0.06, teachMin: 5.5, playTimeMin: 26 },
      );

      // Override seatCurve18 for 2P-only duels vs bad-3P multiplayer games
      const seatCurve18 = is2PDuel
        ? [0, 1, 0, 0, 0, 0, 0, 0.82, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        : [
            0,
            1,
            1,
            1,
            1,
            1,
            0,
            0.25,
            bad3P ? 0.04 : 0.48,
            0.45,
            0.22,
            0.1,
            0,
            0.05,
            bad3P ? 0.58 : 0.0,
            0.02,
            0.12,
            0.28,
          ];

      pool.push({
        id: 5000 + i,
        name: is2PDuel ? `Prestige Duel ${String(i)}` : `Multiplayer Maze ${String(i)}`,
        franchiseKey: `fran-${String(Math.floor(i / 2))}`,
        yearPublished: 2016 + (i % 9),
        minAge: 10,
        usersRated: 900 + i * 50,
        sampleWeight: 1.3,
        actualBggRating: Math.round(trueRating * 10_000) / 10_000,
        actualVoterStddev: 1.3,
        actualChurnRate: 0.02,
        isTargetEnvelope: !is2PDuel,
        design: {
          ...bundle.design,
          maxPlayers: is2PDuel ? 2 : 6,
          agencyControl: agency,
          arbitraryChaosRisk: chaos,
          stallApLockoutRisk: stall,
        },
        selection: bundle.selection,
        seatCurve18,
        graphAndTime6: bundle.graphAndTime6,
        exAnteTags: bundle.activeTags,
        designers: [`Designer ${String(i % 12)}`],
        publishers: [`Publisher ${String(i % 10)}`],
        artists: [`Artist ${String(i % 14)}`],
      });
    }

    const reviews = pool.flatMap((g, idx) =>
      Array.from({ length: 6 }, (_, uIdx) => ({
        u: `u-${String((idx + uIdx) % 15)}`,
        g: g.id,
        r: Math.max(2, Math.min(9.5, g.actualBggRating + (uIdx % 2 === 0 ? -0.5 : 0.35))),
        c:
          uIdx % 2 === 0
            ? 'Too much downtime and analysis paralysis slowed down our game session.'
            : 'Clever tactical multi-use card combo decisions and gorgeous minimalist graphic design.',
      })),
    );

    const combinedRes = fitCombinedReviewAndBipartiteArrival({
      reviewRows: reviews,
      transferPool: pool,
    });
    expect(combinedRes.ok).toBe(true);
    if (!combinedRes.ok) return;
    const combinedAnalysis = combinedRes.value;
    expect(combinedAnalysis.clusteredRepeatUsers).toBeGreaterThan(5);
    expect(combinedAnalysis.withinGameReviewModel.apDowntimeBeta).toBeLessThan(0);
    expect(combinedAnalysis.withinGameReviewModel.visualPraiseBeta).toBeGreaterThan(0);

    const trainRes = trainAndAuditBggCqrV3({
      transferPool: pool,
      combinedAnalysis,
      kFolds: 4,
      nBags: 2,
      nQuantileBags: 1,
      generatedAt: '2026-12-23T00:00:00.000Z',
    });
    expect(trainRes.ok).toBe(true);
    if (!trainRes.ok) return;
    const { model: trained, report, outOfFoldPredsById, foldOfTargetIndex } = trainRes;

    const validation = parseAndValidateCqrModelV3(trained);
    expect(validation.ok).toBe(true);
    const notRec3Idx = trained.featureNames.indexOf('in_box_not_rec_excess_3p');
    const chaosIdx = trained.featureNames.indexOf('arbitrary_chaos_risk');
    expect(trained.fullMultRidge.betaStd[notRec3Idx]!).toBeLessThanOrEqual(0);
    expect(trained.fullMultRidge.betaStd[chaosIdx]!).toBeLessThanOrEqual(0);
    expect(report.groupedCvBenchmarks.at(-1)!.pearsonR).toBeGreaterThan(0.75);

    // Hermetic zero-leakage proof: adding +2.5 BGG points to EVERY label in outer fold 0
    // must NOT alter a single outer-fold-0 OOF prediction by even 1e-12!
    const targetRecords = pool.filter((g) => g.isTargetEnvelope);
    const fold0TargetIds = new Set(
      targetRecords.filter((_, tIdx) => foldOfTargetIndex[tIdx] === 0).map((g) => g.id),
    );
    expect(fold0TargetIds.size).toBeGreaterThan(3);

    const perturbedPool = pool.map((g) =>
      fold0TargetIds.has(g.id)
        ? { ...g, actualBggRating: Math.min(9.9, g.actualBggRating + 2.5) }
        : g,
    );
    const perturbedRes = trainAndAuditBggCqrV3({
      transferPool: perturbedPool,
      combinedAnalysis,
      kFolds: 4,
      nBags: 2,
      nQuantileBags: 1,
      generatedAt: '2026-12-23T00:00:00.000Z',
    });
    expect(perturbedRes.ok).toBe(true);
    if (perturbedRes.ok) {
      for (const id of fold0TargetIds) {
        expect(perturbedRes.outOfFoldPredsById.get(id)).toBe(outOfFoldPredsById.get(id));
      }
    }
  });

  it('absorbs pure between-game commenter differences via FWL centering and rejects insufficient comment streams', () => {
    const emptyRes = fitCombinedReviewAndBipartiteArrival({
      reviewRows: [],
      transferPool: [],
    });
    expect(emptyRes.ok).toBe(false);

    // Exact Critic #3 reproduction: 2 games with catalog average 7.0, 20 comments each.
    // Every commenter on Game 1 rates 8.0 and mentions downtime; every commenter on Game 2 rates 6.0 and never mentions downtime.
    // Zero within-game variation => FWL must estimate beta = 0, tStat = 0!
    const twoGameReviews = [
      ...Array.from({ length: 20 }, (_, i) => ({
        u: `g1-u${String(i)}`,
        g: 1001,
        r: 8.0,
        c: 'Terrible downtime and analysis paralysis dragged out the whole session.',
      })),
      ...Array.from({ length: 20 }, (_, i) => ({
        u: `g2-u${String(i)}`,
        g: 1002,
        r: 6.0,
        c: 'We played this game on Tuesday night with four players around the table.',
      })),
    ];
    const fwlRes = fitCombinedReviewAndBipartiteArrival({
      reviewRows: twoGameReviews,
      transferPool: [],
      minSubstantiveComments: 25,
    });
    expect(fwlRes.ok).toBe(true);
    if (fwlRes.ok) {
      expect(fwlRes.value.withinGameReviewModel.apDowntimeBeta).toBe(0);
      const apCoef = fwlRes.value.coefficients.find((c) => c.aspect === 'ap_downtime')!;
      expect(apCoef.betaPts).toBe(0);
      expect(apCoef.tStat).toBe(0);
    }
  });

  it('parses RFC-4180 CSV quotes/newlines and enforces sign constraints in coordinate descent', () => {
    const csv = [
      'id,type,name,yearpublished,minplayers,maxplayers,playingtime,minplaytime,maxplaytime,minage,usersrated,average,bayesaverage,stddev,owned,trading,wishing,numcomments,averageweight,boardgamecategory,boardgamemechanic,boardgamefamily,boardgamepublisher,boardgamedesigner,boardgameartist,boardgameimplementation,boardgamecompilation,boardgameintegration,alternate,description,Abstract Game Rank,Party Game Rank,suggested_num_players,suggested_language_dependence',
      "101,boardgame,\"Test Maze: \"\"Deluxe\"\"\",2021,2,5,30,25,35,10,1200,7.55,7.10,1.25,2000,30,400,250,1.95,\"['Maze', 'Card Game']\",\"['Hexagon Grid', 'Multi-Use Cards', 'Tile Placement']\",\"['Components: Hexagonal Tiles']\",\"['CMYK']\",\"['Jane Doe']\",\"['John Art']\",[], [], [],[],\"A rotating\nlabyrinth game.\",120,Not Ranked,\"{'@numplayers': '3', 'result': [{'@value': 'Best', '@numvotes': '20'}, {'@value': 'Recommended', '@numvotes': '10'}, {'@value': 'Not Recommended', '@numvotes': '2'}]}\",\"{'@value': 'Some necessary text', '@numvotes': '10'}\"",
    ].join('\n');
    const parsed = parseBggDetailedCsv(csv);
    expect(parsed).toHaveLength(1);
    expect(parsed[0]!.name).toBe('Test Maze: "Deluxe"');
    const poolFromCsv = buildBggTransferPoolV3(parsed);
    expect(poolFromCsv).toHaveLength(1);
    expect(poolFromCsv[0]!.isTargetEnvelope).toBe(true);

    // Direct sign-constrained Ridge check where unconstrained correlation is positive (+0.9) but signConstraint=-1 forces <= 0
    const ridge = fitSignConstrainedWeightedRidge(
      [[0], [1], [2], [3]],
      [1, 2, 3, 4],
      [1, 1, 1, 1],
      0.5,
      [-1],
    );
    expect(ridge.betaStd[0]).toBe(0);
  });

  it('exercises all axis validation failures, model schema/tree edge cases, and BGG catalog taxonomy branches', () => {
    const validRaw: RawRulesetAxesInput = {
      board: 'open',
      turn_order: 'choice',
      hazards: 'physical-only',
      void_rule: 'optional-swap',
      hazard_move: 'stop',
      luck: 'draw2-keep3',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-perim',
      command: 'canon3',
    };

    // Exercise default filling for omitted optional axes & NaN fallbacks
    const defaultsRes = normalizeStrictRulesetAxes({
      ...validRaw,
      sanctuary_mode: '',
      know_how_override: '',
      rules_weight: Number.NaN,
    });
    expect(defaultsRes.ok).toBe(true);
    if (defaultsRes.ok) {
      expect(defaultsRes.value.move_steps).toBe('5');
      expect(defaultsRes.value.power_use).toBe('mandatory');
      expect(defaultsRes.value.goal_swap).toBe('blind-top');
      expect(defaultsRes.value.fresh_hex).toBe('off');
      expect(defaultsRes.value.sanctuary_mode).toBe('none');
      expect(defaultsRes.value.know_how_override).toBe('default');
      expect(defaultsRes.value.deck_exhaustion).toBe('reshuffle');
      expect(defaultsRes.value.rules_weight).toBe(5);
      expect(defaultsRes.value.target_offset).toBe(0);
    }

    // Exercise every single invalid-axis rejection branch
    const enumKeys: Array<keyof RawRulesetAxesInput> = [
      'board',
      'turn_order',
      'move_steps',
      'power_use',
      'hazards',
      'void_rule',
      'goal_swap',
      'fresh_hex',
      'hazard_move',
      'luck',
      'sanctuary_slot',
      'sanctuary_mode',
      'command',
      'know_how_override',
      'deck_exhaustion',
    ];
    for (const key of enumKeys) {
      const bad = normalizeStrictRulesetAxes({ ...validRaw, [key]: 'bad-enum-val' });
      expect(bad.ok).toBe(false);
    }

    for (const h of HAZARDS_AXES) {
      const ch = resolveHazardChannels(h);
      expect(ch.negMismatch + ch.negDeadEnd + ch.negVoid).toBeGreaterThanOrEqual(0);
    }
    for (const slot of SANCTUARY_SLOT_AXES) {
      for (const kh of KNOW_HOW_OVERRIDE_AXES) {
        expect(['sanctuary', 'remove-only', 'remove-and-draw']).toContain(
          resolveEffectiveKnowHowMode(slot, kh),
        );
      }
    }

    // Exercise model validation error arms and prediction options
    expect(parseAndValidateCqrModelV3(null).ok).toBe(false);
    expect(parseAndValidateCqrModelV3({ ...model, version: 2 }).ok).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        featureNames: model.featureNames.slice(0, -1),
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        featureNames: ['wrong_col_0', ...model.featureNames.slice(1)],
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullMultRidge: {
          ...model.fullMultRidge,
          betaStd: model.fullMultRidge.betaStd.slice(0, 5),
        },
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullResidualGbdt: {
          ...model.fullResidualGbdt,
          nodeRight: [2],
        },
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullResidualGbdt: {
          ...model.fullResidualGbdt,
          nodeFeature: [9999, -1, -1, 13, -1, -1],
        },
      }).ok,
    ).toBe(false);
    // Reject invalid treeRoots (-1), missing voterArrivalHeads, non-positive Ridge sds, and non-monotone GBDT leaves
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullResidualGbdt: {
          ...model.fullResidualGbdt,
          treeRoots: [-1, 3],
        },
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        voterArrivalHeads: [],
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullStddevRidge: {
          ...model.fullStddevRidge,
          sds: [0, ...model.fullStddevRidge.sds.slice(1)],
        },
      }).ok,
    ).toBe(false);
    expect(
      parseAndValidateCqrModelV3({
        ...model,
        fullResidualGbdt: {
          ...model.fullResidualGbdt,
          // Violate +1 monotonicity on feature 0 (`splinePred`): leftLeaf (+0.20) > rightLeaf (-0.10)
          nodeVal: [7.35, 0.2, -0.1, 0.6, -0.06, 0.05],
        },
      }).ok,
    ).toBe(false);

    // Tail exceedance (< Q05 and > Q95), empty/1-bag GBDT, fallback arrival, and feature bundle options
    expect(exceedanceFromCalibratedQuantiles(5.8, 6.8, 7.0, 7.5, 8.0, 8.2)).toBeGreaterThan(0.95);
    expect(exceedanceFromCalibratedQuantiles(9.1, 6.8, 7.0, 7.5, 8.0, 8.2)).toBeLessThan(0.05);
    expect(
      predictFlatGbdtEnsemble(
        {
          learningRate: 0.1,
          baseValues: [],
          bagTreeOffsets: [0],
          treeRoots: [],
          nodeFeature: [],
          nodeRight: [],
          nodeVal: [],
        },
        [],
      ),
    ).toEqual({ mean: 0, sd: 0 });
    expect(
      predictFlatGbdtEnsemble(
        {
          learningRate: 0.1,
          baseValues: [0.5],
          bagTreeOffsets: [0, 1],
          treeRoots: [0],
          nodeFeature: [-1],
          nodeRight: [0],
          nodeVal: [1.0],
        },
        [],
      ),
    ).toEqual({ mean: 0.6, sd: 0 });
    const arrivalShares = predictVoterArrivalShares6(
      model.voterArrivalHeads,
      Array.from<number>({ length: CQR_V3_DENSE_FEATURE_SPECS.length }).fill(0),
    );
    expect(arrivalShares).toHaveLength(6);
    expect(arrivalShares.reduce((a, b) => a + b, 0)).toBeCloseTo(1.0, 5);

    if (defaultsRes.ok) {
      const bundle = projectRulesetToCqrInputs(
        defaultsRes.value,
        {
          skill: 80,
          pacing: 82,
          arc: 80,
          fairness: 85,
          turns: 36,
          p95: 58,
          sdPct: 4,
          lossPct: 12,
          ded: 0.5,
          vl: 0.3,
          avgN: 40,
        },
        { lossAversion: 0.1 },
      );
      const noExec = evaluateCqrFeatureBundle(model, bundle, { includeExecution: false });
      expect(noExec.cqrExecDelta).toBe(0);
      const ciSurr = evaluateCqrFeatureBundle(model, bundle, {
        uncertainty: {
          isSurrogate: true,
          surrogateBggCi90: [6.7, 7.9],
          includeBridgeEpistemicSd: false,
        },
      });
      expect(ciSurr.cqr90[1] - ciSurr.cqr90[0]).toBeGreaterThan(noExec.cqr90[1] - noExec.cqr90[0]);
    }
    expect(
      evaluateCqrRuleset(
        model,
        { ...validRaw, command: 'bad' },
        {
          skill: 70,
          pacing: 80,
          arc: 75,
          fairness: 80,
          turns: 35,
          p95: 60,
          sdPct: 2,
          lossPct: 10,
          ded: 0,
          vl: 0.2,
          avgN: 20,
        },
        { lossAversion: 0.08 },
      ).ok,
    ).toBe(false);

    // Exercise Python list parser, empty/filtered CSV rows, supplement conversion, and catalog taxonomy branches
    expect(parsePythonStringList('not-a-list')).toEqual([]);
    expect(parsePythonStringList('[]')).toEqual([]);
    expect(parsePythonStringList('[\'O\\\'Brien\', "A\\"B"]')).toEqual(["O'Brien", 'A"B']);
    expect(parseBggDetailedCsv('')).toEqual([]);
    // Reject CSV missing required `average` column instead of emitting actualBggRating = 0
    expect(
      parseBggDetailedCsv('id,type,name,usersrated,numcomments\n101,boardgame,MissingAvg,1200,300'),
    ).toEqual([]);
    expect(deriveFranchiseKey('Carcassonne: Big Box', ['Game: Carcassonne'])).toBe('carcassonne');
    expect(deriveFranchiseKey('War of the Ring (Second Edition)', [])).toBe('war');

    const csvFiltered = [
      'id,type,name,yearpublished,minplayers,maxplayers,playingtime,minplaytime,maxplaytime,minage,usersrated,average,bayesaverage,stddev,owned,trading,wishing,numcomments,averageweight,boardgamecategory,boardgamemechanic,boardgamefamily,boardgamepublisher,boardgamedesigner,boardgameartist,boardgameimplementation,boardgamecompilation,boardgameintegration,alternate,description,Abstract Game Rank,Party Game Rank,suggested_num_players,suggested_language_dependence',
      '201,boardgameexpansion,Skip Exp,2020,2,4,30,30,30,10,900,7.5,7.0,1.2,1000,10,100,200,2.0,[],[],[],[],[],[],[],[],[],[],desc,Not Ranked,Not Ranked,,',
      '202,boardgame,Too Few Votes,2020,2,4,30,30,30,10,120,7.5,7.0,1.2,1000,10,100,40,2.0,[],[],[],[],[],[],[],[],[],[],desc,Not Ranked,Not Ranked,,',
      '203,boardgame,Base Exp Cat,2020,2,4,30,30,30,10,900,7.5,7.0,1.2,1000,10,100,200,2.0,"[\'Expansion for Base-game\']",[],[],[],[],[],[],[],[],[],desc,Not Ranked,Not Ranked,,',
      "822,boardgame,Carcassonne Peace,2000,2,5,0,30,45,7,15000,7.42,7.31,1.3,30000,500,2000,3000,1.90,\"['City Building']\",\"['Tile Placement', 'Area Majority / Influence']\",\"['Game: Carcassonne', 'Components: Wooden pieces & boards']\",\"['Hans im Gluck']\",\"['(Uncredited)']\",\"['(Uncredited)']\",[],[],[],\"['Indigo']\",peaceful tiles,Not Ranked,Not Ranked,,",
    ].join('\r\n');
    const parsedCsv = parseBggDetailedCsv(csvFiltered);
    expect(parsedCsv).toHaveLength(1);
    expect(parsedCsv[0]!.playingTime).toBe(45);

    const supp = supplementToRawGame({
      id: 901,
      name: 'Marvel Game System: Collector Edition',
      yearPublished: 2024,
      minPlayers: 2,
      maxPlayers: 6,
      playingTime: 30,
      averageWeight: 1.45,
      averageRating: 7.7,
      bayesAverage: 6.9,
      stddev: 0,
      usersRated: 340,
      numComments: 150,
      owned: 800,
      trading: 25,
      wishing: 300,
      abstractRanked: false,
      partyRanked: true,
      description: 'An ironic parody satire where players change the rules and shift corridors.',
      alternates: [],
      categories: ['Humor', 'Collectible Components', 'Fighting', 'Bluffing'],
      mechanics: [
        'Simultaneous Action Selection',
        'Ladder Climbing',
        'Open Drafting',
        'Betting and Bluffing',
        'Variable Player Powers',
        'Chaining',
        'Follow',
        'Score-and-Reset Game',
        'Sudden Death Ending',
        'Map Reduction',
        'Hexagon Grid',
        'Take That',
      ],
      families: [
        'Crowdfunding: Kickstarter',
        'Components: Unique Game',
        'Collectible: Living Card Game',
      ],
      publishers: ['Oink Games'],
      fetchedAt: '2026-12-23T00:00:00.000Z',
      source: 'test',
    });

    const diverseCatalog: RawBggCatalogGame[] = [
      ...parsedCsv,
      supp,
      // Rejected wargame & rejected low-votes
      {
        ...supp,
        id: 902,
        categories: ['Wargame'],
      },
      {
        ...supp,
        id: 903,
        usersRated: 50,
      },
      // Pure co-op puzzle solitaire
      {
        ...supp,
        id: 904,
        name: 'Cozy Animal Puzzle',
        yearPublished: 2019,
        usersRated: 1500,
        averageWeight: 1.8,
        playingTime: 35,
        categories: ['Puzzle', 'Animals'],
        mechanics: [
          'Cooperative Game',
          'Solo / Solitaire Game',
          'Pattern Building',
          'Connections',
          'Grid Movement',
        ],
        families: ['Players: Solitaire Games', 'Mechanism: Connection'],
        publishers: ['Flatout Games'],
        designers: ['Alice'],
        artists: ['Bob'],
      },
      // Chaotic roll-and-move dice take-that kids party elimination game
      {
        ...supp,
        id: 905,
        name: 'Roll Eliminate Party',
        yearPublished: 1985,
        usersRated: 900,
        averageWeight: 1.15,
        playingTime: 60,
        maxPlayers: 8,
        categories: ["Children's Game", 'Party Game', 'Racing'],
        mechanics: [
          'Roll / Spin and Move',
          'Dice Rolling',
          'Take That',
          'Player Elimination',
          'Lose a Turn',
          'Real-Time',
          'Slide / Push',
        ],
        families: [],
        publishers: ['(Self-Published)'],
        suggestedLanguageDependenceRaw:
          "{'@value': 'Extensive use of text', '@numvotes': '12'}, {'@value': 'Unplayable in another language', '@numvotes': '4'}",
      },
      // Heavy 6P modular board card trading game + sterile abstract expectation clash
      {
        ...supp,
        id: 906,
        name: 'Heavy Modular Grid',
        yearPublished: 2015,
        usersRated: 1200,
        averageWeight: 2.85,
        playingTime: 80,
        minPlayers: 2,
        maxPlayers: 6,
        abstractRanked: true,
        partyRanked: false,
        categories: ['Abstract Strategy'],
        mechanics: [
          'Modular Board',
          'Grid Movement',
          'Multi-Use Cards',
          'Trading',
          'Cooperative Game',
          'Traitor Game',
          'Take That',
          'Programmed Movement',
        ],
        families: [],
        publishers: ['Generic Pub'],
        implementations: ['Old Game'],
        compilations: ['Comp'],
        integrations: ['Int1', 'Int2'],
        suggestedNumPlayersRaw:
          "{'@numplayers': '2', 'result': [{'@value': 'Best', '@numvotes': '30'}, {'@value': 'Recommended', '@numvotes': '15'}, {'@value': 'Not Recommended', '@numvotes': '2'}]}, {'@numplayers': '6', 'result': [{'@value': 'Best', '@numvotes': '1'}, {'@value': 'Recommended', '@numvotes': '2'}, {'@value': 'Not Recommended', '@numvotes': '28'}]}",
        suggestedLanguageDependenceRaw: "{'@value': 'No necessary in-game text', '@numvotes': '1'}",
      },
    ];

    const builtPool = buildBggTransferPoolV3(diverseCatalog);
    expect(builtPool.length).toBe(5);
    const sterileRec = builtPool.find((g) => g.id === 906)!;
    expect(sterileRec.design.sterileNamelessAbstract).toBe(1);
    expect(sterileRec.design.scaleOverclaim).toBeGreaterThan(0.5);
    const marvelRec = builtPool.find((g) => g.id === 901)!;
    expect(marvelRec.selection.isLicensedMajorIp).toBe(1);
    expect(marvelRec.selection.isMetaSystemUmbrella).toBe(1);
    expect(marvelRec.selection.isCollectibleOrLcg).toBe(1);
    expect(marvelRec.selection.isSequelOrCollector).toBe(1);
  });
});
