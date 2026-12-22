import 'server-only';
import type {
  ConfigAxes,
  JointConfigDetail,
  JointRecord,
  PlayerCell,
  PollEntry,
  TargetCurvePoint,
  TargetOpt,
} from '~/lib/domain/schemas';
import {
  DEFAULT_TARGET_RANGE,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepMoveSteps,
  resolveSweepPowerUse,
  resolveTargetRange,
  TARGET_RANGE_MAX_BOUND,
  TARGET_RANGE_MIN_BOUND,
  ZERO_PT_VOID_HAZARDS,
  type SweepConfig,
  type TargetLadder,
} from '~/lib/domain/sweep';

export interface FeatureInteractionSpec {
  readonly aAxis: string;
  readonly aVal: string;
  readonly bAxis: string;
  readonly bVal: string;
}

export interface TargetSlopeInteractionSpec {
  readonly axis: string;
  readonly val: string;
}

export interface FeaturePlanSpec {
  readonly version: 1 | 2;
  readonly dim: number;
  readonly mainEnd: number;
  readonly boards: readonly string[];
  readonly turns: readonly string[];
  readonly hazards: readonly string[];
  readonly voids: readonly string[];
  readonly hmoves: readonly string[];
  readonly lucks: readonly string[];
  readonly sks: readonly string[];
  readonly cmds: readonly string[];
  readonly decks: readonly string[];
  readonly ladders: readonly string[];
  readonly moveSteps?: readonly string[];
  readonly powerUses?: readonly string[];
  readonly freshHexes?: readonly string[];
  readonly goalSwaps?: readonly string[];
  readonly useContTarget: boolean;
  readonly contTargetCenter: number;
  readonly contTargetScale: number;
  readonly targetMin?: number;
  readonly targetMax?: number;
  readonly targetRbfKnots?: readonly number[];
  readonly targetRbfLengthScale?: number;
  readonly interactions: readonly FeatureInteractionSpec[];
  readonly targetSlopeInteractions?: readonly TargetSlopeInteractionSpec[];
}

export const CANON_TARGET_BY_P: readonly number[] = [0, 0, 24, 20, 18, 16, 15];

export interface SparseRow {
  readonly idx: Uint16Array;
  readonly val: Float64Array;
}

export type CellMetricKey =
  | 'exp_minus_clb'
  | 'clb_minus_pol'
  | 'kl'
  | 'q_spread'
  | 'turns'
  | 'p95'
  | 'cv'
  | 'sd_plus_draw'
  | 'late_lc'
  | 'close_2nd'
  | 'mid_lift'
  | 'ru_margin'
  | 'unclamp_loss'
  | 'scoring_rate'
  | 'seat_skew_excess'
  | 'min_hp'
  | 'max_fizzle'
  | 'bt_spread'
  | 'void_live'
  | 'ded'
  | 'dead_ends'
  | 'voids';

export type BggGradMetric =
  | 'turns'
  | 'sd_plus_draw'
  | 'unclamp_loss'
  | 'void_live'
  | 'ded'
  | 'max_fizzle'
  | 'dead_ends'
  | 'voids'
  | 'skill_lift'
  | 'scoring_rate';

export interface SurrogateModelEntry {
  readonly players: number;
  readonly metric: string;
  readonly dim: number;
  readonly nObs: number;
  readonly tau2: number;
  readonly grandMean: number;
  readonly beta: Float32Array;
  readonly covUpper: Float32Array | null;
}

export interface SurrogateContext {
  readonly featurePlan: FeaturePlanSpec;
  readonly models: ReadonlyMap<string, SurrogateModelEntry>;
  readonly bggGradByP: Readonly<Record<number, Readonly<Record<BggGradMetric, number>>>>;
  readonly cohortIds: readonly string[];
  readonly activeSweepConfig: SweepConfig | null;
}

const PLAYERS = [2, 3, 4, 5, 6] as const;

const METRIC_KEYS: readonly CellMetricKey[] = [
  'exp_minus_clb',
  'clb_minus_pol',
  'kl',
  'q_spread',
  'turns',
  'p95',
  'cv',
  'sd_plus_draw',
  'late_lc',
  'close_2nd',
  'mid_lift',
  'ru_margin',
  'unclamp_loss',
  'scoring_rate',
  'seat_skew_excess',
  'min_hp',
  'max_fizzle',
  'bt_spread',
  'void_live',
  'ded',
  'dead_ends',
  'voids',
];

const METRIC_BOUNDS: Record<CellMetricKey, readonly [number, number]> = {
  exp_minus_clb: [-0.5, 1.0],
  clb_minus_pol: [-0.5, 1.0],
  kl: [0.0, 2.5],
  q_spread: [0.0, 0.5],
  turns: [12.0, 140.0],
  p95: [18.0, 200.0],
  cv: [0.05, 1.0],
  sd_plus_draw: [0.0, 1.0],
  late_lc: [0.0, 15.0],
  close_2nd: [0.0, 1.0],
  mid_lift: [0.5, 4.0],
  ru_margin: [0.0, 1.0],
  unclamp_loss: [0.0, 1.0],
  scoring_rate: [0.0, 1.0],
  seat_skew_excess: [0.0, 0.5],
  min_hp: [0.0, 1.0],
  max_fizzle: [0.0, 1.0],
  bt_spread: [0.2, 6.0],
  void_live: [0.0, 15.0],
  ded: [0.0, 15.0],
  dead_ends: [0.0, 20.0],
  voids: [0.0, 20.0],
};

const METRIC_BASE_PRIOR_SD: Record<CellMetricKey, number> = {
  exp_minus_clb: 0.14,
  clb_minus_pol: 0.14,
  kl: 0.06,
  q_spread: 0.025,
  turns: 4.5,
  p95: 9.0,
  cv: 0.05,
  sd_plus_draw: 0.04,
  late_lc: 0.7,
  close_2nd: 0.08,
  mid_lift: 0.25,
  ru_margin: 0.05,
  unclamp_loss: 0.04,
  scoring_rate: 0.06,
  seat_skew_excess: 0.04,
  min_hp: 0.08,
  max_fizzle: 0.025,
  bt_spread: 0.45,
  void_live: 0.35,
  ded: 0.2,
  dead_ends: 0.7,
  voids: 0.8,
};

const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const round2 = (x: number): number => Math.round(x * 100) / 100;
const round3 = (x: number): number => Math.round(x * 1000) / 1000;
const round4 = (x: number): number => Math.round(x * 10000) / 10000;

export function modelMapKey(players: number, metric: string): string {
  return `${players}:${metric}`;
}

/**
 * Safely unpacks an SQLite BLOB (`Uint8Array`) into an aligned `Float32Array`,
 * copying bytes whenever `byteOffset % 4 !== 0`.
 */
export function unpackFloat32Blob(u8: Uint8Array): Float32Array {
  if (u8.byteOffset % 4 === 0) {
    return new Float32Array(u8.buffer, u8.byteOffset, Math.floor(u8.byteLength / 4));
  }
  const copy = new Uint8Array(u8.byteLength);
  copy.set(u8);
  return new Float32Array(copy.buffer, 0, Math.floor(copy.byteLength / 4));
}

export function effectiveKnowHow(slot: string, khOv?: string): string {
  if (slot === 'know-how') return '';
  if (slot === 'deviance') return khOv === 'remove-only' ? 'remove-only' : 'remove-and-draw';
  return khOv === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only';
}

export function effectiveDeckExhaustion(deck?: string): string {
  return deck === 'no-reshuffle-sd' ? 'no-reshuffle-sd' : 'reshuffle';
}

export function effectiveMoveSteps(ms?: string): '5' | '6' | '7' {
  if (ms === '6') return '6';
  if (ms === '7') return '7';
  return '5';
}

export function effectivePowerUse(pu?: string): 'mandatory' | 'optional' {
  return pu === 'optional' ? 'optional' : 'mandatory';
}

export function effectiveFreshHex(fh?: string): 'off' | 'once-per-turn' | 'exclude-turn-start' {
  if (fh === 'once-per-turn') return 'once-per-turn';
  if (fh === 'exclude-turn-start') return 'exclude-turn-start';
  return 'off';
}

export function effectiveGoalSwap(
  voidRule: string,
  gs?: string,
): 'blind-top' | 'draw2-pick1' | 'crossroads3' {
  if (voidRule !== 'optional-swap') return 'blind-top';
  if (gs === 'draw2-pick1') return 'draw2-pick1';
  if (gs === 'crossroads3') return 'crossroads3';
  return 'blind-top';
}

function readAxisForInteraction(ax: ConfigAxes, axis: string): string {
  switch (axis) {
    case 'board':
      return ax.board;
    case 'turn_order':
      return ax.turn_order;
    case 'hazards':
      return ax.hazards;
    case 'void_rule':
      return ax.void_rule;
    case 'hazard_move':
      return ax.hazard_move;
    case 'luck':
      return ax.luck;
    case 'sanctuary_slot':
      return ax.sanctuary_slot;
    case 'sanctuary_mode':
      return ax.sanctuary_mode;
    case 'know_how_override':
      return effectiveKnowHow(ax.sanctuary_slot, ax.know_how_override);
    case 'command':
      return ax.command;
    case 'deck_exhaustion':
      return effectiveDeckExhaustion(ax.deck_exhaustion);
    case 'move_steps':
      return effectiveMoveSteps(ax.move_steps);
    case 'power_use':
      return effectivePowerUse(ax.power_use);
    case 'fresh_hex':
      return effectiveFreshHex(ax.fresh_hex);
    case 'goal_swap':
      return effectiveGoalSwap(ax.void_rule, ax.goal_swap);
    default:
      return '';
  }
}

/**
 * Evaluates the exact v2 per-(players, target) sparse feature vector matching
 * `bayes_explorer.ts` v2 `FeaturePlan`:
 *   [0] intercept = 1.0
 *   rule mains (`boards`..`decks`)
 *   linear `z_p = clamp((target_p - CANON_TARGET_BY_P[players]) / contTargetScale, -3, 3)`
 *   RBF basis over `targetRbfKnots` with `targetRbfLengthScale`
 *   rule × rule `interactions`
 *   rule × target `targetSlopeInteractions` weighted by `z_p`
 */
export function evalFeatureSparseForCell(
  spec: FeaturePlanSpec,
  ax: ConfigAxes,
  players: number,
  targetP: number,
): SparseRow {
  const idxArr: number[] = [0];
  const valArr: number[] = [1];
  let col = 1;

  const pushOneHot = (list: readonly string[], actual: string) => {
    const pos = list.indexOf(actual);
    if (pos >= 0) {
      idxArr.push(col + pos);
      valArr.push(1);
    }
    col += list.length;
  };

  const skKey = `${ax.sanctuary_slot}|${ax.sanctuary_mode}|${effectiveKnowHow(ax.sanctuary_slot, ax.know_how_override)}`;
  const deckKey = effectiveDeckExhaustion(ax.deck_exhaustion);
  const msKey = effectiveMoveSteps(ax.move_steps);
  const puKey = effectivePowerUse(ax.power_use);
  const fhKey = effectiveFreshHex(ax.fresh_hex);
  const gsKey = effectiveGoalSwap(ax.void_rule, ax.goal_swap);

  pushOneHot(spec.boards, ax.board);
  pushOneHot(spec.turns, ax.turn_order);
  pushOneHot(spec.hazards, ax.hazards);
  pushOneHot(spec.voids, ax.void_rule);
  pushOneHot(spec.hmoves, ax.hazard_move);
  pushOneHot(spec.lucks, ax.luck);
  pushOneHot(spec.sks, skKey);
  pushOneHot(spec.cmds, ax.command);
  pushOneHot(spec.decks, deckKey);
  // v2 has ladders: [], keep col advancement consistent if ever non-empty
  col += spec.ladders.length;
  pushOneHot(spec.moveSteps ?? [], msKey);
  pushOneHot(spec.powerUses ?? [], puKey);
  pushOneHot(spec.freshHexes ?? [], fhKey);
  pushOneHot(spec.goalSwaps ?? [], gsKey);

  const center =
    players >= 2 && players <= 6
      ? (CANON_TARGET_BY_P[players] ?? spec.contTargetCenter)
      : spec.contTargetCenter;
  const scale = spec.contTargetScale > 0 ? spec.contTargetScale : 5.0;
  const zp = clamp((targetP - center) / scale, -3.0, 3.0);

  if (spec.useContTarget) {
    if (zp !== 0) {
      idxArr.push(col);
      valArr.push(zp);
    }
    col += 1;
  }

  const knots = spec.targetRbfKnots ?? [];
  const lengthScale =
    spec.targetRbfLengthScale && spec.targetRbfLengthScale > 0 ? spec.targetRbfLengthScale : 4.0;
  for (let i = 0; i < knots.length; i++) {
    const d = (targetP - knots[i]!) / lengthScale;
    const rbf = Math.exp(-0.5 * d * d);
    if (rbf > 1e-9) {
      idxArr.push(col + i);
      valArr.push(rbf);
    }
  }
  col += knots.length;

  for (let i = 0; i < spec.interactions.length; i++) {
    const it = spec.interactions[i]!;
    if (
      readAxisForInteraction(ax, it.aAxis) === it.aVal &&
      readAxisForInteraction(ax, it.bAxis) === it.bVal
    ) {
      idxArr.push(col + i);
      valArr.push(1);
    }
  }
  col += spec.interactions.length;

  const slopeIts = spec.targetSlopeInteractions ?? [];
  for (let i = 0; i < slopeIts.length; i++) {
    const si = slopeIts[i]!;
    if (zp !== 0 && readAxisForInteraction(ax, si.axis) === si.val) {
      idxArr.push(col + i);
      valArr.push(zp);
    }
  }

  return {
    idx: Uint16Array.from(idxArr),
    val: Float64Array.from(valArr),
  };
}

/**
 * Computes `(1/5) * sum_{p=2..6} evalFeatureSparseForCell(spec, ax, p, targetsByP[p])`,
 * matching Rust's `eval_feature_sparse_avg` for `players = 0` (`aud:*`) models so nonlinear
 * RBF basis columns are averaged across all 5 player counts rather than evaluated at `mean(T_p)`.
 */
export function evalFeatureSparseAvg(
  spec: FeaturePlanSpec,
  ax: ConfigAxes,
  targetsByP: Readonly<Record<number, number>>,
): SparseRow {
  const accum = new Map<number, number>();
  for (const p of PLAYERS) {
    const tP = targetsByP[p] ?? CANON_TARGET_BY_P[p] ?? 18;
    const row = evalFeatureSparseForCell(spec, ax, p, tP);
    for (let i = 0; i < row.idx.length; i++) {
      const col = row.idx[i]!;
      accum.set(col, (accum.get(col) ?? 0) + row.val[i]! / 5);
    }
  }
  const cols = [...accum.keys()].toSorted((a, b) => a - b);
  const idxArr: number[] = [];
  const valArr: number[] = [];
  for (const col of cols) {
    const v = accum.get(col)!;
    if (Math.abs(v) > 1e-12) {
      idxArr.push(col);
      valArr.push(v);
    }
  }
  return {
    idx: Uint16Array.from(idxArr),
    val: Float64Array.from(valArr),
  };
}

export function evalFeatureSparse(
  spec: FeaturePlanSpec,
  ax: ConfigAxes,
  targetsByP: Readonly<Record<number, number>>,
  ladderId: string,
): SparseRow {
  const idxArr: number[] = [0];
  const valArr: number[] = [1];
  let col = 1;

  const pushOneHot = (list: readonly string[], actual: string) => {
    const pos = list.indexOf(actual);
    if (pos >= 0) {
      idxArr.push(col + pos);
      valArr.push(1);
    }
    col += list.length;
  };

  const skKey = `${ax.sanctuary_slot}|${ax.sanctuary_mode}|${effectiveKnowHow(ax.sanctuary_slot, ax.know_how_override)}`;
  const deckKey = effectiveDeckExhaustion(ax.deck_exhaustion);
  const msKey = effectiveMoveSteps(ax.move_steps);
  const puKey = effectivePowerUse(ax.power_use);
  const fhKey = effectiveFreshHex(ax.fresh_hex);
  const gsKey = effectiveGoalSwap(ax.void_rule, ax.goal_swap);

  pushOneHot(spec.boards, ax.board);
  pushOneHot(spec.turns, ax.turn_order);
  pushOneHot(spec.hazards, ax.hazards);
  pushOneHot(spec.voids, ax.void_rule);
  pushOneHot(spec.hmoves, ax.hazard_move);
  pushOneHot(spec.lucks, ax.luck);
  pushOneHot(spec.sks, skKey);
  pushOneHot(spec.cmds, ax.command);
  pushOneHot(spec.decks, deckKey);
  pushOneHot(spec.ladders, ladderId);
  pushOneHot(spec.moveSteps ?? [], msKey);
  pushOneHot(spec.powerUses ?? [], puKey);
  pushOneHot(spec.freshHexes ?? [], fhKey);
  pushOneHot(spec.goalSwaps ?? [], gsKey);

  if (spec.useContTarget) {
    const mt =
      ((targetsByP[2] ?? 24) +
        (targetsByP[3] ?? 20) +
        (targetsByP[4] ?? 18) +
        (targetsByP[5] ?? 16) +
        (targetsByP[6] ?? 15)) /
      5;
    const z = (mt - spec.contTargetCenter) / spec.contTargetScale;
    if (z !== 0) {
      idxArr.push(col);
      valArr.push(z);
    }
    col += 1;
  }

  for (let i = 0; i < spec.interactions.length; i++) {
    const it = spec.interactions[i]!;
    if (
      readAxisForInteraction(ax, it.aAxis) === it.aVal &&
      readAxisForInteraction(ax, it.bAxis) === it.bVal
    ) {
      idxArr.push(col + i);
      valArr.push(1);
    }
  }

  return {
    idx: Uint16Array.from(idxArr),
    val: Float64Array.from(valArr),
  };
}

/**
 * Computes `x^T Sigma x` directly against the packed symmetric upper-triangle `covUpper`
 * (`i <= j`, length `dim * (dim + 1) / 2`) in O(nnz^2).
 */
export function quadFormUpperF32(covUpper: Float32Array, dim: number, row: SparseRow): number {
  const idx = row.idx;
  const val = row.val;
  const m = idx.length;
  let qf = 0;
  for (let a = 0; a < m; a++) {
    const ia = idx[a]!;
    const va = val[a]!;
    const rowStart = ia * dim - (ia * (ia - 1)) / 2;
    qf += va * va * (covUpper[rowStart] ?? 0);
    for (let b = a + 1; b < m; b++) {
      const ib = idx[b]!;
      const lo = ia < ib ? ia : ib;
      const hi = ia < ib ? ib : ia;
      const loStart = lo * dim - (lo * (lo - 1)) / 2;
      qf += 2.0 * va * val[b]! * (covUpper[loStart + (hi - lo)] ?? 0);
    }
  }
  return Math.max(0, qf);
}

function predictModelMean(
  model: SurrogateModelEntry | undefined,
  row: SparseRow,
  fallback = 0,
): number {
  if (!model || model.nObs < 4) return model?.grandMean ?? fallback;
  let mean = 0;
  const idx = row.idx;
  const val = row.val;
  for (let i = 0; i < idx.length; i++) {
    const col = idx[i]!;
    if (col < model.beta.length) mean += val[i]! * model.beta[col]!;
  }
  return mean;
}

function predictModelMeanVar(
  model: SurrogateModelEntry | undefined,
  row: SparseRow,
  fallbackSd: number,
  fallbackMean = 0,
): { mean: number; variance: number } {
  if (!model || model.nObs < 12 || !model.covUpper) {
    return {
      mean: model?.grandMean ?? fallbackMean,
      variance: fallbackSd * fallbackSd,
    };
  }
  let mean = 0;
  const idx = row.idx;
  const val = row.val;
  for (let i = 0; i < idx.length; i++) {
    const col = idx[i]!;
    if (col < model.beta.length) mean += val[i]! * model.beta[col]!;
  }
  const qf = quadFormUpperF32(model.covUpper, model.dim, row);
  return { mean, variance: Math.max(1e-8, model.tau2 + qf) };
}

function hazardPenalties(hazards: string): { mp: number; de: number; vp: number } {
  switch (hazards) {
    case 'canonical':
      return { mp: -1, de: -1, vp: 0 };
    case 'all-three':
      return { mp: -1, de: -1, vp: -1 };
    case 'mismatch-only':
      return { mp: -1, de: 0, vp: 0 };
    case 'physical-only':
      return { mp: 0, de: -1, vp: -1 };
    case 'dead-end-only':
      return { mp: 0, de: -1, vp: 0 };
    case 'mismatch-void':
      return { mp: -1, de: 0, vp: -1 };
    case 'void-only':
      return { mp: 0, de: 0, vp: -1 };
    case 'zero-stakes':
      return { mp: 0, de: 0, vp: 0 };
    default:
      return { mp: 0, de: -1, vp: -1 };
  }
}

export function resolveAutoTargets(
  turnOrder: string,
  hazards: string,
  offset: number,
): Record<number, number> {
  const { mp, de, vp } = hazardPenalties(hazards);
  const turnAdj =
    turnOrder === 'move-first'
      ? -2
      : turnOrder === 'play-move-power' || turnOrder === 'play-then-move'
        ? 0
        : 1;
  const hazAdj = (mp === 0 ? 2 : vp < 0 ? -1 : 0) + (de === 0 ? 1 : 0);
  const maxT = offset > 0 ? 20 : 18;
  const baseByP: Record<number, number> = { 2: 14, 3: 13, 4: 12, 5: 11, 6: 9 };
  const out: Record<number, number> = {};
  for (const p of PLAYERS) {
    const v7t = clamp(baseByP[p]! + turnAdj + hazAdj, 7, 18);
    let velAdj = 0;
    if (turnOrder === 'move-first') velAdj = p === 6 ? 1 : p === 5 ? -1 : -2;
    else if (turnOrder === 'play-move-power') velAdj = p === 4 ? -1 : 0;
    else if (turnOrder === 'choice') velAdj = p === 6 ? 3 : 2;
    const baseT = clamp(v7t + velAdj, 7, 18);
    out[p] = clamp(baseT + offset, 7, maxT);
  }
  return out;
}

function parseFixedLadderTargets(ladderId: string): Record<number, number> | null {
  const out: Record<number, number> = {};
  const parts = ladderId.split('-');
  for (const part of parts) {
    const m = /^(\d+)p(\d+)$/i.exec(part);
    if (!m) return null;
    out[Number(m[1])] = clamp(Number(m[2]), 7, 36);
  }
  if (out[2] && out[3] && out[4] && out[5] && out[6]) return out;
  return null;
}

export function targetSegmentForLadder(ladder: TargetLadder): string {
  return ladder.mode === 'fixed' ? `0-to-${ladder.id}` : String(Math.round(ladder.autoOffset ?? 0));
}

export interface ParsedConfigKey {
  readonly key: string;
  readonly axes: ConfigAxes;
  readonly targetSeg: string;
  readonly ladderId: string;
  readonly targetsByP: Record<number, number>;
  readonly coherent: boolean;
  readonly isV10Key?: boolean;
}

export function parseConfigKey(
  key: string,
  sweepConfig: SweepConfig | null,
): ParsedConfigKey | null {
  const segs = key.split('|');
  if (segs.length !== 12 && segs.length !== 16) return null;
  const isV10Key = segs.length === 16;
  const [
    board,
    turn_order,
    hazards,
    void_rule,
    hazard_move,
    luck,
    sanctuary_slot,
    sanctuary_mode,
    command,
    know_how_override,
    deck_exhaustion,
  ] = segs;
  const moveStepsRaw = isV10Key ? segs[11] : undefined;
  const powerUseRaw = isV10Key ? segs[12] : undefined;
  const freshHexRaw = isV10Key ? segs[13] : undefined;
  const goalSwapRaw = isV10Key ? segs[14] : undefined;
  const targetSeg = isV10Key ? segs[15] : segs[11];

  if (!board || !turn_order || !hazards || !void_rule || !hazard_move || !luck || !command) {
    return null;
  }

  let ladderId = 'auto-0';
  let targetOffset = 0;
  let targetsByP: Record<number, number>;

  const fixedMatch = /^-?\d+-to-(.+)$/.exec(targetSeg ?? '');
  const ladders = sweepConfig?.targetLadders ?? [];
  if (targetSeg === 'opt') {
    ladderId = 'opt';
    targetOffset = 0;
    targetsByP = { 2: 24, 3: 20, 4: 18, 5: 16, 6: 15 };
  } else if (fixedMatch?.[1]) {
    ladderId = fixedMatch[1];
    const fromCfg = ladders.find((l) => l.id === ladderId && l.targets);
    const parsedFixed = fromCfg?.targets
      ? {
          2: fromCfg.targets['2'],
          3: fromCfg.targets['3'],
          4: fromCfg.targets['4'],
          5: fromCfg.targets['5'],
          6: fromCfg.targets['6'],
        }
      : parseFixedLadderTargets(ladderId);
    targetsByP = parsedFixed ?? { 2: 24, 3: 20, 4: 18, 5: 16, 6: 15 };
  } else {
    const parsedOff = Number(targetSeg ?? '0');
    targetOffset = Number.isFinite(parsedOff) ? Math.round(parsedOff) : 0;
    const fromCfg = ladders.find(
      (l) => l.mode === 'auto' && Math.round(l.autoOffset ?? 0) === targetOffset,
    );
    ladderId =
      fromCfg?.id ??
      (targetOffset === 0
        ? 'auto-0'
        : targetOffset < 0
          ? `auto-m${Math.abs(targetOffset)}`
          : `auto-p${targetOffset}`);
    targetsByP = resolveAutoTargets(turn_order, hazards, targetOffset);
  }

  const move_steps = effectiveMoveSteps(moveStepsRaw);
  const power_use = effectivePowerUse(powerUseRaw);
  const fresh_hex = effectiveFreshHex(freshHexRaw);
  const goal_swap = effectiveGoalSwap(void_rule, goalSwapRaw);

  const rulesWeight =
    (turn_order !== 'move-first' ? 1 : 0) +
    (hazards !== 'canonical' ? 1 : 0) +
    (void_rule !== 'auto-replace' ? 1 : 0) +
    (hazard_move !== 'stop' ? 1 : 0) +
    (luck !== 'replace-hand' ? 1 : 0) +
    (sanctuary_slot && sanctuary_slot !== 'none' ? 1 : 0) +
    (sanctuary_slot !== 'know-how' &&
    (know_how_override === 'remove-and-draw' ||
      (sanctuary_slot === 'deviance' && !know_how_override))
      ? 1
      : 0) +
    (command !== 'canon5' ? 1 : 0) +
    (deck_exhaustion === 'no-reshuffle-sd' ? 1 : 0) +
    (fresh_hex !== 'off' ? 1 : 0) +
    (void_rule === 'optional-swap' && goal_swap !== 'blind-top' ? 1 : 0);

  const axes: ConfigAxes = {
    board,
    turn_order,
    hazards,
    void_rule,
    hazard_move,
    luck,
    sanctuary_slot: sanctuary_slot || 'none',
    sanctuary_mode: sanctuary_mode || 'none',
    command,
    rules_weight: rulesWeight,
    know_how_override: know_how_override || undefined,
    deck_exhaustion: deck_exhaustion || undefined,
    target_offset: targetOffset,
    move_steps,
    power_use,
    fresh_hex,
    goal_swap,
  };

  const coherent = !(void_rule === 'optional-swap' && ZERO_PT_VOID_HAZARDS.has(hazards));

  return {
    key,
    axes,
    targetSeg: targetSeg || '0',
    ladderId,
    targetsByP,
    coherent,
    isV10Key,
  };
}

export function buildConfigKey(ax: ConfigAxes, targetSeg: string, useV10Format = true): string {
  const ms = effectiveMoveSteps(ax.move_steps);
  const pu = effectivePowerUse(ax.power_use);
  const fh = effectiveFreshHex(ax.fresh_hex);
  const gs = effectiveGoalSwap(ax.void_rule, ax.goal_swap);
  const needsV10 =
    useV10Format || ms !== '5' || pu !== 'mandatory' || fh !== 'off' || gs !== 'blind-top';
  if (needsV10) {
    return [
      ax.board,
      ax.turn_order,
      ax.hazards,
      ax.void_rule,
      ax.hazard_move,
      ax.luck,
      ax.sanctuary_slot,
      ax.sanctuary_mode,
      ax.command,
      ax.know_how_override || '',
      ax.deck_exhaustion || '',
      ms,
      pu,
      fh,
      gs,
      targetSeg,
    ].join('|');
  }
  return [
    ax.board,
    ax.turn_order,
    ax.hazards,
    ax.void_rule,
    ax.hazard_move,
    ax.luck,
    ax.sanctuary_slot,
    ax.sanctuary_mode,
    ax.command,
    ax.know_how_override || '',
    ax.deck_exhaustion || '',
    targetSeg,
  ].join('|');
}

/**
 * Enumerates all valid active-sweep 1-edit neighbor keys around `originKey`
 * (matching `bayes_surrogate.rs` sanctuary/know-how/deck/v10 canonicalization).
 */
export function enumerateActiveOneEditKeys(
  originKey: string,
  sweepConfig: SweepConfig | null,
): string[] {
  const parsed = parseConfigKey(originKey, sweepConfig);
  if (!parsed || !sweepConfig) return [];
  const { axes, targetSeg, isV10Key } = parsed;
  const useV10Format = Boolean(isV10Key);
  const out = new Set<string>();
  const add = (nextAx: ConfigAxes, nextTargetSeg = targetSeg) => {
    const k = buildConfigKey(nextAx, nextTargetSeg, useV10Format);
    if (k !== originKey) out.add(k);
  };

  const defaultMode = sweepConfig.axes.sanctuary_mode[0] ?? 'perim-only';
  const defaultKh = sweepConfig.axes.know_how_override[0] ?? 'remove-only';
  const sweepMoveSteps = resolveSweepMoveSteps(sweepConfig.axes);
  const sweepPowerUse = resolveSweepPowerUse(sweepConfig.axes);
  const sweepFreshHex = resolveSweepFreshHex(sweepConfig.axes);
  const sweepGoalSwap = resolveSweepGoalSwap(sweepConfig.axes);

  for (const board of sweepConfig.axes.board) add({ ...axes, board });
  for (const turn_order of sweepConfig.axes.turn_order) add({ ...axes, turn_order });
  for (const hazards of sweepConfig.axes.hazards) add({ ...axes, hazards });
  for (const void_rule of sweepConfig.axes.void_rule) {
    add({
      ...axes,
      void_rule,
      goal_swap:
        void_rule === 'optional-swap' ? effectiveGoalSwap(void_rule, axes.goal_swap) : 'blind-top',
    });
  }
  for (const hazard_move of sweepConfig.axes.hazard_move) add({ ...axes, hazard_move });
  for (const luck of sweepConfig.axes.luck) add({ ...axes, luck });
  for (const command of sweepConfig.axes.command) add({ ...axes, command });
  for (const deck of sweepConfig.axes.deck_exhaustion) {
    add({ ...axes, deck_exhaustion: deck === 'reshuffle' ? undefined : deck });
  }
  for (const move_steps of sweepMoveSteps) add({ ...axes, move_steps });
  for (const power_use of sweepPowerUse) add({ ...axes, power_use });
  for (const fresh_hex of sweepFreshHex) add({ ...axes, fresh_hex });
  if (axes.void_rule === 'optional-swap') {
    for (const goal_swap of sweepGoalSwap) add({ ...axes, goal_swap });
  }

  for (const slot of sweepConfig.axes.sanctuary_slot) {
    if (slot === 'none') {
      add({
        ...axes,
        sanctuary_slot: 'none',
        sanctuary_mode: 'none',
        know_how_override: axes.know_how_override || defaultKh,
      });
    } else if (slot === 'know-how') {
      add({
        ...axes,
        sanctuary_slot: 'know-how',
        sanctuary_mode: axes.sanctuary_mode === 'none' ? defaultMode : axes.sanctuary_mode,
        know_how_override: undefined,
      });
    } else {
      add({
        ...axes,
        sanctuary_slot: 'deviance',
        sanctuary_mode: axes.sanctuary_mode === 'none' ? defaultMode : axes.sanctuary_mode,
        know_how_override: axes.know_how_override || defaultKh,
      });
    }
  }

  if (axes.sanctuary_slot !== 'none') {
    for (const mode of sweepConfig.axes.sanctuary_mode) {
      add({ ...axes, sanctuary_mode: mode });
    }
  }

  if (axes.sanctuary_slot !== 'know-how') {
    for (const kh of sweepConfig.axes.know_how_override) {
      add({ ...axes, know_how_override: kh });
    }
  }

  if (targetSeg !== 'opt' && sweepConfig.targetLadders && sweepConfig.axes.target_ladders) {
    const ladderMap = new Map(sweepConfig.targetLadders.map((l) => [l.id, l]));
    for (const lid of sweepConfig.axes.target_ladders) {
      const ladder = ladderMap.get(lid);
      if (!ladder) continue;
      add(axes, targetSegmentForLadder(ladder));
    }
  }

  return [...out];
}

function band(x: number, lo: number, hi: number, falloff: number): number {
  if (x >= lo && x <= hi) return 1.0;
  const d = x < lo ? lo - x : x - hi;
  return Math.max(0, Math.min(1, 1.0 - d / Math.max(1e-6, falloff)));
}

function scoreCellAi(
  m: Record<CellMetricKey, number>,
  players: number,
): { pm: number; sk: number; pc: number; ar: number; fr: number; ok: boolean } {
  const [ecSpan, cpSpan] =
    players === 2
      ? [0.42, 0.48]
      : players === 3
        ? [0.38, 0.44]
        : players === 4
          ? [0.32, 0.38]
          : players === 5
            ? [0.28, 0.34]
            : [0.24, 0.3];
  const sEc = clamp((m.exp_minus_clb - 0.08) / ecSpan, 0, 1);
  const sCp = clamp((m.clb_minus_pol - 0.12) / cpSpan, 0, 1);
  const sKl = band(m.kl, 0.08, 0.55, 0.15);
  const sQs = band(m.q_spread * players * 0.5, 0.025, 0.25, 0.025);
  const sk = clamp(sEc * 35 + sCp * 25 + sKl * 20 + sQs * 20, 0, 100);

  const rpp = m.turns / players;
  const [rppLo, rppHi] =
    players === 2
      ? [14, 24]
      : players === 3
        ? [11, 18]
        : players === 4
          ? [9, 15]
          : players === 5
            ? [7.5, 13]
            : [6.5, 11];
  const sTotT = band(m.turns, 34, 58, 24);
  const sRpp = band(rpp, rppLo, rppHi, 6);
  const p95Knee = 72 + 5 * Math.max(0, players - 4);
  const sP95 = clamp(1 - Math.max(0, m.p95 - p95Knee) / 40, 0, 1);
  const sCv = clamp(1 - Math.max(0, m.cv - 0.32) / 0.3, 0, 1);
  const sClean = clamp(1 - Math.max(0, m.sd_plus_draw - 0.05) / 0.25, 0, 1);
  const pc = clamp(sTotT * 24 + sRpp * 20 + sP95 * 16 + sCv * 12 + sClean * 28, 0, 100);

  const sLate = band(m.late_lc, 1.2, 5.5, 2.0);
  const sClose = band(m.close_2nd, 0.3, 0.85, 0.25);
  const sMid = band(m.mid_lift, 1.3, 2.3, 0.7);
  const sRu = clamp(1 - Math.max(0, m.ru_margin - 0.22) / 0.3, 0, 1);
  const sLoss = clamp(1 - Math.max(0, m.unclamp_loss - 0.32) / 0.35, 0, 1);
  const sScoreRate = clamp((m.scoring_rate - 0.35) / 0.3, 0, 1);
  const ar = clamp(
    sLate * 22 + sClose * 20 + sMid * 18 + sRu * 15 + sLoss * 15 + sScoreRate * 10,
    0,
    100,
  );

  const sSeat = clamp(1 - Math.max(0, m.seat_skew_excess - 0.04) / 0.16, 0, 1);
  const sHp = clamp((m.min_hp - 0.18) / 0.18, 0, 1);
  const sFz = clamp(1 - Math.max(0, m.max_fizzle - 0.02) / 0.1, 0, 1);
  const sBt = clamp(1 - Math.max(0, m.bt_spread - 1.5) / 2.5, 0, 1);
  const fr = clamp(sSeat * 30 + sHp * 25 + sFz * 25 + sBt * 20, 0, 100);

  const p95Gate = 108 + 4 * Math.max(0, players - 4);
  const rppGate =
    players === 2 ? 10 : players === 3 ? 8 : players === 4 ? 6.5 : players === 5 ? 5.5 : 4.8;
  const ok =
    m.sd_plus_draw <= 0.2 &&
    m.void_live <= 3.5 &&
    m.ded <= 5.0 &&
    m.max_fizzle <= 0.1 &&
    m.p95 <= p95Gate &&
    rpp >= rppGate;

  const pm = 0.3 * sk + 0.3 * pc + 0.25 * ar + 0.15 * fr;
  return { pm, sk, pc, ar, fr, ok };
}

function hashSeed(s: string): number {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function makeNormalSampler(seed: number): () => number {
  let a = seed >>> 0;
  const rand = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  let spare: number | null = null;
  return () => {
    if (spare !== null) {
      const val = spare;
      spare = null;
      return val;
    }
    const u1 = Math.max(1e-12, rand());
    const u2 = rand();
    const r = Math.sqrt(-2 * Math.log(u1));
    const th = 2 * Math.PI * u2;
    spare = r * Math.sin(th);
    return r * Math.cos(th);
  };
}

function quantile(sorted: readonly number[], q: number): number {
  if (sorted.length === 0) return 0;
  const pos = q * (sorted.length - 1);
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  if (lo === hi) return sorted[lo]!;
  return sorted[lo]! * (hi - pos) + sorted[hi]! * (pos - lo);
}

function predictPoll(
  ax: ConfigAxes,
  meanByP: ReadonlyMap<number, Record<CellMetricKey, number>>,
): { poll: PollEntry[]; bestAt: string; sweetMaxP: number } {
  const isChoiceTurn = ax.turn_order === 'choice';
  const isPlaymat = ax.board !== 'open';
  const isActiveCmd =
    ax.command.startsWith('canon') ||
    ax.command.startsWith('pos') ||
    ax.command.startsWith('hijack');
  const baseSecPerTurn = (isChoiceTurn ? 31 : 26) + (isPlaymat ? -1.5 : 0);

  const poll: PollEntry[] = PLAYERS.map((pCount) => {
    const m = meanByP.get(pCount)!;
    const secPerTurn = baseSecPerTurn + Math.max(0, pCount - 3) * 1.8;
    const min = Math.round(clamp((m.turns * secPerTurn * 1.25) / 60, 10, 120));
    const waitSec = Math.round((pCount - 1) * secPerTurn);
    const baselineChance = 1 / pCount;
    const estWinRate = clamp(
      baselineChance + 0.5 * (m.exp_minus_clb + m.clb_minus_pol) * 0.55,
      baselineChance,
      0.95,
    );
    const skillLift = clamp((estWinRate - baselineChance) / (1 - baselineChance), 0, 1);

    const downtimePenalty = clamp((waitSec - 125) / 110, 0, 1);
    const durationPenalty = clamp((min - 45) / 40, 0, 1);
    const sdDeadlockPenalty = clamp(1.8 * m.sd_plus_draw, 0, 1);
    const twoPlayerSolitaireTax = pCount === 2 ? 0.11 : 0;
    const crowdChaosTax = pCount >= 5 ? 0.12 * (pCount - 4) * (isActiveCmd ? 1.25 : 0.85) : 0;

    const quality = clamp(
      0.78 +
        0.22 * skillLift -
        0.34 * downtimePenalty -
        0.24 * durationPenalty -
        0.48 * sdDeadlockPenalty -
        twoPlayerSolitaireTax -
        crowdChaosTax,
      0.04,
      0.96,
    );

    const notRec = round4(clamp((1 - quality) * 100 * 0.92, 2, 92));
    const remaining = 100 - notRec;
    const bestShare = clamp(
      (quality - 0.42) * 1.35 * (pCount === 3 || pCount === 4 ? 1.12 : 0.85),
      0.05,
      0.76,
    );
    const best = round4(remaining * bestShare);
    const rec = round4(Math.max(0, 100 - notRec - best));
    const approval = best + rec;
    const verdict =
      best >= 42 && approval >= 80
        ? 'best'
        : approval >= 68
          ? 'recommended'
          : approval >= 48
            ? 'situational'
            : 'not_recommended';

    return { p: pCount, best, rec, notRec, verdict, min, waitSec };
  });

  const bestPs = poll.filter((r) => r.verdict === 'best').map((r) => `${r.p}P`);
  const recPs = poll
    .filter((r) => r.verdict === 'best' || r.verdict === 'recommended')
    .map((r) => `${r.p}P`);
  const bestAt =
    bestPs.length > 0
      ? `Best: ${bestPs.join('/')} · Rec: ${recPs.join('–')}`
      : recPs.length > 0
        ? `Rec: ${recPs.join('–')}`
        : 'Situational';

  const sweetMaxP =
    poll
      .filter((r) => r.verdict === 'best' || r.verdict === 'recommended')
      .reduce((mx, r) => Math.max(mx, r.p), 0) || 4;

  return { poll, bestAt, sweetMaxP };
}

function emptyMetricRecord(): Record<CellMetricKey, number> {
  return {
    exp_minus_clb: 0,
    clb_minus_pol: 0,
    kl: 0,
    q_spread: 0,
    turns: 0,
    p95: 0,
    cv: 0,
    sd_plus_draw: 0,
    late_lc: 0,
    close_2nd: 0,
    mid_lift: 0,
    ru_margin: 0,
    unclamp_loss: 0,
    scoring_rate: 0.48,
    seat_skew_excess: 0,
    min_hp: 0,
    max_fizzle: 0,
    bt_spread: 0,
    void_live: 0,
    ded: 0,
    dead_ends: 0,
    voids: 0,
  };
}

function buildConfigLabel(parsed: ParsedConfigKey): string {
  const { axes, targetsByP, targetSeg } = parsed;
  const sanc =
    axes.sanctuary_slot === 'none'
      ? 'Sanc:none'
      : `Sanc:${axes.sanctuary_slot}/${axes.sanctuary_mode}`;
  const kh = axes.know_how_override ? ` · KH:${axes.know_how_override}` : '';
  const deck = axes.deck_exhaustion ? ` · ${axes.deck_exhaustion}` : '';
  const effMs = effectiveMoveSteps(axes.move_steps);
  const effPu = effectivePowerUse(axes.power_use);
  const effFh = effectiveFreshHex(axes.fresh_hex);
  const effGs = effectiveGoalSwap(axes.void_rule, axes.goal_swap);
  const v10Extras = [
    effMs !== '5' ? `${effMs}st` : '',
    effPu === 'optional' ? 'opt-pow' : '',
    effFh !== 'off' ? effFh : '',
    axes.void_rule === 'optional-swap' && effGs !== 'blind-top' ? effGs : '',
  ]
    .filter(Boolean)
    .join(' · ');
  const v10Seg = v10Extras ? ` · ${v10Extras}` : '';
  const tStr =
    targetSeg === 'opt'
      ? `· T* ${targetsByP[2]}/${targetsByP[3]}/${targetsByP[4]}/${targetsByP[5]}/${targetsByP[6]}`
      : `[2p${targetsByP[2]}-3p${targetsByP[3]}-4p${targetsByP[4]}-5p${targetsByP[5]}-6p${targetsByP[6]}]`;
  return `${axes.board} · ${axes.turn_order} · ${axes.hazards} · ${axes.void_rule} · ${axes.hazard_move} · Luck:${axes.luck} · ${sanc}${kh} · Cmd:${axes.command}${deck}${v10Seg} ${tStr}`;
}

function curvePointUtility(pt: TargetCurvePoint): number {
  return pt.jointP - (pt.pOk < 0.5 ? 25 * (0.5 - pt.pOk) : 0);
}

function solveMonotonicDirection(
  curvesByIdx: readonly (readonly TargetCurvePoint[])[],
  targets: readonly number[],
  direction: 'non-increasing' | 'non-decreasing',
): { readonly score: number; readonly schedule: [number, number, number, number, number] } {
  const m = targets.length;
  const scoreAt = (pIdx: number, tIdx: number): number => {
    const pt = curvesByIdx[pIdx]?.[tIdx];
    return pt ? curvePointUtility(pt) : -1e9;
  };

  let prevDp = Array.from({ length: m }, (_, ti) => scoreAt(0, ti));
  const backPtr: number[][] = [Array.from({ length: m }, (_, ti) => ti)];

  for (let pIdx = 1; pIdx < 5; pIdx++) {
    const curDp = Array.from({ length: m }, () => -1e12);
    const curBack = Array.from({ length: m }, () => 0);
    let bestPrevVal = -1e12;
    let bestPrevIdx = direction === 'non-increasing' ? m - 1 : 0;

    if (direction === 'non-increasing') {
      // prevTi >= curTi (T_2 >= T_3 >= ... >= T_6)
      for (let ti = m - 1; ti >= 0; ti--) {
        if (prevDp[ti]! > bestPrevVal) {
          bestPrevVal = prevDp[ti]!;
          bestPrevIdx = ti;
        }
        curDp[ti] = bestPrevVal + scoreAt(pIdx, ti);
        curBack[ti] = bestPrevIdx;
      }
    } else {
      // prevTi <= curTi (T_2 <= T_3 <= ... <= T_6)
      for (let ti = 0; ti < m; ti++) {
        if (prevDp[ti]! > bestPrevVal) {
          bestPrevVal = prevDp[ti]!;
          bestPrevIdx = ti;
        }
        curDp[ti] = bestPrevVal + scoreAt(pIdx, ti);
        curBack[ti] = bestPrevIdx;
      }
    }
    prevDp = curDp;
    backPtr.push(curBack);
  }

  let bestEndIdx = 0;
  let bestEndVal = -1e12;
  for (let ti = 0; ti < m; ti++) {
    if (prevDp[ti]! > bestEndVal) {
      bestEndVal = prevDp[ti]!;
      bestEndIdx = ti;
    }
  }

  const chosenIdx = [0, 0, 0, 0, 0];
  let cur = bestEndIdx;
  for (let pIdx = 4; pIdx >= 0; pIdx--) {
    chosenIdx[pIdx] = cur;
    cur = backPtr[pIdx]?.[cur] ?? cur;
  }
  return {
    score: bestEndVal,
    schedule: [
      targets[chosenIdx[0]!]!,
      targets[chosenIdx[1]!]!,
      targets[chosenIdx[2]!]!,
      targets[chosenIdx[3]!]!,
      targets[chosenIdx[4]!]!,
    ],
  };
}

/**
 * Picks the highest-scoring globally monotonic rulebook schedule across 2P..6P,
 * allowing EITHER non-increasing (T_2 >= ... >= T_6) OR non-decreasing (T_2 <= ... <= T_6).
 */
function solveMonotonicSchedule(
  curvesByIdx: readonly (readonly TargetCurvePoint[])[],
  targets: readonly number[],
): [number, number, number, number, number] {
  if (targets.length === 0) return [24, 20, 18, 16, 15];
  const dec = solveMonotonicDirection(curvesByIdx, targets, 'non-increasing');
  const inc = solveMonotonicDirection(curvesByIdx, targets, 'non-decreasing');
  return inc.score > dec.score + 1e-6 ? inc.schedule : dec.schedule;
}

export interface SynthesizedTargetsResult {
  readonly targetOpt: TargetOpt;
  readonly targetCurves: readonly TargetCurvePoint[];
  readonly optimalTargetsByP: Record<number, number>;
}

/**
 * Evaluates the full v2 per-player-count point target response curves (`2P..6P` over
 * `targetMin..targetMax`) on demand from the persisted v2 surrogate models.
 */
export function synthesizeTargetCurvesAndOpt(
  ax: ConfigAxes,
  ctx: SurrogateContext,
  seedKey: string,
): SynthesizedTargetsResult {
  const cfgRange = ctx.activeSweepConfig
    ? resolveTargetRange(ctx.activeSweepConfig)
    : DEFAULT_TARGET_RANGE;
  const tMin = clamp(
    Math.round(ctx.featurePlan.targetMin ?? cfgRange.min),
    TARGET_RANGE_MIN_BOUND,
    TARGET_RANGE_MAX_BOUND,
  );
  const tMax = clamp(
    Math.round(ctx.featurePlan.targetMax ?? cfgRange.max),
    tMin,
    TARGET_RANGE_MAX_BOUND,
  );

  const targets: number[] = [];
  for (let t = tMin; t <= tMax; t++) targets.push(t);

  const canonTargetsByP: Record<number, number> = { 2: 24, 3: 20, 4: 18, 5: 16, 6: 15 };
  const baseAudRow = evalFeatureSparseAvg(ctx.featurePlan, ax, canonTargetsByP);
  const baseCoalition = clamp(
    predictModelMean(ctx.models.get(modelMapKey(0, 'aud:coalition')), baseAudRow, 7.5),
    3.0,
    9.5,
  );

  // Strip trailing target segment so CRN noise depends solely on (ruleOnlyKey, p)
  const keyParts = seedKey.split('|');
  const ruleOnlyKey = keyParts.slice(0, Math.max(0, keyParts.length - 1)).join('|');
  const S = 24;
  const M = METRIC_KEYS.length;
  const curvesByIdx: TargetCurvePoint[][] = [];
  const optimal: number[] = [];
  const atBounds: boolean[] = [];

  for (let pIdx = 0; pIdx < PLAYERS.length; pIdx++) {
    const p = PLAYERS[pIdx]!;
    const canonT = CANON_TARGET_BY_P[p] ?? 18;
    const gP = ctx.bggGradByP[p];

    // Pre-sample S x M Common Random Numbers once per (ruleOnlyKey, p) and reuse across all t
    const randn = makeNormalSampler(hashSeed(`${ruleOnlyKey}:p${p}:crn`));
    const crnZ = new Float64Array(S * M);
    for (let i = 0; i < crnZ.length; i++) crnZ[i] = randn();

    // Predict canonical baseline metrics for delta-based BGG adjustment along target curve
    const canonRow = evalFeatureSparseForCell(ctx.featurePlan, ax, p, canonT);
    const canonMean = emptyMetricRecord();
    for (const mk of METRIC_KEYS) {
      const [lo, hi] = METRIC_BOUNDS[mk];
      const pr = predictModelMeanVar(
        ctx.models.get(modelMapKey(p, mk)),
        canonRow,
        METRIC_BASE_PRIOR_SD[mk],
        mk === 'scoring_rate' ? 0.48 : 0,
      );
      canonMean[mk] = clamp(pr.mean, lo, hi);
    }

    const pts: TargetCurvePoint[] = [];
    for (const t of targets) {
      const row = evalFeatureSparseForCell(ctx.featurePlan, ax, p, t);
      const postMean = emptyMetricRecord();
      const postSd = emptyMetricRecord();
      for (const mk of METRIC_KEYS) {
        const [lo, hi] = METRIC_BOUNDS[mk];
        const pr = predictModelMeanVar(
          ctx.models.get(modelMapKey(p, mk)),
          row,
          METRIC_BASE_PRIOR_SD[mk],
          mk === 'scoring_rate' ? 0.48 : 0,
        );
        postMean[mk] = clamp(pr.mean, lo, hi);
        postSd[mk] = Math.sqrt(pr.variance);
      }

      const pointAi = scoreCellAi(postMean, p);
      const pmDraws = Array.from<number>({ length: S }).fill(0);
      let okCount = 0;
      const tmp = { ...postMean };

      for (let s = 0; s < S; s++) {
        const zOffset = s * M;
        for (let mIdx = 0; mIdx < M; mIdx++) {
          const mk = METRIC_KEYS[mIdx]!;
          const [lo, hi] = METRIC_BOUNDS[mk];
          tmp[mk] = clamp(postMean[mk] + postSd[mk] * crnZ[zOffset + mIdx]!, lo, hi);
        }
        const sc = scoreCellAi(tmp, p);
        pmDraws[s] = sc.pm;
        if (sc.ok) okCount += 1;
      }

      pmDraws.sort((a, b) => a - b);
      const pmMean = pmDraws.reduce((a, b) => a + b, 0) / S;
      const pmVar = pmDraws.reduce((a, x) => a + (x - pmMean) ** 2, 0) / Math.max(1, S - 1);

      let bggDelta = 0;
      if (gP) {
        const dLift =
          0.5 * (postMean.exp_minus_clb - canonMean.exp_minus_clb) +
          0.5 * (postMean.clb_minus_pol - canonMean.clb_minus_pol);
        bggDelta =
          (gP.turns ?? 0) * (postMean.turns - canonMean.turns) +
          (gP.sd_plus_draw ?? 0) * (postMean.sd_plus_draw - canonMean.sd_plus_draw) +
          (gP.unclamp_loss ?? 0) * (postMean.unclamp_loss - canonMean.unclamp_loss) +
          (gP.void_live ?? 0) * (postMean.void_live - canonMean.void_live) +
          (gP.ded ?? 0) * (postMean.ded - canonMean.ded) +
          (gP.max_fizzle ?? 0) * (postMean.max_fizzle - canonMean.max_fizzle) +
          (gP.dead_ends ?? 0) * (postMean.dead_ends - canonMean.dead_ends) +
          (gP.voids ?? 0) * (postMean.voids - canonMean.voids) +
          (gP.skill_lift ?? 0) * dLift +
          (gP.scoring_rate ?? 0) * (postMean.scoring_rate - canonMean.scoring_rate);
      }
      const bggAtT = clamp(baseCoalition + bggDelta, 3.0, 9.5);
      const bggNorm = clamp((bggAtT - 3.0) * 20, 0, 100);
      const jointP = round2(0.55 * pmMean + 0.45 * bggNorm);

      pts.push({
        players: p,
        target: t,
        n: 0,
        isOpt: false,
        pm: round2(pmMean),
        se: round2(Math.sqrt(pmVar)),
        ci90Lo: round2(quantile(pmDraws, 0.05)),
        ci90Hi: round2(quantile(pmDraws, 0.95)),
        turns: round2(postMean.turns),
        p95: Math.round(postMean.p95),
        sdPct: round2(postMean.sd_plus_draw * 100),
        skill: round2(pointAi.sk),
        pacing: round2(pointAi.pc),
        arc: round2(pointAi.ar),
        fairness: round2(pointAi.fr),
        lossPct: round2(postMean.unclamp_loss * 100),
        pOk: round3(okCount / S),
        bggDelta: round4(bggDelta),
        jointP,
      });
    }

    let bestPt = pts[0]!;
    let bestUtil = curvePointUtility(bestPt);
    for (const pt of pts) {
      const util = curvePointUtility(pt);
      if (
        util > bestUtil + 1e-6 ||
        (Math.abs(util - bestUtil) <= 1e-6 &&
          Math.abs(pt.target - canonT) < Math.abs(bestPt.target - canonT))
      ) {
        bestPt = pt;
        bestUtil = util;
      }
    }

    optimal.push(bestPt.target);
    atBounds.push(bestPt.target === tMin || bestPt.target === tMax);
    curvesByIdx.push(pts.map((pt) => (pt.target === bestPt.target ? { ...pt, isOpt: true } : pt)));
  }

  const monotonic = solveMonotonicSchedule(curvesByIdx, targets);
  const targetOpt: TargetOpt = {
    optimal: [optimal[0]!, optimal[1]!, optimal[2]!, optimal[3]!, optimal[4]!],
    monotonic,
    atBounds: [atBounds[0]!, atBounds[1]!, atBounds[2]!, atBounds[3]!, atBounds[4]!],
    range: [tMin, tMax],
  };

  const optimalTargetsByP: Record<number, number> = {
    2: optimal[0]!,
    3: optimal[1]!,
    4: optimal[2]!,
    5: optimal[3]!,
    6: optimal[4]!,
  };

  return {
    targetOpt,
    targetCurves: curvesByIdx.flat(),
    optimalTargetsByP,
  };
}

/**
 * Scores ANY arbitrary ruleset key on demand from the persisted SQLite ridge surrogate models
 * in `< 1 ms` with 32 seeded MC draws — returning a full `JointRecord` + `JointConfigDetail`.
 */
export function scoreConfigOnDemand(
  key: string,
  ctx: SurrogateContext,
): { record: JointRecord; detail: JointConfigDetail } | null {
  const parsed = parseConfigKey(key, ctx.activeSweepConfig);
  if (!parsed) return null;

  const isV2 = ctx.featurePlan.version === 2;
  let synthV2: SynthesizedTargetsResult | null = null;
  let effectiveTargetsByP = parsed.targetsByP;

  if (isV2) {
    synthV2 = synthesizeTargetCurvesAndOpt(parsed.axes, ctx, key);
    if (parsed.targetSeg === 'opt') {
      effectiveTargetsByP = synthV2.optimalTargetsByP;
    }
  }

  const audRow = isV2
    ? evalFeatureSparseAvg(ctx.featurePlan, parsed.axes, effectiveTargetsByP)
    : evalFeatureSparse(ctx.featurePlan, parsed.axes, effectiveTargetsByP, parsed.ladderId);

  const S = 32;
  const randn = makeNormalSampler(hashSeed(key));
  const meanByP = new Map<number, Record<CellMetricKey, number>>();
  const pmDrawsByP = new Map<number, Float32Array>();
  const bggDeltaByP = new Map<number, Float32Array>();
  const okDrawsByP = new Map<number, Uint8Array>();
  const cells: PlayerCell[] = [];

  for (const p of PLAYERS) {
    const targetP = effectiveTargetsByP[p] ?? CANON_TARGET_BY_P[p] ?? 18;
    const row = isV2 ? evalFeatureSparseForCell(ctx.featurePlan, parsed.axes, p, targetP) : audRow;
    const postMean = emptyMetricRecord();
    const postSd = emptyMetricRecord();
    for (const mk of METRIC_KEYS) {
      const [lo, hi] = METRIC_BOUNDS[mk];
      const model = ctx.models.get(modelMapKey(p, mk));
      const pr = predictModelMeanVar(
        model,
        row,
        METRIC_BASE_PRIOR_SD[mk],
        mk === 'scoring_rate' ? 0.48 : 0,
      );
      postMean[mk] = clamp(pr.mean, lo, hi);
      postSd[mk] = Math.sqrt(pr.variance);
    }
    meanByP.set(p, postMean);

    const pointAi = scoreCellAi(postMean, p);
    const pmDraws = new Float32Array(S);
    const bggDraws = new Float32Array(S);
    const okDraws = new Uint8Array(S);
    const gP = ctx.bggGradByP[p];
    const tmp = { ...postMean };

    for (let s = 0; s < S; s++) {
      for (const mk of METRIC_KEYS) {
        const [lo, hi] = METRIC_BOUNDS[mk];
        tmp[mk] = clamp(postMean[mk] + postSd[mk] * randn(), lo, hi);
      }
      const sc = scoreCellAi(tmp, p);
      pmDraws[s] = sc.pm;
      okDraws[s] = sc.ok ? 1 : 0;
      if (gP) {
        const dLift =
          0.5 * (tmp.exp_minus_clb - postMean.exp_minus_clb) +
          0.5 * (tmp.clb_minus_pol - postMean.clb_minus_pol);
        bggDraws[s] =
          (gP.turns ?? 0) * (tmp.turns - postMean.turns) +
          (gP.sd_plus_draw ?? 0) * (tmp.sd_plus_draw - postMean.sd_plus_draw) +
          (gP.unclamp_loss ?? 0) * (tmp.unclamp_loss - postMean.unclamp_loss) +
          (gP.void_live ?? 0) * (tmp.void_live - postMean.void_live) +
          (gP.ded ?? 0) * (tmp.ded - postMean.ded) +
          (gP.max_fizzle ?? 0) * (tmp.max_fizzle - postMean.max_fizzle) +
          (gP.dead_ends ?? 0) * (tmp.dead_ends - postMean.dead_ends) +
          (gP.voids ?? 0) * (tmp.voids - postMean.voids) +
          (gP.skill_lift ?? 0) * dLift +
          (gP.scoring_rate ?? 0) * (tmp.scoring_rate - postMean.scoring_rate);
      }
    }
    pmDrawsByP.set(p, pmDraws);
    bggDeltaByP.set(p, bggDraws);
    okDrawsByP.set(p, okDraws);

    const cellPmMean = pmDraws.reduce((acc, x) => acc + x, 0) / S;

    cells.push({
      p,
      t: targetP,
      n: 0,
      pm: round2(cellPmMean),
      sk: round2(pointAi.sk),
      pc: round2(pointAi.pc),
      ar: round2(pointAi.ar),
      fr: round2(pointAi.fr),
      tr: round2(postMean.turns),
      p95: Math.round(postMean.p95),
      sd: round2(postMean.sd_plus_draw * 100),
      ls: round2(postMean.unclamp_loss * 100),
      vl: round2(postMean.void_live),
      de: round2(postMean.ded),
      ok: pointAi.ok,
    });
  }

  const aud = (metric: string, fallback: number, lo: number, hi: number): number =>
    clamp(predictModelMean(ctx.models.get(modelMapKey(0, metric)), audRow, fallback), lo, hi);

  const coalition = round3(aud('aud:coalition', 7.5, 3.0, 9.5));
  const coreBgg = round3(aud('aud:coreBgg', coalition, 3.0, 9.5));
  const addrBgg = round3(aud('aud:addrBgg', coalition, 3.0, 9.5));
  const buyerBgg = round3(aud('aud:buyerBgg', coalition, 3.0, 9.5));
  const churnPct = round2(aud('aud:churnPct', 2.0, 0, 100));
  const strategy24p = round3(aud('aud:strategy24p', coalition, 3.0, 9.5));
  const social46p = round3(aud('aud:social46p', coalition, 3.0, 9.5));
  const lossAversion = round3(aud('aud:lossAversion', 0.05, 0, 1.0));
  const teachMin = round2(aud('aud:teachMin', 6.0, 1.5, 25.0));
  const weight = round2(aud('aud:weight', 2.15, 1.0, 4.5));
  const playTimeMin = Math.round(aud('aud:playTimeMin', 26, 10, 120));

  const cohorts = ctx.cohortIds.map((id) => ({
    id,
    bgg: round3(aud(`aud:coh:${id}:bgg`, coalition, 3.0, 9.5)),
    churn: round2(aud(`aud:coh:${id}:churn`, churnPct, 0, 100)),
  }));

  const ai5Draws = Array.from<number>({ length: S }).fill(0);
  const bggDraws = Array.from<number>({ length: S }).fill(0);
  const joint5Draws = Array.from<number>({ length: S }).fill(0);
  let okAllCount = 0;

  for (let s = 0; s < S; s++) {
    let sumAi = 0;
    let sumBggDelta = 0;
    let allOk = true;
    for (const p of PLAYERS) {
      sumAi += pmDrawsByP.get(p)![s]!;
      sumBggDelta += bggDeltaByP.get(p)![s]!;
      if (okDrawsByP.get(p)![s] === 0) allOk = false;
    }
    const ai5 = sumAi / 5;
    const bgg = clamp(coalition + sumBggDelta, 3.0, 9.5);
    const bggNorm = clamp((bgg - 3.0) * 20, 0, 100);
    ai5Draws[s] = ai5;
    bggDraws[s] = bgg;
    joint5Draws[s] = 0.55 * ai5 + 0.45 * bggNorm;
    if (allOk) okAllCount += 1;
  }

  ai5Draws.sort((a, b) => a - b);
  bggDraws.sort((a, b) => a - b);
  joint5Draws.sort((a, b) => a - b);

  const aiMean = ai5Draws.reduce((a, b) => a + b, 0) / S;
  const aiVar = ai5Draws.reduce((a, x) => a + (x - aiMean) ** 2, 0) / Math.max(1, S - 1);
  const jMean = joint5Draws.reduce((a, b) => a + b, 0) / S;
  const jVar = joint5Draws.reduce((a, x) => a + (x - jMean) ** 2, 0) / Math.max(1, S - 1);

  const c2 = cells[0]!;
  const c4 = cells[2]!;
  const c6 = cells[4]!;
  const eb246 = round2((c2.pm + c4.pm + c6.pm) / 3);
  const eb5 = round2(aiMean);
  const bggNormBase = clamp((coalition - 3.0) * 20, 0, 100);
  const jointScore = round2(0.55 * eb246 + 0.45 * bggNormBase);
  const jointScore5p = round2(jMean);

  const avgOf = (fn: (c: PlayerCell) => number) =>
    cells.reduce((acc, c) => acc + fn(c), 0) / cells.length;

  const { poll, bestAt, sweetMaxP } = predictPoll(parsed.axes, meanByP);
  const pGatePass = round3(okAllCount / S);

  const labelSource: ParsedConfigKey = {
    ...parsed,
    targetsByP: effectiveTargetsByP,
  };

  const record: JointRecord = {
    key,
    id: `surr-${hashSeed(key).toString(36)}`,
    label: buildConfigLabel(labelSource),
    tags: ['surrogate-on-demand'],
    axes: parsed.axes,
    coherent: parsed.coherent,
    okAll: pGatePass >= 0.5 && cells.every((c) => c.ok),
    ai: {
      raw: eb5,
      raw246: eb246,
      eb246,
      eb5,
      se: round2(Math.sqrt(aiVar)),
      ci90Lo: round2(quantile(ai5Draws, 0.05)),
      ci90Hi: round2(quantile(ai5Draws, 0.95)),
      avgN: 0,
      skill: round2(avgOf((c) => c.sk)),
      pacing: round2(avgOf((c) => c.pc)),
      arc: round2(avgOf((c) => c.ar)),
      fairness: round2(avgOf((c) => c.fr)),
      turns: round2(avgOf((c) => c.tr)),
      p95: Math.round(avgOf((c) => c.p95)),
      sdPct: round2(avgOf((c) => c.sd)),
      lossPct: round2(avgOf((c) => c.ls)),
      vl: round2(avgOf((c) => c.vl)),
      ded: round2(avgOf((c) => c.de)),
    },
    cellCount: 5,
    cells: [],
    audience: {
      coalition,
      bggNorm100: round2(bggNormBase),
      coreBgg,
      addrBgg,
      buyerBgg,
      churnPct,
      strategy24p,
      social46p,
      lossAversion,
      teachMin,
      weight,
      playTimeMin,
      sweetMaxP,
      bestAt,
      paretoAudience: false,
      frictions: [],
      cohorts: [],
      poll: [],
    },
    jointScore,
    jointScore5p,
    jointParetoStd: false,
    bayes: {
      source: 'surrogate',
      joint5Mean: round2(jMean),
      joint5Sd: round2(Math.sqrt(jVar)),
      joint5Ci90: [round2(quantile(joint5Draws, 0.05)), round2(quantile(joint5Draws, 0.95))],
      joint5Ci95: [round2(quantile(joint5Draws, 0.025)), round2(quantile(joint5Draws, 0.975))],
      bggCi90: [round3(quantile(bggDraws, 0.05)), round3(quantile(bggDraws, 0.95))],
      pGatePass,
      pPareto: 0,
      pTopK: 0,
      acquisitionScore: 0,
      acquisitionBucket: 'coverage',
      minCellN: 0,
      maxCellN: 0,
      totalGames: 0,
      ...(synthV2 ? { targetOpt: synthV2.targetOpt } : {}),
    },
  };

  const detail: JointConfigDetail = {
    key,
    cells,
    cohorts,
    poll,
    frictions: [],
    ...(synthV2 ? { targetOpt: synthV2.targetOpt, targetCurves: synthV2.targetCurves } : {}),
  };

  return { record, detail };
}
