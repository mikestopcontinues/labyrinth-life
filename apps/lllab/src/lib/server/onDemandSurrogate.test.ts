import { describe, expect, it } from 'vitest';
import { DEFAULT_SWEEP_CONFIG } from '~/lib/domain/sweep';
import {
  enumerateActiveOneEditKeys,
  evalFeatureSparse,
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
      idx: new Uint8Array([0, 2]),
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
});
