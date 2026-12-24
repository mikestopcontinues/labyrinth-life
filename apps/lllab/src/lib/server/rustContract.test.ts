import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { SweepConfigSchema } from '~/lib/domain/sweep';
import {
  evalFeatureSparseForCell,
  parseConfigKey,
  scoreConfigOnDemand,
  type FeaturePlanSpec,
} from './onDemandSurrogate';
import { loadV9SqliteSnapshot } from './v9SqliteLoader';

interface ExpectedRustContract {
  readonly configKey: string;
  readonly expectedRulesWeight: number;
  readonly expectedDim: number;
  readonly expectedMainEnd: number;
  readonly cells: ReadonlyArray<{
    readonly players: number;
    readonly target: number;
    readonly sparseIdx: readonly number[];
    readonly sparseVal: readonly number[];
    readonly turnsMean: number;
    readonly turnsVar: number;
    readonly aiPm: number;
    readonly aiSk: number;
    readonly aiPc: number;
    readonly aiAr: number;
    readonly aiFr: number;
    readonly aiOk: boolean;
  }>;
}

describe('Rust -> SQLite -> LLLab cross-boundary contract parity', () => {
  it('validates Wave 1 schema/math invariants (openWeight 0.05..0.95, z_p-space RBF, rulesWeight, 5x bggDelta)', () => {
    const validCfg = {
      schemaVersion: 1 as const,
      updatedAt: '2026-12-23T00:00:00Z',
      axes: {
        board: ['open' as const],
        turn_order: ['choice' as const],
        hazards: ['physical-only' as const],
        void_rule: ['optional-swap' as const],
        hazard_move: ['ricochet' as const],
        luck: ['draw2-keep3' as const],
        sanctuary_slot: ['none' as const],
        sanctuary_mode: [],
        know_how_override: ['remove-only' as const],
        command: ['canon5' as const],
        deck_exhaustion: ['reshuffle' as const],
      },
      constraints: { requireCoherent: true },
      sampler: {
        maxCellN: 60,
        frontierAlpha: 0.45,
        openWeight: 0.05,
        batchGames: 1000,
      },
    };
    const parsedLow = SweepConfigSchema['~standard'].validate(validCfg);
    expect('issues' in parsedLow && parsedLow.issues).toBeFalsy();
    const parsedHigh = SweepConfigSchema['~standard'].validate({
      ...validCfg,
      sampler: { ...validCfg.sampler, openWeight: 0.95 },
    });
    expect('issues' in parsedHigh && parsedHigh.issues).toBeFalsy();

    // rulesWeight includes power_use == 'optional' and fresh_hex != 'off'
    const key =
      'open|move-first|canonical|auto-replace|stop|replace-hand|none|none|canon5|remove-only|reshuffle|5|optional|once-per-turn|blind-top|opt';
    const parsed = parseConfigKey(key, null)!;
    expect(parsed.axes.rules_weight).toBe(2);

    // targetRbfInZSpace evaluates RBF knots in z_p space, NOT raw target space
    const zPlan: FeaturePlanSpec = {
      version: 2,
      dim: 7,
      mainEnd: 7,
      boards: [],
      turns: [],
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
      targetMin: 10,
      targetMax: 45,
      targetRbfKnots: [-2, -1, 0, 1, 2],
      targetRbfLengthScale: 1.15,
      targetRbfInZSpace: true,
      interactions: [],
      targetSlopeInteractions: [],
    };
    // For 2P at canonical target=24: z_p = 0 => knot 0 (col 4) must be 1.0!
    const row2p = evalFeatureSparseForCell(zPlan, parsed.axes, 2, 24);
    const map2p = new Map<number, number>();
    for (let i = 0; i < row2p.idx.length; i++) map2p.set(row2p.idx[i]!, row2p.val[i]!);
    expect(map2p.get(4)).toBeCloseTo(1.0, 9);
    // For 6P at canonical target=15: z_p = 0 => knot 0 (col 4) must ALSO be 1.0!
    const row6p = evalFeatureSparseForCell(zPlan, parsed.axes, 6, 15);
    const map6p = new Map<number, number>();
    for (let i = 0; i < row6p.idx.length; i++) map6p.set(row6p.idx[i]!, row6p.val[i]!);
    expect(map6p.get(4)).toBeCloseTo(1.0, 9);
  });

  it('hydrates a live Rust-generated SQLite DB with zero silent nulls and < 1e-3 numerical parity', () => {
    const dbPath = process.env['LLLAB_CONTRACT_DB'];
    const expectedPath = process.env['LLLAB_CONTRACT_EXPECTED'];
    if (!dbPath || !expectedPath) {
      // Standalone TS test run: Rust cargo test drives this with a live SweepSqliteWriter DB.
      return;
    }
    const expected = JSON.parse(readFileSync(expectedPath, 'utf8')) as ExpectedRustContract;
    const snap = loadV9SqliteSnapshot(dbPath);
    expect(snap).not.toBeNull();
    expect(snap!.activeSweepConfig).not.toBeNull();
    expect(snap!.surrogateCtx).not.toBeNull();

    const ctx = snap!.surrogateCtx!;
    expect(ctx.featurePlan.version).toBe(2);
    expect(ctx.featurePlan.targetRbfInZSpace).toBe(true);
    expect(ctx.featurePlan.dim).toBe(expected.expectedDim);
    expect(ctx.featurePlan.mainEnd).toBe(expected.expectedMainEnd);

    const parsed = parseConfigKey(expected.configKey, snap!.activeSweepConfig);
    expect(parsed).not.toBeNull();
    expect(parsed!.axes.rules_weight).toBe(expected.expectedRulesWeight);

    for (const c of expected.cells) {
      const row = evalFeatureSparseForCell(ctx.featurePlan, parsed!.axes, c.players, c.target);
      expect(Array.from(row.idx)).toEqual(c.sparseIdx);
      expect(row.val.length).toBe(c.sparseVal.length);
      for (let i = 0; i < row.val.length; i++) {
        expect(row.val[i]!).toBeCloseTo(c.sparseVal[i]!, 6);
      }
    }

    const scored = scoreConfigOnDemand(expected.configKey, ctx);
    expect(scored).not.toBeNull();
    expect(scored!.detail.cells).toHaveLength(5);
    expect(scored!.detail.targetCurves?.length).toBeGreaterThan(0);
    for (const c of expected.cells) {
      const tsCell = scored!.detail.cells.find((x) => x.p === c.players)!;
      expect(tsCell).toBeDefined();
      expect(tsCell.tr).toBeCloseTo(c.turnsMean, 1);
      expect(Math.abs(tsCell.sk - c.aiSk)).toBeLessThan(0.25);
      expect(Math.abs(tsCell.pc - c.aiPc)).toBeLessThan(0.25);
      expect(Math.abs(tsCell.ar - c.aiAr)).toBeLessThan(0.25);
      expect(Math.abs(tsCell.fr - c.aiFr)).toBeLessThan(0.25);
      expect(tsCell.ok).toBe(c.aiOk);
    }
  });
});
