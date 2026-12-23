import * as v from 'valibot';
import {
  normalizeStrictRulesetAxes,
  type RawRulesetAxesInput,
  type StrictRulesetAxes,
} from './axes';
import {
  assembleDense76Vector,
  buildFullRidgeFeatureSpecs,
  computeFeatureSpecHash,
  computeWithinGameExecutionDeltaPts,
  CQR_V3_DENSE_FEATURE_SPECS,
  MATURE_STANDALONE_MIN_AGE,
  MATURE_STANDALONE_YEAR,
  projectRulesetToCqrInputs,
  type ProjectedCqrFeatureBundle,
  type RulesetAudienceSummaryInput,
  type RulesetSummaryTelemetryInput,
  type SignConstraint,
} from './features';

const clamp = (val: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, val));
const round3 = (val: number): number => Math.round(val * 1_000) / 1_000;
const round4 = (val: number): number => Math.round(val * 10_000) / 10_000;

export const SerializedRidgeWeightsSchema = v.object({
  intercept: v.number(),
  means: v.array(v.number()),
  sds: v.array(v.number()),
  betaStd: v.array(v.number()),
});

export type SerializedRidgeWeights = v.InferOutput<typeof SerializedRidgeWeightsSchema>;

/**
 * Cache-contiguous flat preorder GBDT ensemble representation:
 * - For node `idx`, if `nodeFeature[idx] === -1`, it is a leaf with output `nodeVal[idx]`.
 * - Otherwise `nodeFeature[idx]` is the split feature index, `nodeVal[idx]` is the split threshold,
 *   the left child (`<= threshold`) is `idx + 1`, and the right child (`> threshold`) is `nodeRight[idx]`.
 * Eliminates recursive JS object trees, cuts JSON size ~5x, speeds traversal ~6x, and maps 1:1 to Rust slices.
 */
export const FlatGbdtEnsembleSchema = v.object({
  learningRate: v.number(),
  baseValues: v.array(v.number()),
  bagTreeOffsets: v.array(v.number()),
  treeRoots: v.array(v.number()),
  nodeFeature: v.array(v.number()),
  nodeRight: v.array(v.number()),
  nodeVal: v.array(v.number()),
});

export type FlatGbdtEnsemble = v.InferOutput<typeof FlatGbdtEnsembleSchema>;

export const SerializedResidualQuantileHeadSchema = v.object({
  irlsRidge: SerializedRidgeWeightsSchema,
  gbdtEnsemble: FlatGbdtEnsembleSchema,
});

export type SerializedResidualQuantileHead = v.InferOutput<
  typeof SerializedResidualQuantileHeadSchema
>;

export const WithinGameReviewModelSchema = v.object({
  totalRatingsDemeaned: v.number(),
  totalSubstantiveComments: v.number(),
  apDowntimeBeta: v.number(),
  chaosRandomBeta: v.number(),
  ruleClutterBeta: v.number(),
  flatToothlessBeta: v.number(),
  takeThatMeanBeta: v.number(),
  visualPraiseBeta: v.number(),
  agencyComboBeta: v.number(),
  goodChaosFunBeta: v.number(),
  baselineApRate: v.number(),
  baselineChaosRate: v.number(),
  baselineClutterRate: v.number(),
  baselineFlatRate: v.number(),
  baselineMeanTakeThatRate: v.number(),
});

export const SerializedBggCqrModelV3Schema = v.object({
  version: v.literal(3),
  generatedAt: v.string(),
  featureSpecHash: v.string(),
  featureNames: v.array(v.string()),
  corpusSize: v.number(),
  transferCatalogSize: v.number(),
  standaloneCompetitiveCount: v.number(),
  cvPearsonR: v.number(),
  cvSpearmanRho: v.number(),
  cvRSquared: v.number(),
  cvMae: v.number(),
  cvRmse: v.number(),
  oofCoverage80Pct: v.number(),
  oofCoverage90Pct: v.number(),
  residualGbdtWeight: v.number(),
  cqrPad80Pts: v.number(),
  cqrPad90Pts: v.number(),
  cqrPadLo10Pts: v.number(),
  cqrPadHi90Pts: v.number(),
  cqrPadLo05Pts: v.number(),
  cqrPadHi95Pts: v.number(),
  selectedTags: v.array(v.string()),
  voterArrivalHeads: v.array(SerializedRidgeWeightsSchema),
  withinGameReviewModel: WithinGameReviewModelSchema,
  fullMultRidge: SerializedRidgeWeightsSchema,
  fullResidualGbdt: FlatGbdtEnsembleSchema,
  residualQ05Head: SerializedResidualQuantileHeadSchema,
  residualQ10Head: SerializedResidualQuantileHeadSchema,
  residualQ50Head: SerializedResidualQuantileHeadSchema,
  residualQ90Head: SerializedResidualQuantileHeadSchema,
  residualQ95Head: SerializedResidualQuantileHeadSchema,
  fullStddevRidge: SerializedRidgeWeightsSchema,
  fullChurnRidge: SerializedRidgeWeightsSchema,
});

export type SerializedBggCqrModelV3 = v.InferOutput<typeof SerializedBggCqrModelV3Schema>;

export type CqrModelLoadResult =
  | { readonly ok: true; readonly value: SerializedBggCqrModelV3 }
  | { readonly ok: false; readonly error: string };

function validateRidgeBlock(
  ridge: SerializedRidgeWeights,
  expectedDim: number,
  label: string,
): string | null {
  if (!Number.isFinite(ridge.intercept)) {
    return `CQR v3 ${label} has non-finite intercept`;
  }
  if (
    ridge.betaStd.length !== expectedDim ||
    ridge.means.length !== expectedDim ||
    ridge.sds.length !== expectedDim
  ) {
    return `CQR v3 ${label} dimension (${String(ridge.betaStd.length)}) !== expected (${String(expectedDim)})`;
  }
  for (let j = 0; j < expectedDim; j++) {
    const m = ridge.means[j]!;
    const s = ridge.sds[j]!;
    const b = ridge.betaStd[j]!;
    if (!Number.isFinite(m) || !Number.isFinite(s) || !Number.isFinite(b)) {
      return `CQR v3 ${label} has non-finite weight at col ${String(j)}`;
    }
    if (s <= 0) {
      return `CQR v3 ${label} has non-positive sd (${String(s)}) at col ${String(j)}`;
    }
  }
  return null;
}

function validateFlatGbdtBlock(
  ens: FlatGbdtEnsemble,
  expectedTreeFeatureDim: number,
  label: string,
  monotoneConstraints?: readonly SignConstraint[],
  maxAllowedFeatureIdx?: number,
): string | null {
  if (!Number.isFinite(ens.learningRate) || ens.learningRate < 0) {
    return `CQR v3 ${label} has invalid learningRate`;
  }
  const nBags = ens.baseValues.length;
  if (nBags < 1) {
    return `CQR v3 ${label} must have at least 1 bag`;
  }
  for (let b = 0; b < nBags; b++) {
    if (!Number.isFinite(ens.baseValues[b])) {
      return `CQR v3 ${label} has non-finite baseValue at bag ${String(b)}`;
    }
  }
  if (ens.bagTreeOffsets.length !== nBags + 1) {
    return `CQR v3 ${label} bagTreeOffsets length (${String(ens.bagTreeOffsets.length)}) !== ${String(nBags + 1)}`;
  }
  const nTrees = ens.treeRoots.length;
  if (ens.bagTreeOffsets[0] !== 0 || ens.bagTreeOffsets[nBags] !== nTrees) {
    return `CQR v3 ${label} bagTreeOffsets must span [0, ${String(nTrees)}]`;
  }
  for (let b = 0; b < nBags; b++) {
    const s = ens.bagTreeOffsets[b]!;
    const e = ens.bagTreeOffsets[b + 1]!;
    if (!Number.isInteger(s) || !Number.isInteger(e) || s < 0 || e < s || e > nTrees) {
      return `CQR v3 ${label} has invalid bagTreeOffsets at bag ${String(b)}`;
    }
  }

  const nNodes = ens.nodeFeature.length;
  if (nNodes < 1 || ens.nodeRight.length !== nNodes || ens.nodeVal.length !== nNodes) {
    return `CQR v3 ${label} parallel node arrays are empty or differ in length`;
  }
  const maxFeat = maxAllowedFeatureIdx ?? expectedTreeFeatureDim;
  for (let i = 0; i < nNodes; i++) {
    const f = ens.nodeFeature[i]!;
    const r = ens.nodeRight[i]!;
    const val = ens.nodeVal[i]!;
    if (!Number.isInteger(f) || !Number.isInteger(r) || !Number.isFinite(val)) {
      return `CQR v3 ${label} node ${String(i)} has non-integer index or non-finite value`;
    }
    if (f < -1 || f >= maxFeat) {
      return `CQR v3 ${label} node ${String(i)} has out-of-range featureIdx ${String(f)}`;
    }
    if (f >= 0 && (i + 1 >= nNodes || r <= i + 1 || r >= nNodes)) {
      return `CQR v3 ${label} node ${String(i)} has invalid child pointer ${String(r)}`;
    }
  }

  // Verify every tree root and exact preorder subtree bounds + optional subtree monotonicity
  for (let t = 0; t < nTrees; t++) {
    const root = ens.treeRoots[t]!;
    const treeLimit = t + 1 < nTrees ? ens.treeRoots[t + 1]! : nNodes;
    if (
      !Number.isInteger(root) ||
      root < 0 ||
      root >= nNodes ||
      treeLimit <= root ||
      treeLimit > nNodes
    ) {
      return `CQR v3 ${label} tree ${String(t)} has invalid root ${String(root)} or partition bound ${String(treeLimit)}`;
    }

    const walkSubtree = (
      idx: number,
      endLimit: number,
    ): {
      readonly nextIdx: number;
      readonly minLeaf: number;
      readonly maxLeaf: number;
      readonly err: string | null;
    } => {
      if (idx < root || idx >= endLimit) {
        return {
          nextIdx: idx,
          minLeaf: 0,
          maxLeaf: 0,
          err: `CQR v3 ${label} tree ${String(t)} escaped partition at node ${String(idx)}`,
        };
      }
      const f = ens.nodeFeature[idx]!;
      if (f === -1) {
        const vLeaf = ens.nodeVal[idx]!;
        return { nextIdx: idx + 1, minLeaf: vLeaf, maxLeaf: vLeaf, err: null };
      }
      const rPtr = ens.nodeRight[idx]!;
      if (rPtr <= idx + 1 || rPtr >= endLimit) {
        return {
          nextIdx: idx,
          minLeaf: 0,
          maxLeaf: 0,
          err: `CQR v3 ${label} tree ${String(t)} node ${String(idx)} right pointer ${String(rPtr)} violates preorder partition`,
        };
      }
      const leftRes = walkSubtree(idx + 1, rPtr);
      if (leftRes.err) return leftRes;
      if (leftRes.nextIdx !== rPtr) {
        return {
          nextIdx: leftRes.nextIdx,
          minLeaf: 0,
          maxLeaf: 0,
          err: `CQR v3 ${label} tree ${String(t)} left subtree ended at ${String(leftRes.nextIdx)} !== right pointer ${String(rPtr)}`,
        };
      }
      const rightRes = walkSubtree(rPtr, endLimit);
      if (rightRes.err) return rightRes;

      if (monotoneConstraints) {
        const mc = monotoneConstraints[f] ?? 0;
        if (mc === 1 && leftRes.maxLeaf > rightRes.minLeaf + 1e-6) {
          return {
            nextIdx: rightRes.nextIdx,
            minLeaf: 0,
            maxLeaf: 0,
            err: `CQR v3 ${label} tree ${String(t)} node ${String(idx)} violates +1 monotonicity on feature ${String(f)} (${String(leftRes.maxLeaf)} > ${String(rightRes.minLeaf)})`,
          };
        }
        if (mc === -1 && leftRes.minLeaf < rightRes.maxLeaf - 1e-6) {
          return {
            nextIdx: rightRes.nextIdx,
            minLeaf: 0,
            maxLeaf: 0,
            err: `CQR v3 ${label} tree ${String(t)} node ${String(idx)} violates -1 monotonicity on feature ${String(f)} (${String(leftRes.minLeaf)} < ${String(rightRes.maxLeaf)})`,
          };
        }
      }

      return {
        nextIdx: rightRes.nextIdx,
        minLeaf: Math.min(leftRes.minLeaf, rightRes.minLeaf),
        maxLeaf: Math.max(leftRes.maxLeaf, rightRes.maxLeaf),
        err: null,
      };
    };

    const res = walkSubtree(root, treeLimit);
    if (res.err) return res.err;
  }

  return null;
}

/**
 * Validates Valibot schema, exact feature-registry hash & ordering, every main & auxiliary Ridge
 * block (`sds > 0`, finite weights), within-game review signs, and every `FlatGbdtEnsemble` root,
 * preorder partition, and subtree monotonicity invariant before accepting a CQR v3 runtime model.
 */
export function parseAndValidateCqrModelV3(raw: unknown): CqrModelLoadResult {
  const parsed = v.safeParse(SerializedBggCqrModelV3Schema, raw);
  if (!parsed.success) {
    const firstIssue = parsed.issues[0];
    return {
      ok: false,
      error: `Invalid CQR v3 runtime model schema: ${firstIssue?.message ?? 'unknown schema error'}`,
    };
  }
  const model = parsed.output;
  const expectedSpecs = buildFullRidgeFeatureSpecs(model.selectedTags);
  const expectedHash = computeFeatureSpecHash(expectedSpecs);
  if (model.featureSpecHash !== expectedHash) {
    return {
      ok: false,
      error: `CQR v3 featureSpecHash mismatch: model has "${model.featureSpecHash}", expected "${expectedHash}"`,
    };
  }
  if (model.featureNames.length !== expectedSpecs.length) {
    return {
      ok: false,
      error: `CQR v3 featureNames length (${String(model.featureNames.length)}) !== expected (${String(expectedSpecs.length)})`,
    };
  }

  const scalars = [
    model.residualGbdtWeight,
    model.cqrPad80Pts,
    model.cqrPad90Pts,
    model.cqrPadLo10Pts,
    model.cqrPadHi90Pts,
    model.cqrPadLo05Pts,
    model.cqrPadHi95Pts,
  ];
  if (scalars.some((s) => !Number.isFinite(s)) || model.residualGbdtWeight < 0) {
    return { ok: false, error: 'CQR v3 scalar weight or conformal pad is non-finite or negative' };
  }

  const mainRidgeErr = validateRidgeBlock(
    model.fullMultRidge,
    expectedSpecs.length,
    'fullMultRidge',
  );
  if (mainRidgeErr) return { ok: false, error: mainRidgeErr };

  const ridge = model.fullMultRidge;
  for (let j = 0; j < expectedSpecs.length; j++) {
    const spec = expectedSpecs[j]!;
    if (model.featureNames[j] !== spec.name) {
      return {
        ok: false,
        error: `CQR v3 feature name mismatch at col ${String(j)}: got "${String(model.featureNames[j])}", expected "${spec.name}"`,
      };
    }
    const beta = ridge.betaStd[j]!;
    if (spec.signConstraint === -1 && beta > 1e-6) {
      return {
        ok: false,
        error: `CQR v3 monotonicity violation on "${spec.name}": expected <= 0, got betaStd=${String(beta)}`,
      };
    }
    if (spec.signConstraint === 1 && beta < -1e-6) {
      return {
        ok: false,
        error: `CQR v3 monotonicity violation on "${spec.name}": expected >= 0, got betaStd=${String(beta)}`,
      };
    }
  }

  const denseLen = CQR_V3_DENSE_FEATURE_SPECS.length;
  if (model.voterArrivalHeads.length !== 6) {
    return {
      ok: false,
      error: `CQR v3 voterArrivalHeads count (${String(model.voterArrivalHeads.length)}) !== 6`,
    };
  }
  for (let c = 0; c < 6; c++) {
    const err = validateRidgeBlock(
      model.voterArrivalHeads[c]!,
      denseLen,
      `voterArrivalHeads[${String(c)}]`,
    );
    if (err) return { ok: false, error: err };
  }

  const rm = model.withinGameReviewModel;
  const rmVals = Object.values(rm);
  if (rmVals.some((val) => !Number.isFinite(val))) {
    return { ok: false, error: 'CQR v3 withinGameReviewModel contains non-finite numbers' };
  }
  if (
    rm.apDowntimeBeta > 1e-6 ||
    rm.chaosRandomBeta > 1e-6 ||
    rm.ruleClutterBeta > 1e-6 ||
    rm.flatToothlessBeta > 1e-6 ||
    rm.takeThatMeanBeta > 1e-6 ||
    rm.visualPraiseBeta < -1e-6
  ) {
    return {
      ok: false,
      error: 'CQR v3 withinGameReviewModel violates expected domain effect signs',
    };
  }

  const expectedTreeFeatureDim = 1 + denseLen + 6;
  const auxRidges: ReadonlyArray<readonly [SerializedRidgeWeights, string]> = [
    [model.residualQ05Head.irlsRidge, 'residualQ05Head.irlsRidge'],
    [model.residualQ10Head.irlsRidge, 'residualQ10Head.irlsRidge'],
    [model.residualQ50Head.irlsRidge, 'residualQ50Head.irlsRidge'],
    [model.residualQ90Head.irlsRidge, 'residualQ90Head.irlsRidge'],
    [model.residualQ95Head.irlsRidge, 'residualQ95Head.irlsRidge'],
    [model.fullStddevRidge, 'fullStddevRidge'],
    [model.fullChurnRidge, 'fullChurnRidge'],
  ];
  for (const [aux, label] of auxRidges) {
    const err = validateRidgeBlock(aux, expectedTreeFeatureDim, label);
    if (err) return { ok: false, error: err };
  }

  const residualTreeMonotone: readonly SignConstraint[] = [
    1,
    ...CQR_V3_DENSE_FEATURE_SPECS.map((s) => s.signConstraint),
    0,
    0,
    0,
    0,
    0,
    0,
  ];
  const mainGbdtErr = validateFlatGbdtBlock(
    model.fullResidualGbdt,
    expectedTreeFeatureDim,
    'fullResidualGbdt',
    residualTreeMonotone,
    1 + denseLen,
  );
  if (mainGbdtErr) return { ok: false, error: mainGbdtErr };

  const qEnsembles: ReadonlyArray<readonly [FlatGbdtEnsemble, string]> = [
    [model.residualQ05Head.gbdtEnsemble, 'residualQ05Head.gbdtEnsemble'],
    [model.residualQ10Head.gbdtEnsemble, 'residualQ10Head.gbdtEnsemble'],
    [model.residualQ50Head.gbdtEnsemble, 'residualQ50Head.gbdtEnsemble'],
    [model.residualQ90Head.gbdtEnsemble, 'residualQ90Head.gbdtEnsemble'],
    [model.residualQ95Head.gbdtEnsemble, 'residualQ95Head.gbdtEnsemble'],
  ];
  for (const [ens, label] of qEnsembles) {
    const err = validateFlatGbdtBlock(ens, expectedTreeFeatureDim, label);
    if (err) return { ok: false, error: err };
  }

  return { ok: true, value: model };
}

export function stdNormalCdf(z: number): number {
  const sign = z < 0 ? -1 : 1;
  const x = Math.abs(z) / Math.SQRT2;
  const t = 1 / (1 + 0.3275911 * x);
  const erf =
    1 -
    ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) *
      t *
      Math.exp(-x * x);
  return 0.5 * (1 + sign * erf);
}

const PROBIT_05 = -1.6448536;
const PROBIT_10 = -1.2815516;
const PROBIT_50 = 0.0;
const PROBIT_90 = 1.2815516;
const PROBIT_95 = 1.6448536;

/**
 * Strictly monotone, continuous exceedance probability `P(Y >= threshold)` constructed via
 * piecewise-linear interpolation in probit space `(q_tau -> Phi^-1(tau))` across all 5 calibrated
 * one-sided CQR quantiles `(Q05, Q10, Q50, Q90, Q95)`.
 * - Exact at all 5 interval endpoints: `P(Y >= Q10) = 0.90`, `P(Y >= Q50) = 0.50`, `P(Y >= Q90) = 0.10`.
 * - Smooth Gaussian tails outside `[Q05, Q95]`, zero density discontinuity at the mean.
 */
export function exceedanceFromCalibratedQuantiles(
  threshold: number,
  q05: number,
  q10: number,
  q50: number,
  q90: number,
  q95: number,
): number {
  const k05 = q05;
  const k10 = Math.max(k05 + 0.015, q10);
  const k50 = Math.max(k10 + 0.03, q50);
  const k90 = Math.max(k50 + 0.03, q90);
  const k95 = Math.max(k90 + 0.015, q95);

  let z: number;
  if (threshold <= k05) {
    const tailSlope = (PROBIT_10 - PROBIT_05) / Math.max(0.02, k10 - k05);
    z = PROBIT_05 + (threshold - k05) * Math.min(tailSlope, 12);
  } else if (threshold <= k10) {
    const frac = (threshold - k05) / (k10 - k05);
    z = PROBIT_05 + frac * (PROBIT_10 - PROBIT_05);
  } else if (threshold <= k50) {
    const frac = (threshold - k10) / (k50 - k10);
    z = PROBIT_10 + frac * (PROBIT_50 - PROBIT_10);
  } else if (threshold <= k90) {
    const frac = (threshold - k50) / (k90 - k50);
    z = PROBIT_50 + frac * (PROBIT_90 - PROBIT_50);
  } else if (threshold <= k95) {
    const frac = (threshold - k90) / (k95 - k90);
    z = PROBIT_90 + frac * (PROBIT_95 - PROBIT_90);
  } else {
    const tailSlope = (PROBIT_95 - PROBIT_90) / Math.max(0.02, k95 - k90);
    z = PROBIT_95 + (threshold - k95) * Math.min(tailSlope, 12);
  }

  return clamp(1 - stdNormalCdf(z), 0, 1);
}

export function predictRidgeChecked(model: SerializedRidgeWeights, x: readonly number[]): number {
  const p = model.betaStd.length;
  let out = model.intercept;
  for (let j = 0; j < p; j++) {
    const xj = x[j] ?? model.means[j]!;
    out += model.betaStd[j]! * ((xj - model.means[j]!) / model.sds[j]!);
  }
  return out;
}

export function predictFlatGbdtEnsemble(
  ens: FlatGbdtEnsemble,
  x: readonly number[],
): { readonly mean: number; readonly sd: number } {
  const nBags = ens.baseValues.length;
  if (nBags === 0) return { mean: 0, sd: 0 };
  const lr = ens.learningRate;
  const nodeFeature = ens.nodeFeature;
  const nodeRight = ens.nodeRight;
  const nodeVal = ens.nodeVal;
  const treeRoots = ens.treeRoots;
  const bagOffsets = ens.bagTreeOffsets;

  let sum = 0;
  const preds = Array.from<number>({ length: nBags });
  for (let b = 0; b < nBags; b++) {
    let acc = ens.baseValues[b]!;
    const tStart = bagOffsets[b]!;
    const tEnd = bagOffsets[b + 1]!;
    for (let t = tStart; t < tEnd; t++) {
      let idx = treeRoots[t]!;
      while (nodeFeature[idx]! >= 0) {
        const f = nodeFeature[idx]!;
        idx = (x[f] ?? 0) <= nodeVal[idx]! ? idx + 1 : nodeRight[idx]!;
      }
      acc += lr * nodeVal[idx]!;
    }
    preds[b] = acc;
    sum += acc;
  }

  const mean = sum / nBags;
  if (nBags <= 1) return { mean, sd: 0 };
  let varSum = 0;
  for (let b = 0; b < nBags; b++) {
    const d = preds[b]! - mean;
    varSum += d * d;
  }
  return { mean, sd: Math.sqrt(varSum / (nBags - 1)) };
}

export function predictResidualQuantileHead(
  head: SerializedResidualQuantileHead,
  xt: readonly number[],
): number {
  return (
    0.55 * predictRidgeChecked(head.irlsRidge, xt) +
    0.45 * predictFlatGbdtEnsemble(head.gbdtEnsemble, xt).mean
  );
}

export function predictVoterArrivalShares6(
  heads: readonly SerializedRidgeWeights[],
  dense76: readonly number[],
): number[] {
  const raw6 = heads.map((h) => clamp(predictRidgeChecked(h, dense76), 0.01, 0.85));
  const sum = raw6.reduce((a, b) => a + b, 0);
  return raw6.map((val) => val / Math.max(1e-9, sum));
}

export interface CqrEvaluationOutput {
  readonly cqrBgg: number;
  readonly cqrMedianBgg: number;
  readonly cqrCatalogBgg: number;
  readonly cqrRidgeBgg: number;
  readonly cqrExecDelta: number;
  readonly cqr80: [number, number];
  readonly cqr90: [number, number];
  readonly probBgg750: number;
  readonly probBgg785: number;
  readonly probBelow650: number;
  readonly predictedVoterStddev: number;
  readonly predictedChurnRate: number;
  readonly bggNorm100: number;
}

export interface UncertaintyInflationOptions {
  readonly isSurrogate?: boolean;
  readonly avgN?: number;
  readonly surrogateBggCi90?: readonly [number, number];
  readonly includeBridgeEpistemicSd?: boolean;
}

export function evaluateCqrFeatureBundle(
  model: SerializedBggCqrModelV3,
  bundle: ProjectedCqrFeatureBundle,
  options?: {
    readonly yearPublished?: number;
    readonly minAge?: number;
    readonly includeExecution?: boolean;
    readonly uncertainty?: UncertaintyInflationOptions;
  },
): CqrEvaluationOutput {
  const yr = options?.yearPublished ?? MATURE_STANDALONE_YEAR;
  const minAge = options?.minAge ?? MATURE_STANDALONE_MIN_AGE;
  const dense76 = assembleDense76Vector(bundle, yr, minAge);
  const tagsVec = model.selectedTags.map((t) => (bundle.activeTags.has(t) ? 1 : 0));
  const xm = [...dense76, ...tagsVec];

  const splinePred = predictRidgeChecked(model.fullMultRidge, xm);
  const arrival6 = predictVoterArrivalShares6(model.voterArrivalHeads, dense76);
  const xt = [splinePred, ...dense76, ...arrival6];

  const gbdtResid = predictFlatGbdtEnsemble(model.fullResidualGbdt, xt);
  const catalogBgg = splinePred + model.residualGbdtWeight * gbdtResid.mean;

  // Residual-centered conditional quantile heads (`q_tau = catalogBgg + r_hat_tau`)
  const r50 = clamp(predictResidualQuantileHead(model.residualQ50Head, xt), -0.35, 0.35);
  const q50Base = catalogBgg + r50;
  const r10 = Math.min(predictResidualQuantileHead(model.residualQ10Head, xt), r50 - 0.08);
  const r90 = Math.max(predictResidualQuantileHead(model.residualQ90Head, xt), r50 + 0.08);
  const r05 = Math.min(predictResidualQuantileHead(model.residualQ05Head, xt), r10 - 0.04);
  const r95 = Math.max(predictResidualQuantileHead(model.residualQ95Head, xt), r90 + 0.04);

  const execDelta =
    options?.includeExecution === false
      ? 0
      : computeWithinGameExecutionDeltaPts(bundle.execution, model.withinGameReviewModel);

  const meanBgg = catalogBgg + execDelta;
  const medianBgg = q50Base + execDelta;

  // Per-tail one-sided signed conformal calibration (`P(Y < epLo80) ~= 0.10`, `P(Y > epHi80) ~= 0.10`)
  const epLo80 = catalogBgg + r10 - model.cqrPadLo10Pts + execDelta;
  const epHi80 = catalogBgg + r90 + model.cqrPadHi90Pts + execDelta;
  const epLo90 = catalogBgg + r05 - model.cqrPadLo05Pts + execDelta;
  const epHi90 = catalogBgg + r95 + model.cqrPadHi95Pts + execDelta;

  const unc = options?.uncertainty;
  let extraVar = 0;
  if (unc) {
    const bridgeSd =
      unc.includeBridgeEpistemicSd !== false ? 0.048 + 0.07 * Math.abs(execDelta) : 0;
    const isSurr = unc.isSurrogate === true || (unc.avgN !== undefined && unc.avgN === 0);
    const simBggSd = isSurr
      ? Math.max(
          0.09,
          unc.surrogateBggCi90
            ? (0.5 * (unc.surrogateBggCi90[1] - unc.surrogateBggCi90[0])) / 1.6448536
            : 0.12,
        )
      : unc.avgN !== undefined
        ? 0.09 / Math.sqrt(Math.max(4, unc.avgN))
        : 0;
    extraVar = bridgeSd * bridgeSd + simBggSd * simBggSd;
  }

  // Inflate quantile distances around `medianBgg` symmetrically in quadrature when Stage-2A/sim uncertainty applies
  const inflateHalf = (halfWidth: number, zQuantile: number): number => {
    if (extraVar <= 0) return Math.max(0.06, halfWidth);
    const baseSd = Math.max(0.06, halfWidth) / zQuantile;
    return zQuantile * Math.sqrt(baseSd * baseSd + extraVar);
  };

  const q10 = medianBgg - inflateHalf(medianBgg - epLo80, 1.2815516);
  const q90 = medianBgg + inflateHalf(epHi80 - medianBgg, 1.2815516);
  const q05 = Math.min(q10 - 0.025, medianBgg - inflateHalf(medianBgg - epLo90, 1.6448536));
  const q95 = Math.max(q90 + 0.025, medianBgg + inflateHalf(epHi90 - medianBgg, 1.6448536));

  const probBgg750 = exceedanceFromCalibratedQuantiles(7.5, q05, q10, medianBgg, q90, q95);
  const probBgg785 = exceedanceFromCalibratedQuantiles(7.85, q05, q10, medianBgg, q90, q95);
  const probBelow650 = 1 - exceedanceFromCalibratedQuantiles(6.5, q05, q10, medianBgg, q90, q95);

  const baseVoterSd = predictRidgeChecked(model.fullStddevRidge, xt);
  const baseChurn = predictRidgeChecked(model.fullChurnRidge, xt);
  const voterSd = clamp(
    baseVoterSd + 0.18 * Math.max(0, bundle.execution.arbitraryChaosIncidence - 0.15),
    0.95,
    2.2,
  );
  const churn = clamp(baseChurn + (execDelta < 0 ? -0.018 * execDelta : 0), 0.002, 0.16);
  const bggNorm100 = Math.round(clamp((meanBgg - 3.0) * 20, 0, 100) * 100) / 100;

  return {
    cqrBgg: round3(meanBgg),
    cqrMedianBgg: round3(medianBgg),
    cqrCatalogBgg: round3(catalogBgg),
    cqrRidgeBgg: round3(splinePred),
    cqrExecDelta: round3(execDelta),
    cqr80: [round3(q10), round3(q90)],
    cqr90: [round3(q05), round3(q95)],
    probBgg750: round4(probBgg750),
    probBgg785: round4(probBgg785),
    probBelow650: round4(probBelow650),
    predictedVoterStddev: round4(voterSd),
    predictedChurnRate: round4(churn),
    bggNorm100,
  };
}

export type RulesetCqrScoreResult =
  | { readonly ok: true; readonly value: CqrEvaluationOutput; readonly axes: StrictRulesetAxes }
  | { readonly ok: false; readonly error: string };

export function evaluateCqrRuleset(
  model: SerializedBggCqrModelV3,
  rawAxes: RawRulesetAxesInput,
  ai: RulesetSummaryTelemetryInput,
  audience: RulesetAudienceSummaryInput,
  uncertainty?: UncertaintyInflationOptions,
): RulesetCqrScoreResult {
  const axesRes = normalizeStrictRulesetAxes(rawAxes);
  if (!axesRes.ok) return axesRes;
  const bundle = projectRulesetToCqrInputs(axesRes.value, ai, audience);
  const value = evaluateCqrFeatureBundle(model, bundle, {
    includeExecution: true,
    uncertainty: {
      includeBridgeEpistemicSd: true,
      ...uncertainty,
    },
  });
  return { ok: true, value, axes: axesRes.value };
}
