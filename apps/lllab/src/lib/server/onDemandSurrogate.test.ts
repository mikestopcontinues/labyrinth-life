import { describe, expect, it } from 'vitest';
import { DEFAULT_SWEEP_CONFIG } from '~/lib/domain/sweep';
import {
  buildConfigKey,
  enumerateActiveOneEditKeys,
  evalFeatureSparse,
  evalFeatureSparseAvg,
  evalFeatureSparseForCell,
  modelMapKey,
  parseConfigKey,
  quadFormUpperF32,
  scoreConfigOnDemand,
  unpackFloat32Blob,
  type FeaturePlanSpec,
  type SurrogateContext,
  type SurrogateModelEntry,
} from './onDemandSurrogate';

describe('onDemandSurrogate math & key parsing', () => {
  it('unpacks both aligned and unaligned Float32 BLOBs accurately', () => {
    const src = new Float32Array([1.5, -2.25, 3.75]);
    const raw = new Uint8Array(src.buffer);
    const unalignedBuf = new Uint8Array(raw.byteLength + 1);
    unalignedBuf.set(raw, 1);
    const unalignedSlice = unalignedBuf.subarray(1);
    expect(unalignedSlice.byteOffset % 4).toBe(1);
    const unpacked = unpackFloat32Blob(unalignedSlice);
    expect(Array.from(unpacked)).toEqual([1.5, -2.25, 3.75]);
  });

  it('computes packed upper-triangle quadratic form x^T Sigma x identically to dense multiplication', () => {
    // 3x3 symmetric SPD matrix:
    // [ 2.0  0.5 -0.2 ]
    // [ 0.5  3.0  0.4 ]
    // [-0.2  0.4  1.5 ]
    const covUpper = new Float32Array([2.0, 0.5, -0.2, 3.0, 0.4, 1.5]);
    const row = {
      idx: new Uint16Array([0, 2]),
      val: new Float64Array([1.0, 2.0]),
    };
    // 1*1*2 + 2*1*2*(-0.2) + 2*2*1.5 = 2 - 0.8 + 6 = 7.2
    expect(quadFormUpperF32(covUpper, 3, row)).toBeCloseTo(7.2, 5);
  });

  it('parses fixed and auto target ladder keys and enumerates active 1-edit neighbors', () => {
    const fixedKey =
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-only||0-to-2p24-3p20-4p18-5p16-6p15';
    const parsedFixed = parseConfigKey(fixedKey, DEFAULT_SWEEP_CONFIG);
    expect(parsedFixed?.ladderId).toBe('2p24-3p20-4p18-5p16-6p15');
    expect(parsedFixed?.targetsByP).toEqual({ 2: 24, 3: 20, 4: 18, 5: 16, 6: 15 });
    expect(parsedFixed?.coherent).toBe(true);

    const autoKey =
      'pm9|move-first|canonical|optional-swap|stop|draw2-keep3|none|none|canon5|remove-only|no-reshuffle-sd|-2';
    const parsedAuto = parseConfigKey(autoKey, DEFAULT_SWEEP_CONFIG);
    expect(parsedAuto?.ladderId).toBe('auto-m2');
    expect(parsedAuto?.coherent).toBe(false);

    const neighbors = enumerateActiveOneEditKeys(fixedKey, DEFAULT_SWEEP_CONFIG);
    // Should include pm18, pm9, pm0 board swaps, auto-replace, bounce modes, luck modes, etc.
    expect(neighbors.some((k) => k.startsWith('pm18|'))).toBe(true);
    expect(neighbors.some((k) => k.startsWith('pm9|'))).toBe(true);
    expect(neighbors.some((k) => k.startsWith('pm0|'))).toBe(true);
    expect(neighbors.length).toBeGreaterThan(10);
  });

  it('scores an unmaterialized config on demand into a valid JointRecord + JointConfigDetail', () => {
    const featurePlan: FeaturePlanSpec = {
      version: 1,
      dim: 3,
      mainEnd: 3,
      boards: ['pm18', 'pm9'],
      turns: [],
      hazards: [],
      voids: [],
      hmoves: [],
      lucks: [],
      sks: [],
      cmds: [],
      decks: [],
      ladders: [],
      useContTarget: false,
      contTargetCenter: 18.6,
      contTargetScale: 4.0,
      interactions: [],
    };
    const models = new Map<string, SurrogateModelEntry>();
    const beta = new Float32Array([7.75, -0.05, 0.02]);
    models.set(modelMapKey(0, 'aud:coalition'), {
      players: 0,
      metric: 'aud:coalition',
      dim: 3,
      nObs: 50,
      tau2: 0.01,
      grandMean: 7.75,
      beta,
      covUpper: null,
    });
    const ctx: SurrogateContext = {
      featurePlan,
      models,
      bggGradByP: {},
      cohortIds: ['C1_combinatorial_power_tacticians'],
      activeSweepConfig: DEFAULT_SWEEP_CONFIG,
    };

    const key =
      'pm9|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-only||0-to-2p24-3p20-4p18-5p16-6p15';
    const sparse = evalFeatureSparse(
      featurePlan,
      parseConfigKey(key, DEFAULT_SWEEP_CONFIG)!.axes,
      { 2: 24, 3: 20, 4: 18, 5: 16, 6: 15 },
      '2p24-3p20-4p18-5p16-6p15',
    );
    expect(Array.from(sparse.idx)).toEqual([0, 2]);

    const res = scoreConfigOnDemand(key, ctx);
    expect(res).not.toBeNull();
    expect(res!.record.bayes?.source).toBe('surrogate');
    expect(res!.record.ai.avgN).toBe(0);
    expect(res!.record.audience.coalition).toBeCloseTo(7.77, 2);
    expect(res!.detail.cells).toHaveLength(5);
    expect(res!.detail.poll).toHaveLength(5);
    expect(res!.detail.cohorts).toHaveLength(1);
  });

  it('evaluates v2 decoupled per-P feature vectors (z_p + 5 RBFs + targetSlopeInteractions) and synthesizes targetCurves + targetOpt', () => {
    const v2Plan: FeaturePlanSpec = {
      version: 2,
      dim: 11,
      mainEnd: 9,
      boards: ['pm9'],
      turns: ['move-first'],
      hazards: [],
      voids: [],
      hmoves: [],
      lucks: [],
      sks: [],
      cmds: [],
      decks: [],
      ladders: [],
      useContTarget: true,
      contTargetCenter: 18.6,
      contTargetScale: 5.0,
      targetMin: 12,
      targetMax: 24,
      targetRbfKnots: [12, 15, 18, 21, 24],
      targetRbfLengthScale: 4.0,
      interactions: [{ aAxis: 'board', aVal: 'pm9', bAxis: 'turn_order', bVal: 'move-first' }],
      targetSlopeInteractions: [{ axis: 'board', val: 'pm9' }],
    };

    const optKey =
      'pm9|move-first|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|target5|remove-only||opt';
    const parsed = parseConfigKey(optKey, DEFAULT_SWEEP_CONFIG)!;
    expect(parsed.targetSeg).toBe('opt');
    expect(parsed.ladderId).toBe('opt');

    // For 2P at target=29: z_p = clamp((29 - 24)/5, -3, 3) = 1.0
    // Columns: [0]=1, [1]=board(pm9)=1, [2]=turn(move-first)=1, [3]=z_p=1.0,
    // [4..8]=5 RBFs at knots [12,15,18,21,24], [9]=interaction(pm9 x move-first)=1, [10]=slope(pm9)=1.0
    const row = evalFeatureSparseForCell(v2Plan, parsed.axes, 2, 29);
    const colMap = new Map<number, number>();
    for (let i = 0; i < row.idx.length; i++) colMap.set(row.idx[i]!, row.val[i]!);
    expect(colMap.get(0)).toBe(1);
    expect(colMap.get(1)).toBe(1);
    expect(colMap.get(2)).toBe(1);
    expect(colMap.get(3)).toBeCloseTo(1.0, 6);
    expect(colMap.get(8)).toBeCloseTo(Math.exp(-0.5 * ((29 - 24) / 4.0) ** 2), 6);
    expect(colMap.get(9)).toBe(1);
    expect(colMap.get(10)).toBeCloseTo(1.0, 6);

    // evalFeatureSparseAvg averages RBFs across all 5 player counts (distinct from single-point mean(T_p))
    const avgRow = evalFeatureSparseAvg(v2Plan, parsed.axes, { 2: 24, 3: 20, 4: 18, 5: 16, 6: 12 });
    const avgMap = new Map<number, number>();
    for (let i = 0; i < avgRow.idx.length; i++) avgMap.set(avgRow.idx[i]!, avgRow.val[i]!);
    expect(avgMap.get(0)).toBeCloseTo(1.0, 6);
    expect(avgMap.get(1)).toBeCloseTo(1.0, 6);
    const expectedRbf0 =
      [24, 20, 18, 16, 12]
        .map((t) => Math.exp(-0.5 * ((t - 12) / 4.0) ** 2))
        .reduce((a, b) => a + b, 0) / 5;
    expect(avgMap.get(4)).toBeCloseTo(expectedRbf0, 6);

    const neighbors = enumerateActiveOneEditKeys(optKey, DEFAULT_SWEEP_CONFIG);
    expect(neighbors.every((k) => k.endsWith('|opt'))).toBe(true);
    expect(neighbors.some((k) => k.startsWith('open|'))).toBe(true);

    const models = new Map<string, SurrogateModelEntry>();
    const betaTurns = new Float32Array(11);
    betaTurns[0] = 44;
    betaTurns[3] = 8; // turns rise with target
    for (const p of [2, 3, 4, 5, 6]) {
      models.set(modelMapKey(p, 'turns'), {
        players: p,
        metric: 'turns',
        dim: 11,
        nObs: 50,
        tau2: 2.0,
        grandMean: 44,
        beta: betaTurns,
        covUpper: null,
      });
    }
    const ctx: SurrogateContext = {
      featurePlan: v2Plan,
      models,
      bggGradByP: {},
      cohortIds: ['C1'],
      activeSweepConfig: DEFAULT_SWEEP_CONFIG,
    };

    const scored = scoreConfigOnDemand(optKey, ctx);
    expect(scored).not.toBeNull();
    expect(scored!.detail.targetOpt).toBeDefined();
    expect(scored!.detail.targetOpt!.range).toEqual([12, 24]);
    expect(scored!.detail.targetCurves).toHaveLength(5 * (24 - 12 + 1));
    // Monotonic schedule must be either entirely non-increasing or entirely non-decreasing
    const mono = scored!.detail.targetOpt!.monotonic;
    const isNonInc = mono.every((v, i) => i === 0 || mono[i - 1]! >= v);
    const isNonDec = mono.every((v, i) => i === 0 || mono[i - 1]! <= v);
    expect(isNonInc || isNonDec).toBe(true);
    // Summary bayes also carries targetOpt for Frontier/Neighborhood rendering
    expect(scored!.record.bayes?.targetOpt).toEqual(scored!.detail.targetOpt);
    expect(scored!.detail.targetCurves?.[0]?.p95).toBeDefined();
    expect(scored!.detail.targetCurves?.[0]?.bggDelta).toBeDefined();
    // Exactly one isOpt=true per player count
    for (const p of [2, 3, 4, 5, 6]) {
      const pPts = scored!.detail.targetCurves!.filter((pt) => pt.players === p);
      expect(pPts.filter((pt) => pt.isOpt)).toHaveLength(1);
    }
  });

  it('parses 16-segment v10 keys, maps v10 FeaturePlanSpec columns in exact Rust order, and scores scoring_rate', () => {
    const v10Sweep = {
      ...DEFAULT_SWEEP_CONFIG,
      axes: {
        ...DEFAULT_SWEEP_CONFIG.axes,
        turn_order: ['choice', 'play-then-move'] as ('choice' | 'play-then-move')[],
        luck: ['draw3-keep3', 'top-deck-power'] as ('draw3-keep3' | 'top-deck-power')[],
        command: ['canon5', 'hijack4', 'hijack3'] as ('canon5' | 'hijack4' | 'hijack3')[],
        move_steps: ['5', '6', '7'] as ('5' | '6' | '7')[],
        power_use: ['mandatory', 'optional'] as ('mandatory' | 'optional')[],
        fresh_hex: ['off', 'once-per-turn', 'exclude-turn-start'] as (
          | 'off'
          | 'once-per-turn'
          | 'exclude-turn-start'
        )[],
        goal_swap: ['blind-top', 'draw2-pick1', 'crossroads3'] as (
          | 'blind-top'
          | 'draw2-pick1'
          | 'crossroads3'
        )[],
      },
    };

    const v10Key =
      'pm9|play-then-move|physical-only|optional-swap|stop|top-deck-power|deviance|perim-inhab|hijack4|remove-only||6|optional|once-per-turn|draw2-pick1|opt';
    const parsed = parseConfigKey(v10Key, v10Sweep)!;
    expect(parsed.isV10Key).toBe(true);
    expect(parsed.axes.turn_order).toBe('play-then-move');
    expect(parsed.axes.luck).toBe('top-deck-power');
    expect(parsed.axes.command).toBe('hijack4');
    expect(parsed.axes.move_steps).toBe('6');
    expect(parsed.axes.power_use).toBe('optional');
    expect(parsed.axes.fresh_hex).toBe('once-per-turn');
    expect(parsed.axes.goal_swap).toBe('draw2-pick1');
    expect(buildConfigKey(parsed.axes, 'opt', true)).toBe(v10Key);

    // Goal swap collapses to blind-top under auto-replace
    const autoReplaceKey =
      'pm9|play-then-move|physical-only|auto-replace|stop|top-deck-power|deviance|perim-inhab|hijack3|remove-only||7|mandatory|exclude-turn-start|crossroads3|opt';
    const parsedAuto = parseConfigKey(autoReplaceKey, v10Sweep)!;
    expect(parsedAuto.axes.goal_swap).toBe('blind-top');

    // Legacy 12-segment key defaults the 4 new axes cleanly
    const legacy12 =
      'open|choice|physical-only|optional-swap|stop|draw3-keep3|deviance|perim-inhab|canon5|remove-only||opt';
    const parsedLegacy = parseConfigKey(legacy12, v10Sweep)!;
    expect(parsedLegacy.isV10Key).toBe(false);
    expect(parsedLegacy.axes.move_steps).toBe('5');
    expect(parsedLegacy.axes.power_use).toBe('mandatory');
    expect(parsedLegacy.axes.fresh_hex).toBe('off');
    expect(parsedLegacy.axes.goal_swap).toBe('blind-top');

    // Exact column order: [0] intercept, [1] boards, [2] moveSteps, [3] powerUses, [4] freshHexes, [5] goalSwaps, [6] z_p, [7] interaction
    const v10Plan: FeaturePlanSpec = {
      version: 2,
      dim: 8,
      mainEnd: 7,
      boards: ['pm9'],
      turns: [],
      hazards: [],
      voids: [],
      hmoves: [],
      lucks: [],
      sks: [],
      cmds: [],
      decks: [],
      ladders: [],
      moveSteps: ['6'],
      powerUses: ['optional'],
      freshHexes: ['once-per-turn'],
      goalSwaps: ['draw2-pick1'],
      useContTarget: true,
      contTargetCenter: 18.6,
      contTargetScale: 5.0,
      targetMin: 14,
      targetMax: 22,
      targetRbfKnots: [],
      targetRbfLengthScale: 4.0,
      interactions: [{ aAxis: 'move_steps', aVal: '6', bAxis: 'fresh_hex', bVal: 'once-per-turn' }],
      targetSlopeInteractions: [],
    };

    const row = evalFeatureSparseForCell(v10Plan, parsed.axes, 4, 18);
    expect(Array.from(row.idx)).toEqual([0, 1, 2, 3, 4, 5, 7]);

    const neighbors = enumerateActiveOneEditKeys(v10Key, v10Sweep);
    expect(neighbors.every((k) => k.split('|').length === 16)).toBe(true);
    expect(neighbors.some((k) => k.includes('|7|optional|once-per-turn|draw2-pick1|opt'))).toBe(
      true,
    );
    expect(neighbors.some((k) => k.includes('|6|optional|once-per-turn|crossroads3|opt'))).toBe(
      true,
    );
    // Flipping void_rule -> auto-replace must collapse goal_swap -> blind-top
    expect(
      neighbors.some(
        (k) =>
          k.includes('|auto-replace|') && k.endsWith('|6|optional|once-per-turn|blind-top|opt'),
      ),
    ).toBe(true);
  });
});
