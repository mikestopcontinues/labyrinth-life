import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import {
  deriveFranchiseKey,
  parseBggDetailedCsv,
  supplementToRawGame,
  type BggSupplementRecord,
  type RawBggCatalogGame,
} from '/Users/mike/Code/labyrinth-life/packages/audience/src/catalog.ts';

const SCRATCH_DIR = '/Users/mike/.gemini/antigravity/brain/3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67/scratch';
const AUDIENCE_WORKTREE = '/Users/mike/Code/labyrinth-life-audience';

const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;

function fnv1a32(str: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

function pearsonR(xs: readonly number[], ys: readonly number[]): number {
  const n = xs.length;
  if (n < 2) return 0;
  const mx = xs.reduce((a, b) => a + b, 0) / n;
  const my = ys.reduce((a, b) => a + b, 0) / n;
  let num = 0;
  let dx2 = 0;
  let dy2 = 0;
  for (let i = 0; i < n; i++) {
    const dx = xs[i]! - mx;
    const dy = ys[i]! - my;
    num += dx * dy;
    dx2 += dx * dx;
    dy2 += dy * dy;
  }
  return dx2 > 0 && dy2 > 0 ? num / Math.sqrt(dx2 * dy2) : 0;
}

function rankVector(xs: readonly number[]): number[] {
  const idx = xs.map((v, i) => ({ v, i })).toSorted((a, b) => a.v - b.v);
  const ranks = new Array<number>(xs.length);
  let k = 0;
  while (k < idx.length) {
    let j = k;
    while (j + 1 < idx.length && idx[j + 1]!.v === idx[k]!.v) j++;
    const avgRank = (k + j) / 2 + 1;
    for (let t = k; t <= j; t++) ranks[idx[t]!.i] = avgRank;
    k = j + 1;
  }
  return ranks;
}

function spearmanRho(xs: readonly number[], ys: readonly number[]): number {
  return pearsonR(rankVector(xs), rankVector(ys));
}

function evalRegressionMetrics(
  actual: readonly number[],
  pred: readonly number[],
  weights?: readonly number[],
) {
  const n = actual.length;
  const w = weights ?? actual.map(() => 1);
  const wSum = w.reduce((a, b) => a + b, 0);
  const yMean = actual.reduce((acc, y, i) => acc + y * w[i]!, 0) / wSum;
  let ssRes = 0;
  let ssTot = 0;
  let absErr = 0;
  for (let i = 0; i < n; i++) {
    const e = actual[i]! - pred[i]!;
    ssRes += w[i]! * e * e;
    const dy = actual[i]! - yMean;
    ssTot += w[i]! * dy * dy;
    absErr += w[i]! * Math.abs(e);
  }
  return {
    n,
    rSquared: round4(ssTot > 0 ? 1 - ssRes / ssTot : 0),
    pearsonR: round4(pearsonR(actual, pred)),
    spearmanRho: round4(spearmanRho(actual, pred)),
    mae: round4(absErr / wSum),
    rmse: round4(Math.sqrt(ssRes / wSum)),
  };
}

// Sign-constrained projected coordinate-descent Ridge solver
interface SignConstrainedRidge {
  readonly intercept: number;
  readonly means: readonly number[];
  readonly sds: readonly number[];
  readonly weights: readonly number[];
  readonly featureNames: readonly string[];
}

function fitSignConstrainedRidge(params: {
  readonly X: readonly (readonly number[])[];
  readonly y: readonly number[];
  readonly sampleWeights: readonly number[];
  readonly signs: readonly (-1 | 0 | 1)[];
  readonly featureNames: readonly string[];
  readonly l2Lambda: number;
  readonly maxIter?: number;
}): SignConstrainedRidge {
  const n = params.X.length;
  const p = params.featureNames.length;
  const wSum = params.sampleWeights.reduce((a, b) => a + b, 0);
  const wn = params.sampleWeights.map((w) => w / Math.max(1e-12, wSum));

  const means = new Array<number>(p).fill(0);
  const sds = new Array<number>(p).fill(1);
  for (let j = 0; j < p; j++) {
    let m = 0;
    for (let i = 0; i < n; i++) m += wn[i]! * params.X[i]![j]!;
    means[j] = m;
    let vSum = 0;
    for (let i = 0; i < n; i++) {
      const d = params.X[i]![j]! - m;
      vSum += wn[i]! * d * d;
    }
    sds[j] = Math.max(1e-6, Math.sqrt(vSum));
  }

  let yMean = 0;
  for (let i = 0; i < n; i++) yMean += wn[i]! * params.y[i]!;

  const Z: Float64Array[] = Array.from({ length: p }, () => new Float64Array(n));
  const zSq = new Float64Array(p);
  for (let j = 0; j < p; j++) {
    const col = Z[j]!;
    let sq = 0;
    for (let i = 0; i < n; i++) {
      const z = (params.X[i]![j]! - means[j]!) / sds[j]!;
      col[i] = z;
      sq += wn[i]! * z * z;
    }
    zSq[j] = sq;
  }

  const beta = new Float64Array(p);
  const resid = new Float64Array(n);
  for (let i = 0; i < n; i++) resid[i] = params.y[i]! - yMean;

  const lam = params.l2Lambda;
  const iters = params.maxIter ?? 140;
  for (let it = 0; it < iters; it++) {
    let maxDiff = 0;
    for (let j = 0; j < p; j++) {
      const col = Z[j]!;
      const oldB = beta[j]!;
      let rho = oldB * zSq[j]!;
      for (let i = 0; i < n; i++) {
        rho += wn[i]! * col[i]! * resid[i]!;
      }
      let nextB = rho / (zSq[j]! + lam);
      const sg = params.signs[j]!;
      if (sg === 1 && nextB < 0) nextB = 0;
      if (sg === -1 && nextB > 0) nextB = 0;
      const diff = nextB - oldB;
      if (Math.abs(diff) > 1e-12) {
        beta[j] = nextB;
        for (let i = 0; i < n; i++) resid[i]! -= diff * col[i]!;
        if (Math.abs(diff) > maxDiff) maxDiff = Math.abs(diff);
      }
    }
    if (maxDiff < 1e-8) break;
  }

  return {
    intercept: yMean,
    means,
    sds,
    weights: [...beta],
    featureNames: params.featureNames,
  };
}

function predictRidge(model: SignConstrainedRidge, x: readonly number[]): number {
  let acc = model.intercept;
  for (let j = 0; j < model.weights.length; j++) {
    acc += model.weights[j]! * ((x[j]! - model.means[j]!) / model.sds[j]!);
  }
  return acc;
}

// Monotone shallow regression tree ensemble (exact recursive [minBound, maxBound] propagation)
interface MonoTreeNode {
  readonly feature: number; // -1 for leaf
  readonly threshold: number;
  readonly left: number;
  readonly right: number;
  readonly value: number;
}

function buildMonotoneTree(params: {
  readonly X: readonly (readonly number[])[];
  readonly grad: Float64Array; // residual target y - pred
  readonly weights: readonly number[];
  readonly indices: readonly number[];
  readonly signs: readonly (-1 | 0 | 1)[];
  readonly depth: number;
  readonly maxDepth: number;
  readonly minLeafWeight: number;
  readonly l2Leaf: number;
  readonly minBound: number;
  readonly maxBound: number;
  readonly nodes: MonoTreeNode[];
}): number {
  const { X, grad, weights, indices, signs, depth, maxDepth, minLeafWeight, l2Leaf, minBound, maxBound, nodes } =
    params;
  let sumG = 0;
  let sumW = 0;
  for (const idx of indices) {
    sumG += weights[idx]! * grad[idx]!;
    sumW += weights[idx]!;
  }
  const rawVal = sumG / (sumW + l2Leaf);
  const leafVal = clamp(rawVal, minBound, maxBound);

  if (depth >= maxDepth || indices.length < 16 || sumW < 2 * minLeafWeight) {
    const id = nodes.length;
    nodes.push({ feature: -1, threshold: 0, left: -1, right: -1, value: leafVal });
    return id;
  }

  const p = signs.length;
  const parentGain = (sumG * sumG) / (sumW + l2Leaf);
  let bestGain = 1e-5;
  let bestFeat = -1;
  let bestThr = 0;
  let bestLVal = 0;
  let bestRVal = 0;

  for (let j = 0; j < p; j++) {
    const sg = signs[j]!;
    const pairs = indices.map((idx) => ({ x: X[idx]![j]!, g: grad[idx]!, w: weights[idx]! }));
    pairs.sort((a, b) => a.x - b.x);
    let lG = 0;
    let lW = 0;
    const step = Math.max(1, Math.floor(pairs.length / 24));
    for (let k = step; k < pairs.length - step; k += step) {
      while (k + 1 < pairs.length && pairs[k]!.x === pairs[k + 1]!.x) k++;
      if (k >= pairs.length - 4) break;
      lG = 0;
      lW = 0;
      for (let t = 0; t <= k; t++) {
        lG += pairs[t]!.w * pairs[t]!.g;
        lW += pairs[t]!.w;
      }
      const rW = sumW - lW;
      if (lW < minLeafWeight || rW < minLeafWeight) continue;
      const rG = sumG - lG;
      const lVal = clamp(lG / (lW + l2Leaf), minBound, maxBound);
      const rVal = clamp(rG / (rW + l2Leaf), minBound, maxBound);
      if (sg === 1 && lVal > rVal + 1e-12) continue;
      if (sg === -1 && lVal < rVal - 1e-12) continue;

      const gain = lVal * (2 * lG - lVal * (lW + l2Leaf)) + rVal * (2 * rG - rVal * (rW + l2Leaf)) - parentGain;
      if (gain > bestGain) {
        bestGain = gain;
        bestFeat = j;
        bestThr = 0.5 * (pairs[k]!.x + pairs[k + 1]!.x);
        bestLVal = lVal;
        bestRVal = rVal;
      }
    }
  }

  if (bestFeat === -1) {
    const id = nodes.length;
    nodes.push({ feature: -1, threshold: 0, left: -1, right: -1, value: leafVal });
    return id;
  }

  const leftIdx: number[] = [];
  const rightIdx: number[] = [];
  for (const idx of indices) {
    if (X[idx]![bestFeat]! <= bestThr) leftIdx.push(idx);
    else rightIdx.push(idx);
  }
  const sg = signs[bestFeat]!;
  const mid = 0.5 * (bestLVal + bestRVal);
  const lMin = sg === -1 ? Math.max(minBound, mid) : minBound;
  const lMax = sg === 1 ? Math.min(maxBound, mid) : maxBound;
  const rMin = sg === 1 ? Math.max(minBound, mid) : minBound;
  const rMax = sg === -1 ? Math.min(maxBound, mid) : maxBound;

  const nodeId = nodes.length;
  nodes.push({ feature: bestFeat, threshold: bestThr, left: -1, right: -1, value: leafVal });
  const leftId = buildMonotoneTree({
    ...params,
    indices: leftIdx,
    depth: depth + 1,
    minBound: lMin,
    maxBound: lMax,
  });
  const rightId = buildMonotoneTree({
    ...params,
    indices: rightIdx,
    depth: depth + 1,
    minBound: rMin,
    maxBound: rMax,
  });
  nodes[nodeId] = { feature: bestFeat, threshold: bestThr, left: leftId, right: rightId, value: leafVal };
  return nodeId;
}

interface MonoGbdt {
  readonly trees: readonly (readonly MonoTreeNode[])[];
  readonly lr: number;
}

function fitMonotoneGbdt(params: {
  readonly X: readonly (readonly number[])[];
  readonly yResid: readonly number[];
  readonly weights: readonly number[];
  readonly signs: readonly (-1 | 0 | 1)[];
  readonly nTrees: number;
  readonly lr: number;
  readonly maxDepth: number;
}): MonoGbdt {
  const n = params.X.length;
  const curPred = new Float64Array(n);
  const trees: MonoTreeNode[][] = [];
  const allIdx = Array.from({ length: n }, (_, i) => i);
  const meanW = params.weights.reduce((a, b) => a + b, 0) / n;

  for (let t = 0; t < params.nTrees; t++) {
    const grad = new Float64Array(n);
    for (let i = 0; i < n; i++) grad[i] = params.yResid[i]! - curPred[i]!;
    // Deterministic 75% subsample per tree
    const subIdx = allIdx.filter((i) => ((i * 2654435761 + t * 40503) >>> 0) % 100 < 75);
    const nodes: MonoTreeNode[] = [];
    buildMonotoneTree({
      X: params.X,
      grad,
      weights: params.weights,
      indices: subIdx,
      signs: params.signs,
      depth: 0,
      maxDepth: params.maxDepth,
      minLeafWeight: meanW * 12,
      l2Leaf: meanW * 10,
      minBound: -1.5,
      maxBound: 1.5,
      nodes,
    });
    trees.push(nodes);
    for (let i = 0; i < n; i++) {
      curPred[i]! += params.lr * evalMonoTree(nodes, params.X[i]!);
    }
  }
  return { trees, lr: params.lr };
}

function evalMonoTree(nodes: readonly MonoTreeNode[], x: readonly number[]): number {
  let curr = 0;
  while (curr >= 0 && curr < nodes.length) {
    const nd = nodes[curr]!;
    if (nd.feature === -1) return nd.value;
    curr = x[nd.feature]! <= nd.threshold ? nd.left : nd.right;
  }
  return 0;
}

function predictMonoGbdt(gbdt: MonoGbdt, x: readonly number[]): number {
  let acc = 0;
  for (const tr of gbdt.trees) acc += gbdt.lr * evalMonoTree(tr, x);
  return acc;
}

// Pinball IRLS linear quantile regression for heteroscedastic residual quantiles
function fitQuantileRidge(params: {
  readonly X: readonly (readonly number[])[];
  readonly resid: readonly number[];
  readonly sampleWeights: readonly number[];
  readonly tau: number;
  readonly l2Lambda: number;
}): SignConstrainedRidge {
  const n = params.X.length;
  const p = params.X[0]!.length;
  let irlsW = params.sampleWeights.slice();
  let model = fitSignConstrainedRidge({
    X: params.X,
    y: params.resid,
    sampleWeights: irlsW,
    signs: new Array<-1 | 0 | 1>(p).fill(0),
    featureNames: Array.from({ length: p }, (_, i) => `q_${String(i)}`),
    l2Lambda: params.l2Lambda,
    maxIter: 80,
  });

  for (let ir = 0; ir < 8; ir++) {
    irlsW = params.resid.map((r, i) => {
      const e = r - predictRidge(model, params.X[i]!);
      const tilt = e >= 0 ? params.tau : 1 - params.tau;
      return (params.sampleWeights[i]! * tilt) / Math.max(0.03, Math.abs(e));
    });
    model = fitSignConstrainedRidge({
      X: params.X,
      y: params.resid,
      sampleWeights: irlsW,
      signs: new Array<-1 | 0 | 1>(p).fill(0),
      featureNames: model.featureNames,
      l2Lambda: params.l2Lambda,
      maxIter: 80,
    });
  }
  return model;
}

// 1. Parse 1P BGG Catalog & Poll Data
interface SoloCatalogRecord {
  readonly id: number;
  readonly name: string;
  readonly franchiseKey: string;
  readonly yearPublished: number;
  readonly usersRated: number;
  readonly sampleWeight: number;
  readonly averageRating: number;
  readonly averageWeight: number;
  readonly playingTime: number;
  readonly maxPlayers: number;
  readonly isTrueSolo: boolean;
  readonly p1Votes: number;
  readonly p1Best: number;
  readonly p1Rec: number;
  readonly p1NotRec: number;
  readonly p1Approval: number;
  readonly featuresPoll: readonly number[];
  readonly featuresRating: readonly number[];
}

const POLL_FEATURE_SPECS: ReadonlyArray<{ readonly name: string; readonly sign: -1 | 0 | 1 }> = [
  { name: 'weightNorm', sign: 0 },
  { name: 'weightSq', sign: 0 },
  { name: 'logPlayTime', sign: 0 },
  { name: 'briskSoloWindow25m', sign: 1 },
  { name: 'isTrueSolo1P', sign: 1 },
  { name: 'wideCountDilutionLogMaxP', sign: -1 },
  { name: 'hasSoloSolitaireMechanic', sign: 1 },
  { name: 'cooperativeStructure', sign: 1 },
  { name: 'spatialTileHexGrid', sign: 0 },
  { name: 'multiUseOrHandCardPlay', sign: 1 },
  { name: 'pushYourLuck', sign: 0 },
  { name: 'contractsOrMarket', sign: 0 },
  { name: 'pickUpAndDeliver', sign: 0 },
  { name: 'networkRouteConnections', sign: 0 },
  { name: 'unadaptedMultiplayerConflict', sign: -1 },
  { name: 'partyOrSocialDeduction', sign: -1 },
  { name: 'curatedDesignPublisher', sign: 0 },
  { name: 'modernPost2018', sign: 1 },
];

const RATING_FEATURE_SPECS: ReadonlyArray<{ readonly name: string; readonly sign: -1 | 0 | 1 }> = [
  { name: 'weightNorm', sign: 1 },
  { name: 'weightOver3Penalty', sign: -1 },
  { name: 'logPlayTime', sign: 0 },
  { name: 'briskSoloPacing', sign: 1 },
  { name: 'predictedOrActualP1Approval', sign: 1 },
  { name: 'p1BestShareSignal', sign: 1 },
  { name: 'isTrueSolo1P', sign: 0 },
  { name: 'wideCountDilutionLogMaxP', sign: -1 },
  { name: 'hasSoloSolitaireMechanic', sign: 1 },
  { name: 'spatialTileHexGrid', sign: 0 },
  { name: 'mapMutationDynamicMaze', sign: 0 },
  { name: 'multiUseOrHandCardPlay', sign: 1 },
  { name: 'pushYourLuck', sign: 0 },
  { name: 'contractsOrMarket', sign: 0 },
  { name: 'pickUpAndDeliver', sign: 0 },
  { name: 'networkRouteConnections', sign: 0 },
  { name: 'unadaptedMultiplayerConflict', sign: -1 },
  { name: 'curatedDesignPublisher', sign: 1 },
  { name: 'uniqueOrHumorSatire', sign: 0 },
  { name: 'modernYearNorm', sign: 1 },
];

const CURATED_PUBS = new Set([
  'Oink Games',
  'CMYK',
  'Helvetiq',
  'Allplay',
  'Bitewing Games',
  'Saashi & Saashi',
  'Flatout Games',
  'Stonemaier Games',
  'Roxley',
  'Capstone Games',
  'Devir',
  'Button Shy',
  'Garphill Games',
  'Czech Games Edition',
  ' Leder Games',
  'Leder Games',
]);

function extractPollFeaturesFromCatalog(g: RawBggCatalogGame): number[] {
  const mechs = new Set(g.mechanics);
  const cats = new Set(g.categories);
  const fams = new Set(g.families);
  const w = clamp(g.averageWeight || 2.0, 1.0, 3.6);
  const wNorm = (w - 1.0) / 2.6;
  const t = clamp(g.playingTime || 30, 10, 120);
  const logT = Math.log(t / 30);
  const brisk = Math.exp(-0.5 * Math.pow((t - 25) / 16, 2));
  const isTrueSolo = g.maxPlayers === 1 ? 1 : 0;
  const wideDilution = g.maxPlayers > 1 ? Math.log(Math.min(10, g.maxPlayers)) / Math.log(10) : 0;
  const hasSoloTag =
    mechs.has('Solo / Solitaire Game') ||
    Array.from(fams).some((f) => f.includes('Solitaire') || f.includes('Solo'))
      ? 1
      : 0;
  const isCoop = mechs.has('Cooperative Game') ? 1 : 0;
  const spatialTileHex =
    (mechs.has('Hexagon Grid') ? 0.5 : 0) +
    (mechs.has('Tile Placement') ? 0.4 : 0) +
    (mechs.has('Grid Movement') || mechs.has('Modular Board') || cats.has('Maze') ? 0.35 : 0);
  const cardPlay =
    (mechs.has('Multi-Use Cards') ? 0.6 : 0) +
    (mechs.has('Hand Management') ? 0.45 : 0) +
    (mechs.has('Chaining') ? 0.25 : 0);
  const pushLuck = mechs.has('Push Your Luck') ? 1 : 0;
  const contracts = mechs.has('Contracts') || mechs.has('Market') || mechs.has('Open Drafting') ? 1 : 0;
  const pud = mechs.has('Pick-up and Deliver') ? 1 : 0;
  const route = mechs.has('Connections') || mechs.has('Network and Route Building') ? 1 : 0;
  const unadaptedConflict =
    !isCoop &&
    !isTrueSolo &&
    !hasSoloTag &&
    (mechs.has('Take That') ||
      mechs.has('Player Elimination') ||
      mechs.has('Auction / Bidding') ||
      mechs.has('Trading') ||
      mechs.has('Negotiation'))
      ? 1
      : 0;
  const partySocial =
    cats.has('Party Game') || g.partyRanked || mechs.has('Social Deduction') || cats.has('Bluffing') ? 1 : 0;
  const curatedPub = g.publishers.some((p) => CURATED_PUBS.has(p) || p.includes('Button Shy')) ? 1 : 0;
  const modern = clamp01(((g.yearPublished > 1900 ? g.yearPublished : 2010) - 2010) / 15);

  return [
    wNorm,
    wNorm * wNorm,
    logT,
    brisk,
    isTrueSolo,
    wideDilution,
    hasSoloTag,
    isCoop,
    clamp01(spatialTileHex),
    clamp01(cardPlay),
    pushLuck,
    contracts,
    pud,
    route,
    unadaptedConflict,
    partySocial,
    curatedPub,
    modern,
  ];
}

function extractRatingFeaturesFromCatalog(
  g: RawBggCatalogGame,
  p1AppSignal: number,
  p1BestSignal: number,
): number[] {
  const mechs = new Set(g.mechanics);
  const cats = new Set(g.categories);
  const fams = new Set(g.families);
  const w = clamp(g.averageWeight || 2.0, 1.0, 3.6);
  const wNorm = (w - 1.0) / 2.6;
  const wOver3 = Math.max(0, w - 2.85);
  const t = clamp(g.playingTime || 30, 10, 120);
  const logT = Math.log(t / 30);
  const brisk = clamp01(1 - Math.max(0, t - 25) / 75);
  const isTrueSolo = g.maxPlayers === 1 ? 1 : 0;
  const wideDilution = g.maxPlayers > 1 ? Math.log(Math.min(10, g.maxPlayers)) / Math.log(10) : 0;
  const hasSoloTag =
    mechs.has('Solo / Solitaire Game') ||
    Array.from(fams).some((f) => f.includes('Solitaire') || f.includes('Solo'))
      ? 1
      : 0;
  const spatialTileHex = clamp01(
    (mechs.has('Hexagon Grid') ? 0.55 : 0) +
      (mechs.has('Tile Placement') ? 0.45 : 0) +
      (mechs.has('Grid Movement') || cats.has('Maze') ? 0.35 : 0),
  );
  const mapMut =
    mechs.has('Map Deformation') ||
    mechs.has('Map Addition') ||
    mechs.has('Map Reduction') ||
    mechs.has('Slide / Push') ||
    mechs.has('Modular Board')
      ? 1
      : 0;
  const cardPlay = clamp01(
    (mechs.has('Multi-Use Cards') ? 0.6 : 0) +
      (mechs.has('Hand Management') ? 0.45 : 0) +
      (mechs.has('Chaining') ? 0.25 : 0),
  );
  const pushLuck = mechs.has('Push Your Luck') ? 1 : 0;
  const contracts = mechs.has('Contracts') || mechs.has('Market') || mechs.has('Open Drafting') ? 1 : 0;
  const pud = mechs.has('Pick-up and Deliver') ? 1 : 0;
  const route = mechs.has('Connections') || mechs.has('Network and Route Building') ? 1 : 0;
  const unadaptedConflict =
    !mechs.has('Cooperative Game') &&
    !isTrueSolo &&
    !hasSoloTag &&
    (mechs.has('Take That') || mechs.has('Player Elimination') || mechs.has('Trading'))
      ? 1
      : 0;
  const curatedPub = g.publishers.some((p) => CURATED_PUBS.has(p) || p.includes('Button Shy')) ? 1 : 0;
  const uniqueSatire =
    (fams.has('Components: Unique Game') ? 0.6 : 0) + (cats.has('Humor') ? 0.4 : 0);
  const modern = clamp01(((g.yearPublished > 1900 ? g.yearPublished : 2010) - 2005) / 20);

  return [
    wNorm,
    wOver3,
    logT,
    brisk,
    p1AppSignal,
    p1BestSignal,
    isTrueSolo,
    wideDilution,
    hasSoloTag,
    spatialTileHex,
    mapMut,
    cardPlay,
    pushLuck,
    contracts,
    pud,
    route,
    unadaptedConflict,
    curatedPub,
    clamp01(uniqueSatire),
    modern,
  ];
}

// 2. Frisch-Waugh-Lovell Within-Game Fixed-Effects OLS on 3,471 Real BGG Solo Reviews
const SOLO_ASPECT_SPECS = [
  {
    key: 'crunchy_spatial_puzzle',
    sign: 1,
    re: /\b(puzzle|puzzly|brain[- ]?burner|clever|crunchy|tactical|spatial|tight|thinky|deep decisions)\b/i,
  },
  {
    key: 'smooth_low_upkeep',
    sign: 1,
    re: /\b(smooth|quick setup|fast turns|snappy|no upkeep|zero upkeep|easy to run|breezy|clean|streamlined|quick solo)\b/i,
  },
  {
    key: 'addictive_clutch_tension',
    sign: 1,
    re: /\b(one more|addictive|replayab\w*|tense|close finish|nail[- ]?biter|clutch|thrilling|exciting solo)\b/i,
  },
  {
    key: 'clear_win_loss_objective',
    sign: 1,
    re: /\b(win\/loss|win or lose|win condition|contracts?|boss|predator|hunter|survive|escape|beat the game)\b/i,
  },
  {
    key: 'fiddly_bot_or_admin',
    sign: -1,
    re: /\b(fiddly|upkeep|admin|flowchart|bookkeeping|tedious|maintenance|bot rules|clunky automa|too much setup)\b/i,
  },
  {
    key: 'unwinnable_draw_swing',
    sign: -1,
    re: /\b(unwinnable|luck of the draw|pure luck|swingy|auto[- ]?loss|impossible draw|too random|card draw luck)\b/i,
  },
  {
    key: 'byos_or_repetitive_stall',
    sign: -1,
    re: /\b(beat your own score|byos|high[- ]?score|samey|repetitive|solved|stalling|spin in place|anti[- ]?climactic)\b/i,
  },
  {
    key: 'tacked_on_unadapted_cards',
    sign: -1,
    re: /\b(tacked[- ]?on|afterthought|skip solo|doesn't work solo|weak solo|useless cards|dead cards|multiplayer only)\b/i,
  },
] as const;

interface SoloReviewFwlResult {
  readonly totalSoloReviews: number;
  readonly gamesWith2PlusSoloReviews: number;
  readonly demeanedReviewsUsed: number;
  readonly coefficients: Record<
    string,
    { readonly beta: number; readonly clusteredSe: number; readonly tStat: number; readonly hits: number }
  >;
}

async function fitWithinGameSoloReviewFwl(filePaths: readonly string[]): Promise<SoloReviewFwlResult> {
  const soloRe = /\b(solo|1p|1-player|one-player|single[- ]player|solitaire|automa|two[- ]handed)\b/i;
  const byGame = new Map<number, Array<{ readonly r: number; readonly x: readonly number[] }>>();
  let totalSoloReviews = 0;
  const hits = new Array<number>(SOLO_ASPECT_SPECS.length).fill(0);

  for (const fp of filePaths) {
    const rl = readline.createInterface({ input: fs.createReadStream(fp), crlfDelay: Infinity });
    for await (const line of rl) {
      if (line.length < 8) continue;
      const row = JSON.parse(line) as { g?: unknown; r?: unknown; c?: unknown };
      if (typeof row.g !== 'number' || typeof row.r !== 'number' || typeof row.c !== 'string') continue;
      if (!Number.isFinite(row.r) || row.r < 1 || row.r > 10 || row.c.length < 15) continue;
      if (!soloRe.test(row.c)) continue;
      totalSoloReviews++;
      const x = SOLO_ASPECT_SPECS.map((sp, j) => {
        const hit = sp.re.test(row.c as string) ? 1 : 0;
        hits[j]! += hit;
        return hit;
      });
      let arr = byGame.get(row.g);
      if (!arr) {
        arr = [];
        byGame.set(row.g, arr);
      }
      arr.push({ r: row.r, x });
    }
  }

  const K = SOLO_ASPECT_SPECS.length;
  // Exact double-demeaned FWL (no global intercept) + mild L2=2.0 ridge stabilization for sparse indicators
  const XtX = Array.from({ length: K }, () => new Float64Array(K));
  const Xty = new Float64Array(K);
  const gameBlocks: Array<{ readonly dX: readonly (readonly number[])[]; readonly dy: readonly number[] }> = [];
  let demeanedUsed = 0;

  for (const rows of byGame.values()) {
    if (rows.length < 2) continue;
    const ng = rows.length;
    demeanedUsed += ng;
    const rBar = rows.reduce((a, b) => a + b.r, 0) / ng;
    const xBar = new Float64Array(K);
    for (const rw of rows) {
      for (let j = 0; j < K; j++) xBar[j]! += rw.x[j]! / ng;
    }
    const dX: number[][] = [];
    const dy: number[] = [];
    for (const rw of rows) {
      const dxRow = new Array<number>(K);
      const yr = rw.r - rBar;
      dy.push(yr);
      for (let j = 0; j < K; j++) dxRow[j] = rw.x[j]! - xBar[j]!;
      dX.push(dxRow);
      for (let j = 0; j < K; j++) {
        Xty[j]! += dxRow[j]! * yr;
        for (let l = 0; l < K; l++) XtX[j]![l]! += dxRow[j]! * dxRow[l]!;
      }
    }
    gameBlocks.push({ dX, dy });
  }

  for (let j = 0; j < K; j++) XtX[j]![j]! += 1.5; // tiny ridge stabilization

  // Invert KxK via Gauss-Jordan
  const aug = Array.from({ length: K }, (_, i) => {
    const row = new Float64Array(2 * K);
    for (let j = 0; j < K; j++) row[j] = XtX[i]![j]!;
    row[K + i] = 1;
    return row;
  });
  for (let col = 0; col < K; col++) {
    let piv = col;
    for (let r = col + 1; r < K; r++) {
      if (Math.abs(aug[r]![col]!) > Math.abs(aug[piv]![col]!)) piv = r;
    }
    const tmp = aug[col]!;
    aug[col] = aug[piv]!;
    aug[piv] = tmp;
    const div = aug[col]![col]!;
    for (let j = 0; j < 2 * K; j++) aug[col]![j]! /= div;
    for (let r = 0; r < K; r++) {
      if (r === col) continue;
      const f = aug[r]![col]!;
      for (let j = 0; j < 2 * K; j++) aug[r]![j]! -= f * aug[col]![j]!;
    }
  }
  const invXtX = Array.from({ length: K }, (_, i) => aug[i]!.slice(K, 2 * K));
  const beta = new Float64Array(K);
  for (let j = 0; j < K; j++) {
    let s = 0;
    for (let l = 0; l < K; l++) s += invXtX[j]![l]! * Xty[l]!;
    const sg = SOLO_ASPECT_SPECS[j]!.sign;
    if (sg === 1 && s < 0) s = 0;
    if (sg === -1 && s > 0) s = 0;
    beta[j] = s;
  }

  // Liang-Zeger game-clustered meat matrix: sum_g (dX_g^T e_g)(dX_g^T e_g)^T
  const meat = Array.from({ length: K }, () => new Float64Array(K));
  const G = gameBlocks.length;
  const dofScale = G > 1 && demeanedUsed > K ? (G / (G - 1)) * ((demeanedUsed - 1) / (demeanedUsed - K)) : 1;
  for (const blk of gameBlocks) {
    const score = new Float64Array(K);
    for (let i = 0; i < blk.dy.length; i++) {
      let pred = 0;
      for (let j = 0; j < K; j++) pred += blk.dX[i]![j]! * beta[j]!;
      const e = blk.dy[i]! - pred;
      for (let j = 0; j < K; j++) score[j]! += blk.dX[i]![j]! * e;
    }
    for (let j = 0; j < K; j++) {
      for (let l = 0; l < K; l++) {
        meat[j]![l]! += dofScale * score[j]! * score[l]!;
      }
    }
  }

  const coefficients: Record<
    string,
    { readonly beta: number; readonly clusteredSe: number; readonly tStat: number; readonly hits: number }
  > = {};
  for (let j = 0; j < K; j++) {
    let varJ = 0;
    for (let a = 0; a < K; a++) {
      for (let b = 0; b < K; b++) {
        varJ += invXtX[j]![a]! * meat[a]![b]! * invXtX[b]![j]!;
      }
    }
    const se = Math.sqrt(Math.max(1e-10, varJ));
    coefficients[SOLO_ASPECT_SPECS[j]!.key] = {
      beta: round4(beta[j]!),
      clusteredSe: round4(se),
      tStat: round4(beta[j]! / se),
      hits: hits[j]!,
    };
  }

  return {
    totalSoloReviews,
    gamesWith2PlusSoloReviews: G,
    demeanedReviewsUsed: demeanedUsed,
    coefficients,
  };
}

// 3. Assign Y-free 10-fold franchise groups
function assignFranchiseFolds(records: readonly SoloCatalogRecord[], kFolds = 10): number[] {
  const byFranchise = new Map<string, { wMean: number; indices: number[] }>();
  for (const [idx, rec] of records.entries()) {
    let grp = byFranchise.get(rec.franchiseKey);
    if (!grp) {
      grp = { wMean: 0, indices: [] };
      byFranchise.set(rec.franchiseKey, grp);
    }
    grp.indices.push(idx);
    grp.wMean += rec.averageWeight;
  }
  const groups = [...byFranchise.entries()].map(([fk, g]) => ({
    fk,
    wBucket: Math.round((g.wMean / g.indices.length) * 4),
    hash: fnv1a32(fk),
    indices: g.indices,
  }));
  groups.sort((a, b) => (a.wBucket !== b.wBucket ? a.wBucket - b.wBucket : a.hash - b.hash));

  const folds = new Array<number>(records.length).fill(0);
  for (const [gIdx, grp] of groups.entries()) {
    const cycle = Math.floor(gIdx / kFolds);
    const rem = gIdx % kFolds;
    const f = cycle % 2 === 0 ? rem : kFolds - 1 - rem;
    for (const i of grp.indices) folds[i] = f;
  }
  return folds;
}

function signedOrderStatistic(scores: readonly number[], alpha: number): number {
  const sorted = [...scores].toSorted((a, b) => a - b);
  const n = sorted.length;
  const rank = Math.min(n - 1, Math.max(0, Math.ceil((n + 1) * (1 - alpha)) - 1));
  return sorted[rank]!;
}

// Normal CDF probit approximation for exceedance probability P(Y >= threshold)
function normalCdf(z: number): number {
  const t = 1 / (1 + 0.2316419 * Math.abs(z));
  const d = 0.3989422804014327 * Math.exp(-0.5 * z * z);
  const p =
    d * t * (0.31938153 + t * (-0.356563782 + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
  return z >= 0 ? 1 - p : p;
}

async function main() {
  const csvPath = path.join(AUDIENCE_WORKTREE, '.cache/bgg/games_detailed_info2025.csv');
  const suppPath = path.join(AUDIENCE_WORKTREE, 'data/audience/bgg-2025-supplement.json');
  const top50ReviewsPath = path.join(AUDIENCE_WORKTREE, '.cache/bgg/top50_reviews.jsonl');
  const envReviewsPath = path.join(AUDIENCE_WORKTREE, '.cache/bgg/envelope_1078_reviews.jsonl');

  const rawCsv = parseBggDetailedCsv(fs.readFileSync(csvPath, 'utf8'));
  const rawSupp = (JSON.parse(fs.readFileSync(suppPath, 'utf8')) as BggSupplementRecord[]).map(
    supplementToRawGame,
  );

  const dedup = new Map<number, RawBggCatalogGame>();
  for (const g of [...rawCsv, ...rawSupp]) dedup.set(g.id, g);

  const block1P =
    /'@numplayers':\s*'1'[\s\S]*?'@value':\s*'Best',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Recommended',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Not Recommended',\s*'@numvotes':\s*'(\d+)'/;

  const pollPool: SoloCatalogRecord[] = [];
  for (const g of dedup.values()) {
    if (
      g.minPlayers !== 1 ||
      g.categories.includes('Wargame') ||
      g.playingTime < 8 ||
      g.playingTime > 120 ||
      g.averageWeight < 1.0 ||
      g.averageWeight > 3.6 ||
      g.usersRated < 500
    ) {
      continue;
    }
    const m = block1P.exec(g.suggestedNumPlayersRaw);
    let b = 0;
    let r = 0;
    let nr = 0;
    let tot = 0;
    if (m) {
      b = Number(m[1]);
      r = Number(m[2]);
      nr = Number(m[3]);
      tot = b + r + nr;
    }
    if (tot < 10 && g.maxPlayers > 1) continue;
    const p1Best = tot >= 10 ? b / tot : 0.92;
    const p1Rec = tot >= 10 ? r / tot : 0.07;
    const p1NotRec = tot >= 10 ? nr / tot : 0.01;
    const p1Approval = clamp01(p1Best + 0.8 * p1Rec);
    const fk = deriveFranchiseKey(g.name, g.families);
    const sw = Math.log10(Math.max(100, g.usersRated));
    pollPool.push({
      id: g.id,
      name: g.name,
      franchiseKey: fk,
      yearPublished: g.yearPublished,
      usersRated: g.usersRated,
      sampleWeight: sw,
      averageRating: g.averageRating,
      averageWeight: g.averageWeight,
      playingTime: g.playingTime,
      maxPlayers: g.maxPlayers,
      isTrueSolo: g.maxPlayers === 1,
      p1Votes: tot,
      p1Best,
      p1Rec,
      p1NotRec,
      p1Approval,
      featuresPoll: extractPollFeaturesFromCatalog(g),
      featuresRating: extractRatingFeaturesFromCatalog(g, p1Approval, p1Best),
    });
  }

  // Head A: 10-fold franchise-grouped CV for 1P Community Poll Approval
  const pollFolds = assignFranchiseFolds(pollPool, 10);
  const pollSigns = POLL_FEATURE_SPECS.map((s) => s.sign);
  const pollNames = POLL_FEATURE_SPECS.map((s) => s.name);
  const oofPollNull = new Array<number>(pollPool.length).fill(0);
  const oofPollRidge = new Array<number>(pollPool.length).fill(0);
  const oofPollFull = new Array<number>(pollPool.length).fill(0);
  const oofBestFull = new Array<number>(pollPool.length).fill(0);

  for (let f = 0; f < 10; f++) {
    const tr = pollPool.filter((_, i) => pollFolds[i] !== f);
    const trX = tr.map((r) => r.featuresPoll);
    const trY = tr.map((r) => r.p1Approval);
    const trBestY = tr.map((r) => r.p1Best);
    const trW = tr.map((r) => r.sampleWeight * Math.log10(Math.max(10, r.p1Votes + 10)));
    const wSum = trW.reduce((a, b) => a + b, 0);
    const meanY = trY.reduce((acc, y, i) => acc + y * trW[i]!, 0) / wSum;

    const ridge = fitSignConstrainedRidge({
      X: trX,
      y: trY,
      sampleWeights: trW,
      signs: pollSigns,
      featureNames: pollNames,
      l2Lambda: 0.08,
    });
    const resid = trY.map((y, i) => y - predictRidge(ridge, trX[i]!));
    const gbdt = fitMonotoneGbdt({
      X: trX,
      yResid: resid,
      weights: trW,
      signs: pollSigns,
      nTrees: 45,
      lr: 0.06,
      maxDepth: 3,
    });

    const bestRidge = fitSignConstrainedRidge({
      X: trX,
      y: trBestY,
      sampleWeights: trW,
      signs: pollSigns,
      featureNames: pollNames,
      l2Lambda: 0.1,
    });

    for (let i = 0; i < pollPool.length; i++) {
      if (pollFolds[i] !== f) continue;
      const x = pollPool[i]!.featuresPoll;
      oofPollNull[i] = meanY;
      oofPollRidge[i] = clamp01(predictRidge(ridge, x));
      oofPollFull[i] = clamp01(predictRidge(ridge, x) + predictMonoGbdt(gbdt, x));
      oofBestFull[i] = clamp01(predictRidge(bestRidge, x));
    }
  }

  const pollActual = pollPool.map((r) => r.p1Approval);
  const pollW = pollPool.map((r) => r.sampleWeight);
  const pollMetricsNull = evalRegressionMetrics(pollActual, oofPollNull, pollW);
  const pollMetricsRidge = evalRegressionMetrics(pollActual, oofPollRidge, pollW);
  const pollMetricsFull = evalRegressionMetrics(pollActual, oofPollFull, pollW);

  // Head B: 10-fold franchise-grouped SoloCQR Rating Predictor on legitimate solo-capable games (p1Approval >= 0.55)
  // NOTE: Uses out-of-fold predicted p1Approval & p1Best inside CV so ex-ante solo projection has zero post-launch poll leakage!
  const soloRatingPool = pollPool
    .map((rec, idx) => ({
      rec,
      exAnteRatingFeatures: extractRatingFeaturesFromCatalog(
        {
          id: rec.id,
          name: rec.name,
          yearPublished: rec.yearPublished,
          minPlayers: 1,
          maxPlayers: rec.maxPlayers,
          minAge: 10,
          playingTime: rec.playingTime,
          averageWeight: rec.averageWeight,
          averageRating: rec.averageRating,
          bayesAverage: rec.averageRating,
          stddev: 1.3,
          usersRated: rec.usersRated,
          numComments: 200,
          owned: 1000,
          trading: 10,
          wishing: 100,
          abstractRanked: false,
          partyRanked: false,
          description: '',
          alternates: [],
          categories: [],
          mechanics: [],
          families: [],
          publishers: [],
          suggestedNumPlayersRaw: '',
        },
        oofPollFull[idx]!,
        oofBestFull[idx]!,
      ).map((v, j) => (j === 4 ? oofPollFull[idx]! : j === 5 ? oofBestFull[idx]! : rec.featuresRating[j]!)),
    }))
    .filter((item) => item.rec.p1Approval >= 0.55 || item.rec.isTrueSolo);

  const ratingRecords = soloRatingPool.map((x) => x.rec);
  const ratingXAll = soloRatingPool.map((x) => x.exAnteRatingFeatures);
  const ratingFolds = assignFranchiseFolds(ratingRecords, 10);
  const ratingSigns = RATING_FEATURE_SPECS.map((s) => s.sign);
  const ratingNames = RATING_FEATURE_SPECS.map((s) => s.name);

  const oofRatNull = new Array<number>(ratingRecords.length).fill(0);
  const oofRatBase4 = new Array<number>(ratingRecords.length).fill(0);
  const oofRatRidge = new Array<number>(ratingRecords.length).fill(0);
  const oofRatFull = new Array<number>(ratingRecords.length).fill(0);
  const oofLo10 = new Array<number>(ratingRecords.length).fill(0);
  const oofHi90 = new Array<number>(ratingRecords.length).fill(0);
  const oofLo05 = new Array<number>(ratingRecords.length).fill(0);
  const oofHi95 = new Array<number>(ratingRecords.length).fill(0);

  for (let f = 0; f < 10; f++) {
    const trIdx = ratingRecords.map((_, i) => i).filter((i) => ratingFolds[i] !== f);
    // 3-block inner split inside trIdx for leak-free conformal pads
    const trRecords = trIdx.map((i) => ratingRecords[i]!);
    const innerBlocks = assignFranchiseFolds(trRecords, 3);

    const fitPoint = (subLocal: readonly number[]) => {
      const sX = subLocal.map((li) => ratingXAll[trIdx[li]!]!);
      const sY = subLocal.map((li) => trRecords[li]!.averageRating);
      const sW = subLocal.map((li) => trRecords[li]!.sampleWeight);
      const rdg = fitSignConstrainedRidge({
        X: sX,
        y: sY,
        sampleWeights: sW,
        signs: ratingSigns,
        featureNames: ratingNames,
        l2Lambda: 0.09,
      });
      const res = sY.map((y, k) => y - predictRidge(rdg, sX[k]!));
      const gb = fitMonotoneGbdt({
        X: sX,
        yResid: res,
        weights: sW,
        signs: ratingSigns,
        nTrees: 55,
        lr: 0.055,
        maxDepth: 3,
      });
      return { rdg, gb };
    };

    // Inner OOF predictions for conformal calibration
    const innerPred = new Float64Array(trIdx.length);
    for (let b = 0; b < 3; b++) {
      const subTrain = trRecords.map((_, li) => li).filter((li) => innerBlocks[li] !== b);
      const { rdg, gb } = fitPoint(subTrain);
      for (let li = 0; li < trRecords.length; li++) {
        if (innerBlocks[li] !== b) continue;
        const x = ratingXAll[trIdx[li]!]!;
        innerPred[li] = predictRidge(rdg, x) + 0.75 * predictMonoGbdt(gb, x);
      }
    }

    const innerResid = trRecords.map((r, li) => r.averageRating - innerPred[li]!);
    const trX = trIdx.map((i) => ratingXAll[i]!);
    const trW = trRecords.map((r) => r.sampleWeight);
    const trY = trRecords.map((r) => r.averageRating);

    // Fit heteroscedastic quantile heads on inner OOF residuals using [pred, weightNorm, logPlayTime, p1Approval]
    const qFeats = (x: readonly number[], p: number) => [p, x[0]!, x[2]!, x[4]!];
    const innerQX = trIdx.map((gi, li) => qFeats(ratingXAll[gi]!, innerPred[li]!));
    const q05Head = fitQuantileRidge({ X: innerQX, resid: innerResid, sampleWeights: trW, tau: 0.05, l2Lambda: 0.25 });
    const q10Head = fitQuantileRidge({ X: innerQX, resid: innerResid, sampleWeights: trW, tau: 0.1, l2Lambda: 0.25 });
    const q90Head = fitQuantileRidge({ X: innerQX, resid: innerResid, sampleWeights: trW, tau: 0.9, l2Lambda: 0.25 });
    const q95Head = fitQuantileRidge({ X: innerQX, resid: innerResid, sampleWeights: trW, tau: 0.95, l2Lambda: 0.25 });

    // Compute per-tail signed conformal pads strictly on inner OOF residuals (split across 3 inner blocks)
    const sLo10: number[] = [];
    const sHi90: number[] = [];
    const sLo05: number[] = [];
    const sHi95: number[] = [];
    for (let li = 0; li < trRecords.length; li++) {
      const qx = innerQX[li]!;
      const lo10 = innerPred[li]! + predictRidge(q10Head, qx);
      const hi90 = innerPred[li]! + predictRidge(q90Head, qx);
      const lo05 = innerPred[li]! + predictRidge(q05Head, qx);
      const hi95 = innerPred[li]! + predictRidge(q95Head, qx);
      const y = trRecords[li]!.averageRating;
      sLo10.push(lo10 - y);
      sHi90.push(y - hi90);
      sLo05.push(lo05 - y);
      sHi95.push(y - hi95);
    }
    const padLo10 = signedOrderStatistic(sLo10, 0.1);
    const padHi90 = signedOrderStatistic(sHi90, 0.1);
    const padLo05 = signedOrderStatistic(sLo05, 0.05);
    const padHi95 = signedOrderStatistic(sHi95, 0.05);

    // Fit full outer-train point model + baselines
    const wSum = trW.reduce((a, b) => a + b, 0);
    const meanY = trY.reduce((acc, y, li) => acc + y * trW[li]!, 0) / wSum;
    const base4Ridge = fitSignConstrainedRidge({
      X: trX.map((x) => [x[0]!, x[2]!, x[7]!, x[19]!]),
      y: trY,
      sampleWeights: trW,
      signs: [1, 0, -1, 1],
      featureNames: ['w', 't', 'maxP', 'yr'],
      l2Lambda: 0.1,
    });
    const fullOuter = fitPoint(trRecords.map((_, li) => li));

    for (let i = 0; i < ratingRecords.length; i++) {
      if (ratingFolds[i] !== f) continue;
      const x = ratingXAll[i]!;
      oofRatNull[i] = meanY;
      oofRatBase4[i] = predictRidge(base4Ridge, [x[0]!, x[2]!, x[7]!, x[19]!]);
      const rPred = predictRidge(fullOuter.rdg, x);
      const fPred = rPred + 0.75 * predictMonoGbdt(fullOuter.gb, x);
      oofRatRidge[i] = rPred;
      oofRatFull[i] = fPred;
      const qx = qFeats(x, fPred);
      const rawLo10 = fPred + predictRidge(q10Head, qx) - padLo10;
      const rawHi90 = fPred + predictRidge(q90Head, qx) + padHi90;
      const rawLo05 = fPred + predictRidge(q05Head, qx) - padLo05;
      const rawHi95 = fPred + predictRidge(q95Head, qx) + padHi95;
      oofLo10[i] = Math.min(rawLo10, fPred - 0.1);
      oofHi90[i] = Math.max(rawHi90, fPred + 0.1);
      oofLo05[i] = Math.min(rawLo05, oofLo10[i]!);
      oofHi95[i] = Math.max(rawHi95, oofHi90[i]!);
    }
  }

  const ratActual = ratingRecords.map((r) => r.averageRating);
  const ratW = ratingRecords.map((r) => r.sampleWeight);
  const ratMetricsNull = evalRegressionMetrics(ratActual, oofRatNull, ratW);
  const ratMetricsBase4 = evalRegressionMetrics(ratActual, oofRatBase4, ratW);
  const ratMetricsRidge = evalRegressionMetrics(ratActual, oofRatRidge, ratW);
  const ratMetricsFull = evalRegressionMetrics(ratActual, oofRatFull, ratW);

  let missLo10 = 0;
  let missHi90 = 0;
  let missLo05 = 0;
  let missHi95 = 0;
  let width80Sum = 0;
  let width90Sum = 0;
  for (let i = 0; i < ratActual.length; i++) {
    const y = ratActual[i]!;
    if (y < oofLo10[i]!) missLo10++;
    if (y > oofHi90[i]!) missHi90++;
    if (y < oofLo05[i]!) missLo05++;
    if (y > oofHi95[i]!) missHi95++;
    width80Sum += oofHi90[i]! - oofLo10[i]!;
    width90Sum += oofHi95[i]! - oofLo05[i]!;
  }
  const nRat = ratActual.length;
  const cqrAudit = {
    nGames: nRat,
    cov80Pct: round4(((nRat - missLo10 - missHi90) / nRat) * 100),
    lo10MissPct: round4((missLo10 / nRat) * 100),
    hi90MissPct: round4((missHi90 / nRat) * 100),
    mean80WidthPts: round4(width80Sum / nRat),
    cov90Pct: round4(((nRat - missLo05 - missHi95) / nRat) * 100),
    lo05MissPct: round4((missLo05 / nRat) * 100),
    hi95MissPct: round4((missHi95 / nRat) * 100),
    mean90WidthPts: round4(width90Sum / nRat),
  };

  // Fit full production Poll & Rating models + conformal heads on full pool
  const fullPollW = pollPool.map((r) => r.sampleWeight * Math.log10(Math.max(10, r.p1Votes + 10)));
  const fullPollX = pollPool.map((r) => r.featuresPoll);
  const fullPollY = pollPool.map((r) => r.p1Approval);
  const fullPollRidge = fitSignConstrainedRidge({
    X: fullPollX,
    y: fullPollY,
    sampleWeights: fullPollW,
    signs: pollSigns,
    featureNames: pollNames,
    l2Lambda: 0.08,
  });
  const fullPollGbdt = fitMonotoneGbdt({
    X: fullPollX,
    yResid: fullPollY.map((y, i) => y - predictRidge(fullPollRidge, fullPollX[i]!)),
    weights: fullPollW,
    signs: pollSigns,
    nTrees: 45,
    lr: 0.06,
    maxDepth: 3,
  });
  const fullBestRidge = fitSignConstrainedRidge({
    X: fullPollX,
    y: pollPool.map((r) => r.p1Best),
    sampleWeights: fullPollW,
    signs: pollSigns,
    featureNames: pollNames,
    l2Lambda: 0.1,
  });

  const fullRatRidge = fitSignConstrainedRidge({
    X: ratingXAll,
    y: ratActual,
    sampleWeights: ratW,
    signs: ratingSigns,
    featureNames: ratingNames,
    l2Lambda: 0.09,
  });
  const fullRatGbdt = fitMonotoneGbdt({
    X: ratingXAll,
    yResid: ratActual.map((y, i) => y - predictRidge(fullRatRidge, ratingXAll[i]!)),
    weights: ratW,
    signs: ratingSigns,
    nTrees: 55,
    lr: 0.055,
    maxDepth: 3,
  });
  const oofRatResid = ratActual.map((y, i) => y - oofRatFull[i]!);
  const fullQX = ratingXAll.map((x, i) => [oofRatFull[i]!, x[0]!, x[2]!, x[4]!]);
  const fullQ05 = fitQuantileRidge({ X: fullQX, resid: oofRatResid, sampleWeights: ratW, tau: 0.05, l2Lambda: 0.25 });
  const fullQ10 = fitQuantileRidge({ X: fullQX, resid: oofRatResid, sampleWeights: ratW, tau: 0.1, l2Lambda: 0.25 });
  const fullQ90 = fitQuantileRidge({ X: fullQX, resid: oofRatResid, sampleWeights: ratW, tau: 0.9, l2Lambda: 0.25 });
  const fullQ95 = fitQuantileRidge({ X: fullQX, resid: oofRatResid, sampleWeights: ratW, tau: 0.95, l2Lambda: 0.25 });
  const fullPadLo10 = signedOrderStatistic(
    ratActual.map((y, i) => oofRatFull[i]! + predictRidge(fullQ10, fullQX[i]!) - y),
    0.1,
  );
  const fullPadHi90 = signedOrderStatistic(
    ratActual.map((y, i) => y - (oofRatFull[i]! + predictRidge(fullQ90, fullQX[i]!))),
    0.1,
  );
  const fullPadLo05 = signedOrderStatistic(
    ratActual.map((y, i) => oofRatFull[i]! + predictRidge(fullQ05, fullQX[i]!) - y),
    0.05,
  );
  const fullPadHi95 = signedOrderStatistic(
    ratActual.map((y, i) => y - (oofRatFull[i]! + predictRidge(fullQ95, fullQX[i]!))),
    0.05,
  );

  // Head C: Fit Within-Game Solo Review FWL OLS across 3,471 solo written reviews
  const soloFwl = await fitWithinGameSoloReviewFwl([top50ReviewsPath, envReviewsPath]);

  // 4. Score all 46 Phase-1 Solo Configs from solo_phase1_dump.json
  const dump = JSON.parse(fs.readFileSync(path.join(SCRATCH_DIR, 'solo_phase1_dump.json'), 'utf8')) as {
    configs: Array<{
      config_id: string;
      archetype: string;
      label: string;
      is_control: number;
      config_json: string;
      total: number;
      sk: number;
      dr: number;
      tn: number;
      ae: number;
      sf: number;
      mn: number;
    }>;
    evals: Array<{
      config_id: string;
      agent_tier: string;
      num_games: number;
      win_rate: number;
      avg_turns: number;
      avg_progress_norm: number;
      zero_exit_rate: number;
      pure_rotary_rate: number;
      unique_coord_ratio: number;
      charm_cmd_pick_rate: number;
      sanctuary_use_rate: number;
      clutch_rate: number;
      walking_dead_frac: number;
      avg_q_gap: number;
      min_power_pick_rate: number;
      defeat_reasons_json: string;
      mode_metrics_json: string;
    }>;
  };

  const scoredVariants = dump.configs.map((cfgRow) => {
    const cfg = JSON.parse(cfgRow.config_json) as {
      label: string;
      is_control: boolean;
      common: {
        charm_command: string;
        erosion: string;
        defense_slot: string;
        board: string;
        greed_chain_limit: number | null;
        luck_mode: string;
        restless_labyrinth: boolean;
        clock: Record<string, Record<string, number>>;
        turn_order: string;
        starting_flower: boolean;
      };
      archetype: Record<string, unknown> & { archetype: string };
    };
    const evMap = new Map(
      dump.evals.filter((e) => e.config_id === cfgRow.config_id).map((e) => [e.agent_tier, e]),
    );
    const rnd = evMap.get('rnd')!;
    const grd = evMap.get('grd')!;
    const clb = evMap.get('clb32')!;
    const exp = evMap.get('exp128')!;
    const orc = evMap.get('orc384')!;

    // Estimate 1P physical playtime (minutes) and BGG weight (1.0 - 3.6) from archetype + turns + upkeep
    const arch = cfgRow.archetype;
    const isStrip91 = cfg.common.charm_command === 'strip-deck91' || cfgRow.is_control === 1;
    const isCursed = cfg.common.charm_command === 'cursed-self';
    const isVerbatim = cfg.common.charm_command === 'verbatim-pawn';

    // Kitchen-table upkeep seconds/turn & rule delta cognitive weight
    let upkeepSecPerTurn = 3.0;
    let soloWeight = 1.95; // 2P-6P base ~1.88 + solo delta
    let pushLuckTag = 0;
    let contractsTag = 0;
    let pudTag = 0;
    let routeTag = 0;

    if (arch === 'the-other-you') {
      const cad = String(cfg.archetype.cadence ?? 'both5');
      upkeepSecPerTurn = cad === 'alternate' ? 1.8 : 2.4;
      soloWeight = cad === 'alternate' ? 1.98 : 2.12; // 2 pawns per turn increases tactical lookahead weight!
      routeTag = 0.6;
    } else if (arch === 'shadow-hunt') {
      const hc = Number(cfg.archetype.hunter_count ?? 1);
      const motion = cfg.archetype.hunter_motion;
      const isWallPhase = motion === 'wall-phase-half-per-turn';
      upkeepSecPerTurn = (isWallPhase ? 2.8 : 6.2) * (hc === 2 ? 1.75 : 1.0);
      soloWeight = 1.96 + (isWallPhase ? -0.06 : 0.1) + (hc === 2 ? 0.18 : 0);
    } else if (arch === 'devils-arithmetic') {
      const isContradict = cfg.archetype.sub_mode === 'contradiction-rotate';
      upkeepSecPerTurn = isContradict ? 4.8 : 3.2;
      soloWeight = isContradict ? 2.24 : 2.14;
      contractsTag = 1.0;
    } else if (arch === 'no-honor-among-thieves') {
      const isAbyssal = cfg.archetype.sub_mode === 'abyssal-wager';
      upkeepSecPerTurn = isAbyssal ? 4.0 : 4.6;
      soloWeight = isAbyssal ? 1.92 : 1.88;
      pushLuckTag = 1.0;
    } else if (arch === 'usurpers-wake') {
      upkeepSecPerTurn = 3.6;
      soloWeight = 1.94;
      contractsTag = 1.0;
    } else if (arch === 'the-ferryman') {
      upkeepSecPerTurn = 3.4;
      soloWeight = 2.08;
      pudTag = 1.0;
      routeTag = 0.7;
    } else if (arch === 'ouroboros-hex') {
      upkeepSecPerTurn = 3.0;
      soloWeight = 2.32; // heavy topological circuit constraint
      routeTag = 1.0;
    }

    if (cfg.common.erosion === 'wake-collapse') upkeepSecPerTurn += 0.8;
    else if (cfg.common.erosion !== 'none') upkeepSecPerTurn += 2.2;
    if (!isVerbatim && !isStrip91) soloWeight += 0.05; // 2 mode-specific verb overrides

    // Dual-pawn turns take ~52s of human thinking; single-pawn turns take ~38s + upkeep
    const humanSecPerTurn = (arch === 'the-other-you' && cfg.archetype.cadence !== 'alternate' ? 50 : 37) + upkeepSecPerTurn;
    const setupMin = isStrip91 ? 4.5 : 1.5; // sorting out 29 Charm/Command cards & re-shuffling post-game adds ~3m friction!
    const playTime1PMin = clamp(setupMin + (exp.avg_turns * humanSecPerTurn) / 60, 10, 65);

    const wNorm = (soloWeight - 1.0) / 2.6;
    const logT = Math.log(playTime1PMin / 30);
    const brisk25 = Math.exp(-0.5 * Math.pow((playTime1PMin - 24) / 15, 2));
    // Labyrinth Life box is 1-6P (`maxPlayers = 6`), with dedicated Solo / Solitaire mode (`hasSoloTag = 1`)
    const wideDilution = Math.log(6) / Math.log(10);
    // Strip91 leaves 24.2% of the physical box unplayable in solo (partial unadapted conflict / tacked-on signal)
    const unadaptedConflict = isStrip91 ? 0.65 : isCursed ? 0.45 : 0.0;

    const pollX: number[] = [
      wNorm,
      wNorm * wNorm,
      logT,
      brisk25,
      0, // isTrueSolo1P (it's a 1-6P game with an official 1P mode)
      wideDilution,
      1, // hasSoloSolitaireMechanic (dedicated win/loss solo ruleset)
      0, // cooperativeStructure
      1.0, // spatialTileHexGrid
      1.0, // multiUseOrHandCardPlay
      pushLuckTag,
      contractsTag,
      pudTag,
      routeTag,
      unadaptedConflict,
      0, // partyOrSocialDeduction
      1, // curatedDesignPublisher (Card_N Bauhaus + Oink/CMYK aesthetic tier)
      1.0, // modernPost2018
    ];

    const catalogP1App = clamp01(predictRidge(fullPollRidge, pollX) + predictMonoGbdt(fullPollGbdt, pollX));
    const catalogP1Best = clamp01(predictRidge(fullBestRidge, pollX));

    // Execution adjustment to 1P Poll Approval from simulation health & physical UX
    const skillLift = clamp01((exp.win_rate - grd.win_rate) / 0.65);
    const humanWinSweetSpot = Math.exp(-0.5 * Math.pow((0.5 * (clb.win_rate + exp.win_rate) - 0.54) / 0.22, 2));
    const clubAccessibility = clamp01(clb.win_rate / 0.35); // if 32-sim ISMCTS wins only 3%, casual/club soloists hit a brick wall!
    const seedFairness = clamp01((orc.win_rate - 0.55) / 0.4);
    const antiRotaryClean = 1 - clamp01(Math.max(0, exp.pure_rotary_rate - 0.22) / 0.35);
    const setupClean = isStrip91 ? 0.0 : 1.0;
    const upkeepClean = clamp01(1 - Math.max(0, upkeepSecPerTurn - 3.5) / 10);

    const execPollDelta =
      0.06 * (skillLift - 0.7) +
      0.08 * (humanWinSweetSpot - 0.7) +
      0.07 * (clubAccessibility - 0.75) +
      0.06 * (seedFairness - 0.8) +
      0.05 * (antiRotaryClean - 0.8) -
      (isStrip91 ? 0.22 : 0) -
      Math.max(0, upkeepSecPerTurn - 4.5) * 0.018;

    const p1ApprovalPred = clamp01(catalogP1App + execPollDelta);
    const p1BestPred = clamp01(catalogP1Best + 0.45 * execPollDelta);

    const ratX: number[] = [
      wNorm,
      Math.max(0, soloWeight - 2.85),
      logT,
      clamp01(1 - Math.max(0, playTime1PMin - 25) / 75),
      p1ApprovalPred,
      p1BestPred,
      0, // isTrueSolo1P
      wideDilution,
      1, // hasSoloSolitaireMechanic
      1.0, // spatialTileHexGrid
      cfg.common.erosion !== 'none' || arch === 'shadow-hunt' ? 1 : 0.7, // mapMutationDynamicMaze
      1.0, // multiUseOrHandCardPlay
      pushLuckTag,
      contractsTag,
      pudTag,
      routeTag,
      unadaptedConflict,
      1, // curatedDesignPublisher
      0.85, // uniqueOrHumorSatire
      1.0, // modernYearNorm
    ];

    const soloCatalogRating =
      predictRidge(fullRatRidge, ratX) + 0.75 * predictMonoGbdt(fullRatGbdt, ratX);

    // Map telemetry centered around BGG solo-approved baseline onto FWL within-game review betas!
    const c = soloFwl.coefficients;
    const zPuzzle =
      0.55 * ((exp.win_rate - grd.win_rate) - 0.55) +
      0.45 * ((Math.min(0.14, exp.avg_q_gap) - 0.065) / 0.05) +
      0.3 * ((cfgRow.dr - 68) / 25);
    const zSmooth =
      0.6 * ((4.2 - upkeepSecPerTurn) / 3.0) +
      (isVerbatim ? 0.28 : 0) -
      (isStrip91 ? 0.65 : 0);
    const zTension =
      0.55 * (exp.clutch_rate - 0.3) +
      0.45 * (humanWinSweetSpot - 0.72) -
      2.0 * exp.walking_dead_frac;
    const zWinLoss = 0.25; // All 7 archetypes feature concrete win/loss stakes vs BYOS
    const zFiddly =
      Math.max(0, (upkeepSecPerTurn - 4.2) / 4.0) +
      (isStrip91 ? 0.75 : 0) +
      (cfg.archetype.sub_mode === 'contradiction-rotate' ? 0.22 : 0);
    const zUnwinnable =
      Math.max(0, (0.86 - orc.win_rate) / 0.22) +
      Math.max(0, (0.28 - clb.win_rate) / 0.25) +
      (cfg.archetype.overpay_penalty === 'instant-loss' ? 0.24 : 0);
    const zRotaryStall =
      Math.max(0, (exp.pure_rotary_rate - 0.25) / 0.22) +
      Math.max(0, (0.65 - exp.unique_coord_ratio) / 0.25);
    const zTackedOn = isStrip91 ? 1.15 : Math.max(0, (0.24 - exp.charm_cmd_pick_rate) / 0.2);

    const fwlExecDelta = clamp(
      0.38 *
        (c.crunchy_spatial_puzzle!.beta * zPuzzle +
          c.smooth_low_upkeep!.beta * zSmooth +
          c.addictive_clutch_tension!.beta * zTension +
          c.clear_win_loss_objective!.beta * zWinLoss +
          c.fiddly_bot_or_admin!.beta * zFiddly +
          c.unwinnable_draw_swing!.beta * zUnwinnable +
          c.byos_or_repetitive_stall!.beta * zRotaryStall +
          c.tacked_on_unadapted_cards!.beta * zTackedOn),
      -0.65,
      0.45,
    );

    const soloCqrBgg = soloCatalogRating + fwlExecDelta;
    // Conformal intervals widened modestly by Phase-1 32-game MC standard error
    const mcExtra = 0.06;
    const qx = [soloCatalogRating, wNorm, logT, p1ApprovalPred];
    const lo10 = Math.min(soloCqrBgg - 0.12, soloCqrBgg + predictRidge(fullQ10, qx) - fullPadLo10 - mcExtra);
    const hi90 = Math.max(soloCqrBgg + 0.12, soloCqrBgg + predictRidge(fullQ90, qx) + fullPadHi90 + mcExtra);
    const lo05 = Math.min(lo10 - 0.05, soloCqrBgg + predictRidge(fullQ05, qx) - fullPadLo05 - mcExtra * 1.2);
    const hi95 = Math.max(hi90 + 0.05, soloCqrBgg + predictRidge(fullQ95, qx) + fullPadHi95 + mcExtra * 1.2);

    const sigmaEst = Math.max(0.12, (hi90 - lo10) / 2.5631);
    const probSolo750 = round4(1 - normalCdf((7.5 - soloCqrBgg) / sigmaEst));
    const probSolo775 = round4(1 - normalCdf((7.75 - soloCqrBgg) / sigmaEst));

    return {
      configId: cfgRow.config_id,
      archetype: arch,
      label: cfgRow.label,
      isControl: cfgRow.is_control === 1,
      soloScore: round4(cfgRow.total),
      soloCqrBgg: round4(soloCqrBgg),
      soloCatalogBgg: round4(soloCatalogRating),
      soloExecDelta: round4(fwlExecDelta),
      cqr80: [round4(lo10), round4(hi90)] as const,
      cqr90: [round4(lo05), round4(hi95)] as const,
      p1ApprovalPct: round4(p1ApprovalPred * 100),
      p1BestPct: round4(p1BestPred * 100),
      probSolo750,
      probSolo775,
      estSoloWeight: round4(soloWeight),
      estPlayTime1PMin: round4(playTime1PMin),
      upkeepSecPerTurn: round4(upkeepSecPerTurn),
      telemetry: {
        wRnd: round4(rnd.win_rate),
        wGrd: round4(grd.win_rate),
        wClb32: round4(clb.win_rate),
        wExp128: round4(exp.win_rate),
        wOrc384: round4(orc.win_rate),
        turnsExp: round4(exp.avg_turns),
        clutchExp: round4(exp.clutch_rate),
        pureRotaryExp: round4(exp.pure_rotary_rate),
        zeroExitExp: round4(exp.zero_exit_rate),
        uniqCoordExp: round4(exp.unique_coord_ratio),
        ccPickExp: round4(exp.charm_cmd_pick_rate),
      },
      drivers: {
        zPuzzle: round4(zPuzzle),
        zSmooth: round4(zSmooth),
        zTension: round4(zTension),
        zFiddly: round4(zFiddly),
        zUnwinnable: round4(zUnwinnable),
        zRotaryStall: round4(zRotaryStall),
      },
    };
  });

  scoredVariants.sort((a, b) => b.soloCqrBgg - a.soloCqrBgg);

  const nonCtrl = scoredVariants.filter((v) => !v.isControl);
  const rhoSoloScoreVsBgg = spearmanRho(
    nonCtrl.map((v) => v.soloScore),
    nonCtrl.map((v) => v.soloCqrBgg),
  );

  const payload = {
    generatedAt: new Date().toISOString(),
    corpusSummary: {
      pollGames1P: pollPool.length,
      trueSoloGames: pollPool.filter((x) => x.isTrueSolo).length,
      soloApprovedRatingGames: ratingRecords.length,
      soloWrittenReviews: soloFwl.totalSoloReviews,
      gamesWith2PlusSoloReviews: soloFwl.gamesWith2PlusSoloReviews,
    },
    pollApproval10FoldCv: {
      nullMean: pollMetricsNull,
      signConstrainedRidge: pollMetricsRidge,
      monotoneRidgePlusGbdt: pollMetricsFull,
      topRidgeWeights: POLL_FEATURE_SPECS.map((sp, j) => ({
        feature: sp.name,
        sign: sp.sign,
        stdWeight: round4(fullPollRidge.weights[j]!),
      })).toSorted((a, b) => Math.abs(b.stdWeight) - Math.abs(a.stdWeight)),
    },
    soloRatingCqr10FoldCv: {
      nullMean: ratMetricsNull,
      base4CovariatesOnly: ratMetricsBase4,
      signConstrainedRidge: ratMetricsRidge,
      monotoneRidgePlusGbdt: ratMetricsFull,
      conformalCoverage: cqrAudit,
      topRidgeWeights: RATING_FEATURE_SPECS.map((sp, j) => ({
        feature: sp.name,
        sign: sp.sign,
        stdWeight: round4(fullRatRidge.weights[j]!),
      })).toSorted((a, b) => Math.abs(b.stdWeight) - Math.abs(a.stdWeight)),
    },
    withinGameSoloReviewFwl: soloFwl,
    phase1Evaluation: {
      totalConfigsScored: scoredVariants.length,
      nonControlConfigs: nonCtrl.length,
      spearmanRhoSoloScoreVsSoloCqrBgg: round4(rhoSoloScoreVsBgg),
      rankedVariants: scoredVariants,
    },
  };

  const outPath = path.join(SCRATCH_DIR, 'solo_bgg_quantitative_calibration.json');
  fs.writeFileSync(outPath, JSON.stringify(payload, null, 2));

  console.log('=== 1P POLL APPROVAL 10-FOLD FRANCHISE CV ===');
  console.log('Null:', pollMetricsNull);
  console.log('Ridge:', pollMetricsRidge);
  console.log('Full (Monotone Ridge+GBDT):', pollMetricsFull);

  console.log('\n=== 1P SOLO RATING CQR 10-FOLD FRANCHISE CV ===');
  console.log('Null:', ratMetricsNull);
  console.log('Base-4:', ratMetricsBase4);
  console.log('Ridge:', ratMetricsRidge);
  console.log('Full (Monotone Ridge+GBDT):', ratMetricsFull);
  console.log('CQR Coverage:', cqrAudit);

  console.log('\n=== WITHIN-GAME FWL SOLO REVIEW FIXED-EFFECTS OLS (3,471 solo reviews) ===');
  console.table(soloFwl.coefficients);

  console.log(`\n=== TOP 18 PHASE-1 SOLO VARIANTS BY SOLO CQR BGG (rho vs AI SoloScore = ${rhoSoloScoreVsBgg.toFixed(3)}) ===`);
  for (const [idx, vItem] of scoredVariants.slice(0, 18).entries()) {
    console.log(
      `#${String(idx + 1).padStart(2, '0')} ${vItem.label.padEnd(36)} | SoloCQR=${vItem.soloCqrBgg.toFixed(3)} [${vItem.cqr80[0].toFixed(2)}, ${vItem.cqr80[1].toFixed(2)}] | 1P_App=${vItem.p1ApprovalPct.toFixed(1)}% (Best=${vItem.p1BestPct.toFixed(1)}%) | AI_Solo=${vItem.soloScore.toFixed(1)} | W_clb/exp/orc=${(vItem.telemetry.wClb32 * 100).toFixed(0)}%/${(vItem.telemetry.wExp128 * 100).toFixed(0)}%/${(vItem.telemetry.wOrc384 * 100).toFixed(0)}% | rot=${(vItem.telemetry.pureRotaryExp * 100).toFixed(0)}% | t=${vItem.estPlayTime1PMin.toFixed(0)}m`,
    );
  }
  console.log('\n=== TOP VARIANT PER ARCHETYPE + STRIP91 CONTROLS ===');
  for (const arch of [
    'the-other-you',
    'usurpers-wake',
    'shadow-hunt',
    'no-honor-among-thieves',
    'devils-arithmetic',
    'the-ferryman',
    'ouroboros-hex',
  ]) {
    const best = scoredVariants.find((x) => x.archetype === arch && !x.isControl)!;
    const ctrl = scoredVariants.find((x) => x.archetype === arch && x.isControl);
    console.log(
      `[${arch.padEnd(22)}] BEST=${best.label.padEnd(35)} SoloCQR=${best.soloCqrBgg.toFixed(3)} (1P_App=${best.p1ApprovalPct.toFixed(1)}%, AI=${best.soloScore.toFixed(1)})` +
        (ctrl
          ? ` | Strip91=${ctrl.soloCqrBgg.toFixed(3)} (1P_App=${ctrl.p1ApprovalPct.toFixed(1)}%, ΔBGG=+${(best.soloCqrBgg - ctrl.soloCqrBgg).toFixed(3)})`
          : ''),
    );
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
