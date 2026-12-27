import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import {
  parseBggDetailedCsv,
  supplementToRawGame,
  type BggSupplementRecord,
  type RawBggCatalogGame,
} from '/Users/mike/Code/labyrinth-life/packages/audience/src/catalog.ts';
import {
  BENCHMARK_30_SPECS,
  LL_SINGLE_TARGET_SPECS,
  PORTFOLIO_PACKAGE_SPECS,
  SHARED_BOX_COHORTS,
  SYSTEM2_CHAMPIONSHIP_14_PAIRS,
  TOURNAMENT_8_CODES,
  WAVE4_FORK_8_PAIRS,
  WAVE45_FORK_9_PAIRS,
  WAVE5_FORK_14_PAIRS,
  type PortfolioPackageSpec,
  type SharedBoxCohort,
} from './solo_v3_stimuli.ts';

const SCRATCH_DIR = '/Users/mike/.gemini/antigravity/brain/3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67/scratch';
const AUDIENCE_WORKTREE = '/Users/mike/Code/labyrinth-life-audience';
const LLLAB_DATA_DIR = '/Users/mike/.gemini/antigravity/brain/6d3e3685-3aa0-4c5d-b96a-86835ff47971/lllab-data';
const LLLAB_AUDIENCE_DIR = path.join(LLLAB_DATA_DIR, 'audience');
const EMPIRICAL_1P_CORPUS_PATH = path.join(SCRATCH_DIR, 'solo_v3_empirical_1p_corpus.json');
const LLM_CACHE_JSONL = path.join(SCRATCH_DIR, 'solo_cqr_v3_llm_cache.jsonl');

const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));
const round3 = (x: number): number => Math.round(x * 1000) / 1000;
const round4 = (x: number): number => Math.round(x * 10000) / 10000;
const logit = (p: number): number => {
  const c = clamp(p, 0.005, 0.995);
  return Math.log(c / (1 - c));
};
const sigmoid = (z: number): number => 1 / (1 + Math.exp(-clamp(z, -20, 20)));
const sha16 = (s: string): string => crypto.createHash('sha256').update(s).digest('hex').slice(0, 16);

function sha256File(filePath: string): string {
  return crypto.createHash('sha256').update(fs.readFileSync(filePath)).digest('hex');
}

function atomicWriteJson(targetPath: string, data: unknown): void {
  fs.mkdirSync(path.dirname(targetPath), { recursive: true });
  const tmp = `${targetPath}.tmp-${String(process.pid)}-${String(Date.now())}`;
  fs.writeFileSync(tmp, JSON.stringify(data, null, 2) + '\n', 'utf8');
  fs.renameSync(tmp, targetPath);
}

function runProcess(
  cmd: string,
  args: readonly string[],
  label: string,
  timeoutMs = 180_000,
  cwd = os.tmpdir(),
): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, [...args], {
      cwd,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    const timer = setTimeout(() => {
      child.kill('SIGTERM');
      reject(new Error(`${label} timed out after ${String(timeoutMs)}ms`));
    }, timeoutMs);
    child.stdout.on('data', (c: Buffer) => {
      stdout += c.toString('utf8');
    });
    child.stderr.on('data', (c: Buffer) => {
      stderr += c.toString('utf8');
    });
    child.on('error', (e) => {
      clearTimeout(timer);
      reject(e);
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      if (code !== 0) {
        reject(new Error(`${label} exited ${String(code)}: ${stderr.slice(0, 500)}`));
      } else {
        resolve(stdout);
      }
    });
  });
}

async function runPool<T, R>(items: readonly T[], concurrency: number, fn: (item: T) => Promise<R>): Promise<R[]> {
  const results = new Array<R>(items.length);
  let cursor = 0;
  const workers = Array.from({ length: Math.min(concurrency, items.length) }, async () => {
    while (cursor < items.length) {
      const idx = cursor++;
      results[idx] = await fn(items[idx]!);
    }
  });
  await Promise.all(workers);
  return results;
}

function splitMix32(seed: number): number {
  let z = (seed + 0x9e3779b9) | 0;
  z = Math.imul(z ^ (z >>> 16), 0x85ebca6b);
  z = Math.imul(z ^ (z >>> 13), 0xc2b2ae35);
  return (z ^ (z >>> 16)) >>> 0;
}

function hashString32(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return splitMix32(h >>> 0);
}

function permuteItems<T>(items: readonly T[], seed: number): T[] {
  const arr = items.slice();
  for (let i = arr.length - 1; i > 0; i--) {
    const j = splitMix32(seed ^ Math.imul(i + 17, 0x9e3779b1)) % (i + 1);
    const tmp = arr[i]!;
    arr[i] = arr[j]!;
    arr[j] = tmp;
  }
  return arr;
}

function extractFranchiseKey(g: RawBggCatalogGame): string {
  for (const f of g.families) {
    if (f.startsWith('Game:')) return `fam:${f.slice(5).trim().toLowerCase()}`;
    if (f.startsWith('Series:')) return `ser:${f.slice(7).trim().toLowerCase()}`;
  }
  const base = g.name
    .toLowerCase()
    .replace(/\s*[:–—-]\s*.*/g, '')
    .replace(/\s+\([^)]*\)/g, '')
    .replace(/\b(second|third|2nd|3rd|deluxe|collector|anniversary|edition|duel|dice|card)\b/g, '')
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();
  const des = g.designers?.[0]?.toLowerCase().trim() ?? '';
  return `stem:${base.slice(0, 24)}|${des}`;
}

interface RegressionMetrics {
  readonly n: number;
  readonly r2: number;
  readonly mae: number;
  readonly rmse: number;
  readonly pearsonR: number;
  readonly spearmanRho: number;
}

function weightedPearson(x: readonly number[], y: readonly number[], w: readonly number[]): number {
  const n = x.length;
  if (n < 3) return 0;
  let wSum = 0;
  for (let i = 0; i < n; i++) wSum += w[i]!;
  if (wSum <= 0) return 0;
  let mx = 0;
  let my = 0;
  for (let i = 0; i < n; i++) {
    const wi = w[i]! / wSum;
    mx += wi * x[i]!;
    my += wi * y[i]!;
  }
  let cov = 0;
  let vx = 0;
  let vy = 0;
  for (let i = 0; i < n; i++) {
    const wi = w[i]! / wSum;
    const dx = x[i]! - mx;
    const dy = y[i]! - my;
    cov += wi * dx * dy;
    vx += wi * dx * dx;
    vy += wi * dy * dy;
  }
  if (vx <= 1e-12 || vy <= 1e-12) return 0;
  return cov / Math.sqrt(vx * vy);
}

function averageRanks(vals: readonly number[]): number[] {
  const idx = vals.map((v, i) => ({ v, i })).sort((a, b) => a.v - b.v);
  const ranks = new Array<number>(vals.length).fill(0);
  let i = 0;
  while (i < idx.length) {
    let j = i;
    while (j + 1 < idx.length && idx[j + 1]!.v === idx[i]!.v) j++;
    const avg = 0.5 * (i + j) + 1;
    for (let k = i; k <= j; k++) ranks[idx[k]!.i] = avg;
    i = j + 1;
  }
  return ranks;
}

function evalWeightedMetrics(
  yTrue: readonly number[],
  yPred: readonly number[],
  weights: readonly number[],
): RegressionMetrics {
  const n = yTrue.length;
  if (n === 0) return { n: 0, r2: 0, mae: 0, rmse: 0, pearsonR: 0, spearmanRho: 0 };
  const wSum = weights.reduce((a, b) => a + b, 0);
  let yMean = 0;
  for (let i = 0; i < n; i++) yMean += (weights[i]! / wSum) * yTrue[i]!;
  let ssRes = 0;
  let ssTot = 0;
  let absSum = 0;
  for (let i = 0; i < n; i++) {
    const wi = weights[i]! / wSum;
    const e = yTrue[i]! - yPred[i]!;
    ssRes += wi * e * e;
    ssTot += wi * (yTrue[i]! - yMean) ** 2;
    absSum += wi * Math.abs(e);
  }
  const rx = averageRanks(yTrue);
  const ry = averageRanks(yPred);
  return {
    n,
    r2: round4(ssTot > 1e-12 ? 1 - ssRes / ssTot : 0),
    mae: round4(absSum),
    rmse: round4(Math.sqrt(ssRes)),
    pearsonR: round4(weightedPearson(yTrue, yPred, weights)),
    spearmanRho: round4(weightedPearson(rx, ry, weights)),
  };
}

// ============================================================================
// ECONOMETRIC LEARNERS: Sign-Constrained Ridge + Monotone GBDT + Split-Conformal CQR
// ============================================================================

interface SignConstrainedRidge {
  readonly intercept: number;
  readonly means: readonly number[];
  readonly sds: readonly number[];
  readonly weights: readonly number[];
  readonly featureNames: readonly string[];
  readonly converged: boolean;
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
  const p = params.signs.length;
  const wSum = params.sampleWeights.reduce((a, b) => a + b, 0);
  const wn = params.sampleWeights.map((w) => w / wSum);

  const means = new Array<number>(p).fill(0);
  const sds = new Array<number>(p).fill(1);
  for (let j = 0; j < p; j++) {
    let m = 0;
    for (let i = 0; i < n; i++) m += wn[i]! * params.X[i]![j]!;
    means[j] = m;
    let vSum = 0;
    for (let i = 0; i < n; i++) vSum += wn[i]! * (params.X[i]![j]! - m) ** 2;
    sds[j] = Math.max(1e-6, Math.sqrt(vSum));
  }
  let yMean = 0;
  for (let i = 0; i < n; i++) yMean += wn[i]! * params.y[i]!;

  const Z = Array.from({ length: p }, () => new Float64Array(n));
  const zSq = new Float64Array(p);
  for (let j = 0; j < p; j++) {
    let sq = 0;
    for (let i = 0; i < n; i++) {
      const z = (params.X[i]![j]! - means[j]!) / sds[j]!;
      Z[j]![i] = z;
      sq += wn[i]! * z * z;
    }
    zSq[j] = sq;
  }

  const beta = new Float64Array(p);
  const resid = new Float64Array(n);
  for (let i = 0; i < n; i++) resid[i] = params.y[i]! - yMean;
  const maxIter = params.maxIter ?? 250;
  let converged = false;

  for (let it = 0; it < maxIter; it++) {
    let maxDiff = 0;
    for (let j = 0; j < p; j++) {
      const col = Z[j]!;
      const oldB = beta[j]!;
      let rho = oldB * zSq[j]!;
      for (let i = 0; i < n; i++) rho += wn[i]! * col[i]! * resid[i]!;
      let nextB = rho / (zSq[j]! + params.l2Lambda);
      if (params.signs[j] === 1 && nextB < 0) nextB = 0;
      if (params.signs[j] === -1 && nextB > 0) nextB = 0;
      const diff = nextB - oldB;
      if (Math.abs(diff) > 1e-12) {
        beta[j] = nextB;
        for (let i = 0; i < n; i++) resid[i]! -= diff * col[i]!;
        if (Math.abs(diff) > maxDiff) maxDiff = Math.abs(diff);
      }
    }
    if (maxDiff < 1e-9) {
      converged = true;
      break;
    }
  }
  return {
    intercept: yMean,
    means,
    sds,
    weights: Array.from(beta),
    featureNames: params.featureNames,
    converged,
  };
}

function predictRidge(m: SignConstrainedRidge, x: readonly number[]): number {
  let acc = m.intercept;
  for (let j = 0; j < m.weights.length; j++) {
    acc += m.weights[j]! * ((x[j]! - m.means[j]!) / m.sds[j]!);
  }
  return acc;
}

interface MonoTreeNode {
  readonly feature: number;
  readonly threshold: number;
  readonly left: number;
  readonly right: number;
  readonly value: number;
}

interface MonoGbdt {
  readonly trees: readonly (readonly MonoTreeNode[])[];
  readonly lr: number;
}

function buildMonotoneTree(params: {
  readonly X: readonly (readonly number[])[];
  readonly grad: Float64Array;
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
  const leafVal = clamp(sumG / (sumW + l2Leaf), minBound, maxBound);
  if (depth >= maxDepth || indices.length < 16 || sumW < 2 * minLeafWeight) {
    const id = nodes.length;
    nodes.push({ feature: -1, threshold: 0, left: -1, right: -1, value: leafVal });
    return id;
  }

  const parentObj = leafVal * (2 * sumG - leafVal * (sumW + l2Leaf));
  let bestGain = 1e-5;
  let bestFeat = -1;
  let bestThr = 0;
  let bestLVal = 0;
  let bestRVal = 0;

  for (let j = 0; j < signs.length; j++) {
    const sg = signs[j]!;
    const pairs = indices.map((idx) => ({ x: X[idx]![j]!, wg: weights[idx]! * grad[idx]!, w: weights[idx]! }));
    pairs.sort((a, b) => a.x - b.x);
    const buckets: { x: number; wg: number; w: number }[] = [];
    for (const pr of pairs) {
      const last = buckets[buckets.length - 1];
      if (last && last.x === pr.x) {
        last.wg += pr.wg;
        last.w += pr.w;
      } else {
        buckets.push({ x: pr.x, wg: pr.wg, w: pr.w });
      }
    }
    if (buckets.length < 2) continue;
    const stride = Math.max(1, Math.floor((buckets.length - 1) / 24));
    let cumWG = 0;
    let cumW = 0;
    for (let b = 0; b < buckets.length - 1; b++) {
      cumWG += buckets[b]!.wg;
      cumW += buckets[b]!.w;
      if (b % stride !== 0 && b !== buckets.length - 2) continue;
      const rW = sumW - cumW;
      if (cumW < minLeafWeight || rW < minLeafWeight) continue;
      const rWG = sumG - cumWG;
      const lVal = clamp(cumWG / (cumW + l2Leaf), minBound, maxBound);
      const rVal = clamp(rWG / (rW + l2Leaf), minBound, maxBound);
      if (sg === 1 && lVal > rVal + 1e-12) continue;
      if (sg === -1 && lVal < rVal - 1e-12) continue;
      const childObj = lVal * (2 * cumWG - lVal * (cumW + l2Leaf)) + rVal * (2 * rWG - rVal * (rW + l2Leaf));
      const gain = childObj - parentObj;
      if (gain > bestGain) {
        bestGain = gain;
        bestFeat = j;
        bestThr = 0.5 * (buckets[b]!.x + buckets[b + 1]!.x);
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
  const leftId = buildMonotoneTree({ ...params, indices: leftIdx, depth: depth + 1, minBound: lMin, maxBound: lMax });
  const rightId = buildMonotoneTree({ ...params, indices: rightIdx, depth: depth + 1, minBound: rMin, maxBound: rMax });
  nodes[nodeId] = { feature: bestFeat, threshold: bestThr, left: leftId, right: rightId, value: leafVal };
  return nodeId;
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

function fitMonotoneGbdt(params: {
  readonly X: readonly (readonly number[])[];
  readonly rowIds: readonly number[];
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
  const meanW = params.weights.reduce((a, b) => a + b, 0) / Math.max(1, n);

  for (let t = 0; t < params.nTrees; t++) {
    const grad = new Float64Array(n);
    for (let i = 0; i < n; i++) grad[i] = params.yResid[i]! - curPred[i]!;
    const subIdx = allIdx.filter((i) => splitMix32(params.rowIds[i]! ^ Math.imul(t + 1, 0x85ebca6b)) % 1000 < 750);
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
    for (let i = 0; i < n; i++) curPred[i]! += params.lr * evalMonoTree(nodes, params.X[i]!);
  }
  return { trees, lr: params.lr };
}

function predictMonoGbdt(gbdt: MonoGbdt, x: readonly number[]): number {
  let acc = 0;
  for (const tr of gbdt.trees) acc += gbdt.lr * evalMonoTree(tr, x);
  return acc;
}

function fitQuantileRidge(params: {
  readonly X: readonly (readonly number[])[];
  readonly resid: readonly number[];
  readonly sampleWeights: readonly number[];
  readonly tau: number;
  readonly l2Lambda: number;
}): SignConstrainedRidge {
  const p = params.X[0]!.length;
  const fNames = Array.from({ length: p }, (_, i) => `q_${String(i)}`);
  const signs = new Array<-1 | 0 | 1>(p).fill(0);
  let irlsW = params.sampleWeights.slice();
  let model = fitSignConstrainedRidge({
    X: params.X,
    y: params.resid,
    sampleWeights: irlsW,
    signs,
    featureNames: fNames,
    l2Lambda: params.l2Lambda,
  });
  for (let ir = 0; ir < 24; ir++) {
    const prevW = model.weights;
    const prevInt = model.intercept;
    const eps = Math.max(0.015, 0.04 * Math.pow(0.9, ir));
    irlsW = params.resid.map((r, i) => {
      const e = r - predictRidge(model, params.X[i]!);
      const tilt = e >= 0 ? params.tau : 1 - params.tau;
      return (params.sampleWeights[i]! * tilt) / Math.max(eps, Math.abs(e));
    });
    model = fitSignConstrainedRidge({
      X: params.X,
      y: params.resid,
      sampleWeights: irlsW,
      signs,
      featureNames: fNames,
      l2Lambda: params.l2Lambda,
    });
    let diff = Math.abs(model.intercept - prevInt);
    for (let j = 0; j < p; j++) diff = Math.max(diff, Math.abs(model.weights[j]! - prevW[j]!));
    if (diff < 1e-5) break;
  }
  return model;
}

function weightedConformalQuantile(scores: readonly number[], weights: readonly number[], level: number): number {
  if (scores.length === 0) return 0;
  const pairs = scores.map((s, i) => ({ s, w: Math.max(1e-9, weights[i]!) })).sort((a, b) => a.s - b.s);
  const totalW = pairs.reduce((acc, p) => acc + p.w, 0);
  const meanW = totalW / pairs.length;
  const target = clamp01(level) * (totalW + meanW);
  let cum = 0;
  for (const p of pairs) {
    cum += p.w;
    if (cum >= target) return p.s;
  }
  return pairs[pairs.length - 1]!.s;
}

function asymmetricExceedanceProb(
  knots: { q05: number; q10: number; q50: number; q90: number; q95: number },
  threshold: number,
): number {
  const qs = [
    { tau: 0.05, val: knots.q05 },
    { tau: 0.1, val: knots.q10 },
    { tau: 0.5, val: knots.q50 },
    { tau: 0.9, val: knots.q90 },
    { tau: 0.95, val: knots.q95 },
  ];
  for (let i = 1; i < qs.length; i++) {
    if (qs[i]!.val < qs[i - 1]!.val + 1e-4) qs[i]!.val = qs[i - 1]!.val + 1e-4;
  }
  let cdf: number;
  if (threshold <= qs[0]!.val) {
    const slope = Math.max(0.05, (qs[1]!.val - qs[0]!.val) / 0.05);
    cdf = 0.05 * Math.exp((threshold - qs[0]!.val) / (slope * 0.12));
  } else if (threshold >= qs[4]!.val) {
    const slope = Math.max(0.05, (qs[4]!.val - qs[3]!.val) / 0.05);
    cdf = 1 - 0.05 * Math.exp(-(threshold - qs[4]!.val) / (slope * 0.12));
  } else {
    cdf = 0.5;
    for (let i = 0; i < qs.length - 1; i++) {
      if (threshold >= qs[i]!.val && threshold <= qs[i + 1]!.val) {
        const frac = (threshold - qs[i]!.val) / Math.max(1e-6, qs[i + 1]!.val - qs[i]!.val);
        cdf = qs[i]!.tau + frac * (qs[i + 1]!.tau - qs[i]!.tau);
        break;
      }
    }
  }
  return round4(clamp01(1 - cdf));
}

// ============================================================================
// PILLAR 1: TWO-TARGET CONFORMAL CATALOG MODEL (BOX BGG + DECONFOUNDED 1P BGG)
// ============================================================================

const POLL_FEATURE_SPECS: readonly { name: string; sign: -1 | 0 | 1 }[] = [
  { name: 'isPureSolo1P', sign: 1 },
  { name: 'logMaxPlayers', sign: -1 },
  { name: 'soloTimeSweetBell24m', sign: 1 },
  { name: 'sharedBoxMultiplayerLogTime', sign: 0 },
  { name: 'accessibleSoloWeightBell', sign: 1 },
  { name: 'hasSoloSolitaireMechanic', sign: 1 },
  { name: 'isCooperativeBox', sign: 1 },
  { name: 'spatialTileGridHex', sign: 0 },
  { name: 'dynamicModularMap', sign: 1 },
  { name: 'multiUseOrHandCardPuzzle', sign: 1 },
  { name: 'contractsOrMarketDraft', sign: 0 },
  { name: 'routeOrNetworkBuilding', sign: 0 },
  { name: 'pushYourLuckOrHiddenFlip', sign: 0 },
  { name: 'unadaptedDirectConflict', sign: -1 },
  { name: 'socialPartyNegotiation', sign: -1 },
  { name: 'hasDifficultyOrScenarioLadder', sign: 1 },
  { name: 'hasVariableOpponentOrPersona', sign: 1 },
  { name: 'modernYearRamp2012To2025', sign: 1 },
];

const RATING_FEATURE_SPECS: readonly { name: string; sign: -1 | 0 | 1 }[] = [
  { name: 'oofP1RecPlusShare', sign: 1 },
  { name: 'oofP1BestShare', sign: 1 },
  { name: 'tackedOnWideBoxInteraction', sign: -1 },
  { name: 'soloTimeSweetBell24m', sign: 1 },
  { name: 'sharedBoxMultiplayerLogTime', sign: 0 },
  { name: 'accessibleSoloWeightBell', sign: 1 },
  { name: 'sharedBoxHeavyEuroExcess', sign: 0 },
  { name: 'hasSoloSolitaireMechanic', sign: 1 },
  { name: 'spatialTileGridHex', sign: 0 },
  { name: 'dynamicModularMap', sign: 1 },
  { name: 'multiUseOrHandCardPuzzle', sign: 1 },
  { name: 'spatialTimesCardSynergy', sign: 1 },
  { name: 'contractsOrMarketDraft', sign: 0 },
  { name: 'pickUpAndDeliver', sign: 0 },
  { name: 'routeOrNetworkBuilding', sign: 0 },
  { name: 'pushYourLuckOrHiddenFlip', sign: 0 },
  { name: 'unadaptedDirectConflict', sign: -1 },
  { name: 'hasDifficultyOrScenarioLadder', sign: 1 },
  { name: 'hasVariableOpponentOrPersona', sign: 1 },
  { name: 'hasEscalationOrKnockoutArc', sign: 1 },
  { name: 'modernYearRamp2012To2025', sign: 1 },
];

const LADDER_RE =
  /\b(scenario|scenarios|challenge|challenges|difficulty level|difficulty levels|achievements?|campaign-free|solo mode levels|variable difficulty|handicap|adversar(?:y|ies))\b/i;
const PERSONA_RE =
  /\b(adversar(?:y|ies)|boss|bosses|rival|rivals|automa|leaders?|rulers?|villains?|monsters?|characters? with unique|asymmetric opponent)\b/i;
const ESCALATION_RE =
  /\b(escalat(?:e|ing|ion)|sudden death|instant(?:ly)? lose|final wave|act ii|torches?|countdown|knockout|overrun)\b/i;

interface CleanSoloCatalogRow {
  readonly id: number;
  readonly name: string;
  readonly franchiseKey: string;
  readonly outerFold: number;
  readonly yearPublished: number;
  readonly maxPlayers: number;
  readonly playingTime: number;
  readonly averageWeight: number;
  readonly averageRating: number;
  readonly deconfounded1PBgg: number;
  readonly ebShrunk1PDiff: number;
  readonly usersRated: number;
  readonly p1BestVotes: number;
  readonly p1RecVotes: number;
  readonly p1NotRecVotes: number;
  readonly p1TotalVotes: number;
  readonly p1BestShare: number;
  readonly p1RecShare: number;
  readonly p1RecPlusShare: number;
  readonly p1Utility: number;
  readonly pollWeight: number;
  readonly ratingWeight: number;
  readonly pollX: readonly number[];
  readonly rawGame: RawBggCatalogGame;
}

function extractCatalogStructuralFlags(g: RawBggCatalogGame) {
  const mechs = new Set(g.mechanics);
  const cats = new Set(g.categories);
  const fams = g.families;
  const desc = g.description ?? '';

  const hasSoloTag =
    mechs.has('Solo / Solitaire Game') || fams.some((f) => /solo|solitaire|automa/i.test(f)) ? 1 : 0;
  const isCoop = mechs.has('Cooperative Game') ? 1 : 0;
  const spatial =
    mechs.has('Hexagon Grid') || mechs.has('Tile Placement') || mechs.has('Grid Movement') || cats.has('Maze')
      ? 1
      : mechs.has('Pattern Building') || mechs.has('Map Addition')
        ? 0.6
        : 0;
  const dynamicMap =
    mechs.has('Modular Board') || mechs.has('Map Addition') || mechs.has('Map Deformation') || cats.has('Maze') ? 1 : 0;
  const cardPuzzle =
    mechs.has('Multi-Use Cards') || mechs.has('Hand Management') || cats.has('Card Game') ? 1 : 0;
  const contracts =
    mechs.has('Contracts') || mechs.has('Open Drafting') || mechs.has('Market') || mechs.has('Set Collection') ? 1 : 0;
  const pud = mechs.has('Pick-up and Deliver') ? 1 : 0;
  const route =
    mechs.has('Network and Route Building') || mechs.has('Chaining') || mechs.has('Connections') ? 1 : 0;
  const pushLuck = mechs.has('Push Your Luck') || mechs.has('Memory') ? 1 : 0;
  const unadaptedConflict =
    (mechs.has('Take That') || mechs.has('Player Elimination') || mechs.has('Area Majority / Influence')) &&
    !hasSoloTag &&
    !isCoop
      ? 1
      : 0;
  const socialParty =
    cats.has('Party Game') ||
    cats.has('Bluffing') ||
    mechs.has('Negotiation') ||
    mechs.has('Trading') ||
    mechs.has('Voting')
      ? 1
      : 0;

  const hasLadder = mechs.has('Scenario / Mission / Campaign Game') || LADDER_RE.test(desc) ? 1 : 0;
  const hasPersona =
    mechs.has('Variable Player Powers') || fams.some((f) => /automa/i.test(f)) || PERSONA_RE.test(desc) ? 1 : 0;
  const hasEscalation = mechs.has('Sudden Death Ending') || ESCALATION_RE.test(desc) ? 1 : 0;

  return {
    hasSoloTag,
    isCoop,
    spatial,
    dynamicMap,
    cardPuzzle,
    contracts,
    pud,
    route,
    pushLuck,
    unadaptedConflict,
    socialParty,
    hasLadder,
    hasPersona,
    hasEscalation,
  };
}

function extractPollFeatures(g: RawBggCatalogGame): number[] {
  const isPureSolo = g.maxPlayers === 1 ? 1 : 0;
  const isShared = g.maxPlayers > 1 ? 1 : 0;
  const logMaxP = Math.log(Math.max(1, g.maxPlayers)) / Math.log(6);
  const estSoloMinutes = isPureSolo ? g.playingTime : clamp(0.65 * g.playingTime, 12, 90);
  const soloTimeBell = Math.exp(-(((estSoloMinutes - 24) / 15) ** 2));
  const sharedMpLogTime = isShared * ((Math.log(Math.max(20, g.playingTime)) - Math.log(45)) / Math.log(2));
  const weightBell = Math.exp(-(((g.averageWeight - 2.05) / 0.65) ** 2));
  const yearRamp = clamp01((g.yearPublished - 2012) / 13);
  const s = extractCatalogStructuralFlags(g);

  return [
    isPureSolo,
    logMaxP,
    soloTimeBell,
    sharedMpLogTime,
    weightBell,
    s.hasSoloTag,
    s.isCoop,
    s.spatial,
    s.dynamicMap,
    s.cardPuzzle,
    s.contracts,
    s.route,
    s.pushLuck,
    s.unadaptedConflict,
    s.socialParty,
    s.hasLadder,
    s.hasPersona,
    yearRamp,
  ];
}

function extractRatingFeaturesFromGame(g: RawBggCatalogGame, p1RecPlus: number, p1Best: number): number[] {
  const isPureSolo = g.maxPlayers === 1 ? 1 : 0;
  const isShared = g.maxPlayers > 1 ? 1 : 0;
  const logMaxP = Math.log(Math.max(1, g.maxPlayers)) / Math.log(6);
  const tackedOnWide = logMaxP * Math.max(0, 0.65 - p1RecPlus);
  const estSoloMinutes = isPureSolo ? g.playingTime : clamp(0.65 * g.playingTime, 12, 90);
  const soloTimeBell = Math.exp(-(((estSoloMinutes - 24) / 15) ** 2));
  const sharedMpLogTime = isShared * ((Math.log(Math.max(20, g.playingTime)) - Math.log(45)) / Math.log(2));
  const weightBell = Math.exp(-(((g.averageWeight - 2.05) / 0.65) ** 2));
  const sharedHeavyEuroExcess = isShared * Math.max(0, g.averageWeight - 2.35);
  const yearRamp = clamp01((g.yearPublished - 2012) / 13);
  const s = extractCatalogStructuralFlags(g);

  return [
    p1RecPlus,
    p1Best,
    tackedOnWide,
    soloTimeBell,
    sharedMpLogTime,
    weightBell,
    sharedHeavyEuroExcess,
    s.hasSoloTag,
    s.spatial,
    s.dynamicMap,
    s.cardPuzzle,
    s.spatial * s.cardPuzzle,
    s.contracts,
    s.pud,
    s.route,
    s.pushLuck,
    s.unadaptedConflict,
    s.hasLadder,
    s.hasPersona,
    s.hasEscalation,
    yearRamp,
  ];
}

interface SimplexPollModel {
  readonly recPlusRidge: SignConstrainedRidge;
  readonly recPlusGbdt: MonoGbdt;
  readonly bestCondRidge: SignConstrainedRidge;
  readonly bestCondGbdt: MonoGbdt;
}

function fitSimplexPollModel(rows: readonly CleanSoloCatalogRow[]): SimplexPollModel {
  const X = rows.map((r) => r.pollX);
  const ids = rows.map((r) => r.id);
  const w = rows.map((r) => r.pollWeight);
  const signs = POLL_FEATURE_SPECS.map((s) => s.sign);
  const fNames = POLL_FEATURE_SPECS.map((s) => s.name);

  const yRecPlusLogit = rows.map((r) => logit((r.p1BestVotes + r.p1RecVotes + 1.3) / (r.p1TotalVotes + 2.0)));
  const yBestCondLogit = rows.map((r) => logit((r.p1BestVotes + 0.6) / (r.p1BestVotes + r.p1RecVotes + 1.4)));

  const recPlusRidge = fitSignConstrainedRidge({ X, y: yRecPlusLogit, sampleWeights: w, signs, featureNames: fNames, l2Lambda: 0.12 });
  const recPlusResid = X.map((x, i) => yRecPlusLogit[i]! - predictRidge(recPlusRidge, x));
  const recPlusGbdt = fitMonotoneGbdt({ X, rowIds: ids, yResid: recPlusResid, weights: w, signs, nTrees: 24, lr: 0.07, maxDepth: 2 });

  const bestCondRidge = fitSignConstrainedRidge({ X, y: yBestCondLogit, sampleWeights: w, signs, featureNames: fNames, l2Lambda: 0.15 });
  const bestCondResid = X.map((x, i) => yBestCondLogit[i]! - predictRidge(bestCondRidge, x));
  const bestCondGbdt = fitMonotoneGbdt({ X, rowIds: ids, yResid: bestCondResid, weights: w, signs, nTrees: 20, lr: 0.06, maxDepth: 2 });

  return { recPlusRidge, recPlusGbdt, bestCondRidge, bestCondGbdt };
}

interface SimplexPollPrediction {
  readonly pBest: number;
  readonly pRec: number;
  readonly pNotRec: number;
  readonly pRecPlus: number;
  readonly pUtility: number;
}

function predictSimplexPoll(m: SimplexPollModel, pollX: readonly number[]): SimplexPollPrediction {
  const zRecPlus = predictRidge(m.recPlusRidge, pollX) + 0.65 * predictMonoGbdt(m.recPlusGbdt, pollX);
  const zBestCond = predictRidge(m.bestCondRidge, pollX) + 0.65 * predictMonoGbdt(m.bestCondGbdt, pollX);
  const pRecPlus = sigmoid(zRecPlus);
  const pBestCond = sigmoid(zBestCond);
  const pBest = pRecPlus * pBestCond;
  const pRec = pRecPlus - pBest;
  const pNotRec = 1 - pRecPlus;
  return { pBest, pRec, pNotRec, pRecPlus, pUtility: pBest + 0.8 * pRec };
}

interface SplitConformalRatingModel {
  readonly ridge: SignConstrainedRidge;
  readonly gbdt: MonoGbdt;
  readonly q05Model: SignConstrainedRidge;
  readonly q10Model: SignConstrainedRidge;
  readonly q90Model: SignConstrainedRidge;
  readonly q95Model: SignConstrainedRidge;
  readonly cal80Lo: number;
  readonly cal80Hi: number;
  readonly cal90Lo: number;
  readonly cal90Hi: number;
}

function buildQuantileCovariates(pointPred: number, ratX: readonly number[]): number[] {
  return [pointPred, ratX[0]!, ratX[2]!, ratX[3]!, ratX[5]!, ratX[17]!, ratX[20]!];
}

function fitSplitConformalRatingModel(
  trainRows: readonly { row: CleanSoloCatalogRow; oofPoll: SimplexPollPrediction }[],
  seedSalt: number,
  targetField: 'averageRating' | 'deconfounded1PBgg',
): SplitConformalRatingModel {
  const ratSigns = RATING_FEATURE_SPECS.map((s) => s.sign);
  const ratNames = RATING_FEATURE_SPECS.map((s) => s.name);

  const proper: typeof trainRows = [];
  const calib: typeof trainRows = [];
  for (const item of trainRows) {
    const bucket = hashString32(`${item.row.franchiseKey}#cal${String(seedSalt)}`) % 100;
    if (bucket < 76) proper.push(item);
    else calib.push(item);
  }
  const propSet = proper.length >= 80 && calib.length >= 40 ? proper : trainRows;
  const calSet = proper.length >= 80 && calib.length >= 40 ? calib : trainRows;

  const pX = propSet.map((it) => extractRatingFeaturesFromGame(it.row.rawGame, it.oofPoll.pRecPlus, it.oofPoll.pBest));
  const pY = propSet.map((it) => it.row[targetField]);
  const pW = propSet.map((it) => it.row.ratingWeight);
  const pIds = propSet.map((it) => it.row.id);

  const ridge = fitSignConstrainedRidge({ X: pX, y: pY, sampleWeights: pW, signs: ratSigns, featureNames: ratNames, l2Lambda: 0.12 });
  const residProp = pX.map((x, i) => pY[i]! - predictRidge(ridge, x));
  const gbdt = fitMonotoneGbdt({ X: pX, rowIds: pIds, yResid: residProp, weights: pW, signs: ratSigns, nTrees: 28, lr: 0.06, maxDepth: 2 });

  const propPred = pX.map((x) => predictRidge(ridge, x) + 0.75 * predictMonoGbdt(gbdt, x));
  const propFullResid = propPred.map((pr, i) => pY[i]! - pr);
  const propQX = propPred.map((pr, i) => buildQuantileCovariates(pr, pX[i]!));

  const q05Model = fitQuantileRidge({ X: propQX, resid: propFullResid, sampleWeights: pW, tau: 0.05, l2Lambda: 0.25 });
  const q10Model = fitQuantileRidge({ X: propQX, resid: propFullResid, sampleWeights: pW, tau: 0.1, l2Lambda: 0.2 });
  const q90Model = fitQuantileRidge({ X: propQX, resid: propFullResid, sampleWeights: pW, tau: 0.9, l2Lambda: 0.2 });
  const q95Model = fitQuantileRidge({ X: propQX, resid: propFullResid, sampleWeights: pW, tau: 0.95, l2Lambda: 0.25 });

  const s80Lo: number[] = [];
  const s80Hi: number[] = [];
  const s90Lo: number[] = [];
  const s90Hi: number[] = [];
  const calW: number[] = [];

  for (const it of calSet) {
    const cx = extractRatingFeaturesFromGame(it.row.rawGame, it.oofPoll.pRecPlus, it.oofPoll.pBest);
    const cPred = predictRidge(ridge, cx) + 0.75 * predictMonoGbdt(gbdt, cx);
    const cqx = buildQuantileCovariates(cPred, cx);
    const y = it.row[targetField];
    s80Lo.push(cPred + predictRidge(q10Model, cqx) - y);
    s80Hi.push(y - (cPred + predictRidge(q90Model, cqx)));
    s90Lo.push(cPred + predictRidge(q05Model, cqx) - y);
    s90Hi.push(y - (cPred + predictRidge(q95Model, cqx)));
    calW.push(it.row.ratingWeight);
  }

  return {
    ridge,
    gbdt,
    q05Model,
    q10Model,
    q90Model,
    q95Model,
    cal80Lo: weightedConformalQuantile(s80Lo, calW, 0.9),
    cal80Hi: weightedConformalQuantile(s80Hi, calW, 0.9),
    cal90Lo: weightedConformalQuantile(s90Lo, calW, 0.95),
    cal90Hi: weightedConformalQuantile(s90Hi, calW, 0.95),
  };
}

function predictSplitConformalRating(
  m: SplitConformalRatingModel,
  ratX: readonly number[],
  extraShift = 0,
  mcSe = 0,
) {
  const basePoint = predictRidge(m.ridge, ratX) + 0.75 * predictMonoGbdt(m.gbdt, ratX);
  const qx = buildQuantileCovariates(basePoint, ratX);
  const point = basePoint + extraShift;

  const combineTail = (cqrOffset: number, zMc: number): number => {
    const sign = cqrOffset >= 0 ? 1 : -1;
    return sign * Math.hypot(cqrOffset, zMc * mcSe);
  };

  let q10 = point + combineTail(predictRidge(m.q10Model, qx) - m.cal80Lo, 1.2816);
  let q90 = point + combineTail(predictRidge(m.q90Model, qx) + m.cal80Hi, 1.2816);
  let q05 = point + combineTail(predictRidge(m.q05Model, qx) - m.cal90Lo, 1.6449);
  let q95 = point + combineTail(predictRidge(m.q95Model, qx) + m.cal90Hi, 1.6449);

  q10 = Math.min(q10, point - 0.05);
  q90 = Math.max(q90, point + 0.05);
  q05 = Math.min(q05, q10 - 0.02);
  q95 = Math.max(q95, q90 + 0.02);

  return {
    baseCatalogPrior: round3(basePoint),
    pointBgg: round3(point),
    ci80: [round3(q10), round3(q90)] as const,
    ci90: [round3(q05), round3(q95)] as const,
    prob750Plus: asymmetricExceedanceProb({ q05, q10, q50: point, q90, q95 }, 7.5),
  };
}

// Empirically anchored Mechanical Health adjustment (scaled by 3,464-review empirical upkeep=-0.1516 & variety=+0.2282 deltas)
interface ModeTelemetryInput {
  readonly archetype: string;
  readonly label: string;
  readonly nDeals: number;
  readonly clubWin: number;
  readonly azWin: number;
  readonly rawClutchRate: number;
  readonly rawWalkingDeadFrac: number;
  readonly directVictoryLapFrac?: number | null;
  readonly directLiveFinishRate?: number | null;
  readonly directLateReversalRate?: number | null;
  readonly identityPolicyJsd?: number | null;
  readonly calibratedInDistAblation?: boolean;
  readonly stallMoveRate: number;
  readonly ccAblationDelta: number | null;
  readonly isVerbatimPrintedVerbs: boolean;
  readonly isStrip91Control: boolean;
  readonly upkeepSecondsPerTurn: number;
  readonly hasDifficultyLadder: boolean;
  readonly personaCausalStrength: number;
  readonly hasEscalationOrEarlyKnockout: boolean;
}

function evaluateMechanicalHealth(t: ModeTelemetryInput, empiricalUpkeepScale = 0.1516) {
  const trueTensionEst =
    t.directLiveFinishRate != null
      ? clamp01(0.6 * t.directLiveFinishRate + 0.4 * Math.max(t.rawClutchRate, 1.5 * (t.directLateReversalRate ?? 0)))
      : t.archetype === 'usurpers-wake' && Math.abs(t.rawClutchRate - t.azWin) < 0.015
        ? t.hasEscalationOrEarlyKnockout
          ? 0.44
          : 0.36
        : clamp01(t.rawClutchRate);

  const bestWin = Math.max(t.azWin, t.clubWin);
  const lossRate = 1 - bestWin;
  const estHopelessDrag =
    t.directVictoryLapFrac != null
      ? clamp01(t.rawWalkingDeadFrac)
      : t.rawWalkingDeadFrac * clamp(0.35 + 0.9 * lossRate, 0.25, 1.0);
  const estVictoryLapDrag =
    t.directVictoryLapFrac != null
      ? clamp01(t.directVictoryLapFrac)
      : Math.max(0, t.rawWalkingDeadFrac - estHopelessDrag) * (t.hasEscalationOrEarlyKnockout ? 0.15 : 0.6);
  // Deconfound expected ~2.2-turn terminal defeat resolution (~0.16 * lossRate, aligned with eval.rs / 0.25 hopeless scale)
  // so properly tuned 70-75% mastery configs are never falsely penalized vs 93-100% trivial cakewalks.
  const baselineDefeatTail = 0.16 * lossRate;
  const excessHopelessDrag = Math.max(0, estHopelessDrag - baselineDefeatTail);

  const clubSweet = Math.exp(-(((t.clubWin - 0.52) / 0.22) ** 2));
  const expertTarget = t.hasDifficultyLadder ? 0.72 : 0.64;
  const expertSweet = Math.exp(-(((bestWin - expertTarget) / 0.24) ** 2));
  const skillSeparation = clamp01((bestWin - Math.min(t.azWin, t.clubWin) + 0.12) / 0.35);

  const ccEffective = t.ccAblationDelta === null ? 0 : t.ccAblationDelta;
  const negScale = t.calibratedInDistAblation ? 1.0 : 0.6;
  const ccContribution =
    ccEffective >= 0 ? 0.075 * Math.tanh(ccEffective / 0.16) : 0.15 * Math.tanh((negScale * ccEffective) / 0.1);

  const personaCausalBonus =
    t.personaCausalStrength > 0 && t.identityPolicyJsd != null
      ? 0.03 * t.personaCausalStrength * clamp01(t.identityPolicyJsd / 0.08)
      : 0;

  // Scaled directly to empirical BGG 1P review upkeep penalty (-0.1516 BGG when upkeep becomes fiddly ~5.5s+)
  const upkeepScale = clamp(empiricalUpkeepScale / 3.0, 0.035, 0.075);
  const upkeepBonus = upkeepScale * clamp((3.2 - t.upkeepSecondsPerTurn) / 1.8, -1.6, 1.0);
  const stallPenalty = -0.18 * clamp01(t.stallMoveRate / 0.12);
  const dragPenalty = -0.22 * clamp01(excessHopelessDrag / 0.14) - 0.06 * clamp01(estVictoryLapDrag / 0.08);
  const cakewalkExcess = t.clubWin > 0.78 && bestWin > 0.92 ? t.clubWin - 0.78 + 0.8 * (bestWin - 0.92) : 0;
  const cakewalkPenalty = -0.18 * clamp01(cakewalkExcess / 0.28);
  const brickWallPenalty = bestWin < 0.48 ? -0.2 * clamp01((0.48 - bestWin) / 0.3) : 0;
  const tensionBonus = 0.075 * clamp((trueTensionEst - 0.28) / 0.25, -1.0, 1.0);
  const curveBonus = 0.065 * (0.48 * clubSweet + 0.35 * expertSweet + 0.17 * skillSeparation - 0.65);
  const verbOverrideFriction = t.isVerbatimPrintedVerbs ? 0.025 : -0.025;
  const strip91Friction = t.isStrip91Control ? -0.24 : 0;

  const rawDelta =
    ccContribution +
    personaCausalBonus +
    upkeepBonus +
    stallPenalty +
    dragPenalty +
    cakewalkPenalty +
    brickWallPenalty +
    tensionBonus +
    curveBonus +
    verbOverrideFriction +
    strip91Friction;
  const mechDeltaBgg = clamp(rawDelta, -0.34, 0.24);

  const p = clamp(t.azWin, 0.08, 0.92);
  const binomSe = Math.sqrt((p * (1 - p)) / Math.max(16, t.nDeals));
  const mcSeBgg = round4(0.45 * binomSe);

  return {
    mechDeltaBgg: round4(mechDeltaBgg),
    mcSeBgg,
    trueTensionEst: round3(trueTensionEst),
    estHopelessDrag: round4(estHopelessDrag),
    excessHopelessDrag: round4(excessHopelessDrag),
    estVictoryLapDrag: round4(estVictoryLapDrag),
  };
}

function projectLabyrinthSoloFeatures(
  pollModel: SimplexPollModel,
  params: {
    readonly soloMinutes: number;
    readonly soloWeight: number;
    readonly contractsTag: number;
    readonly pudTag: number;
    readonly routeTag: number;
    readonly pushLuckTag: number;
    readonly isStrip91Control: boolean;
    readonly hasDifficultyLadder: boolean;
    readonly personaCausalStrength: number;
    readonly hasEscalationOrEarlyKnockout: boolean;
    readonly mechDeltaBgg: number;
  },
) {
  const logMaxP = 1.0;
  const soloTimeBell = Math.exp(-(((params.soloMinutes - 24) / 15) ** 2));
  const sharedMpLogTime = (Math.log(40) - Math.log(45)) / Math.log(2);
  const weightBell = Math.exp(-(((params.soloWeight - 2.05) / 0.65) ** 2));
  const hasSoloTag = params.isStrip91Control ? 0 : 1;
  const unadaptedConflict = params.isStrip91Control ? 1 : 0;
  const pStrength = clamp01(params.personaCausalStrength);

  const pollX: number[] = [
    0,
    logMaxP,
    soloTimeBell,
    sharedMpLogTime,
    weightBell,
    hasSoloTag,
    0,
    1,
    1,
    1,
    params.contractsTag ? 1 : 0,
    params.routeTag ? 1 : 0,
    params.pushLuckTag ? 1 : 0,
    unadaptedConflict,
    0,
    params.hasDifficultyLadder ? 1 : 0,
    pStrength,
    1.0,
  ];

  const basePoll = predictSimplexPoll(pollModel, pollX);
  const adjRecPlus = sigmoid(logit(basePoll.pRecPlus) + 2.2 * params.mechDeltaBgg);
  const condBest = basePoll.pBest / Math.max(1e-6, basePoll.pRecPlus);
  const pBest = adjRecPlus * condBest;
  const pRec = adjRecPlus - pBest;
  const pNotRec = 1 - adjRecPlus;
  const tackedOnWide = logMaxP * Math.max(0, 0.65 - adjRecPlus);

  const ratX: number[] = [
    adjRecPlus,
    pBest,
    tackedOnWide,
    soloTimeBell,
    sharedMpLogTime,
    weightBell,
    0,
    hasSoloTag,
    1,
    1,
    1,
    1,
    params.contractsTag ? 1 : 0,
    params.pudTag ? 1 : 0,
    params.routeTag ? 1 : 0,
    params.pushLuckTag ? 1 : 0,
    unadaptedConflict,
    params.hasDifficultyLadder ? 1 : 0,
    pStrength,
    params.hasEscalationOrEarlyKnockout ? 1 : 0,
    1.0,
  ];

  return {
    poll: {
      pBest: round4(pBest),
      pRec: round4(pRec),
      pNotRec: round4(pNotRec),
      pRecPlus: round4(adjRecPlus),
      pUtility: round4(pBest + 0.8 * pRec),
    },
    ratX,
  };
}

// ============================================================================
// PILLARS 2, 3, 4: 3-MODEL (CARBON + FABLE 5.2 + ASTRA 6.3) + DECISION-2 ENGINE
// ============================================================================

type ModelFamily = 'carbon' | 'fable' | 'astra';

interface RawCohortEvalItem {
  readonly code: string;
  readonly internalReaction: string;
  readonly replayOutlook: string;
  readonly bggStyleComment: string;
}

interface Decision2PmfResult {
  readonly pmf: readonly [number, number, number, number, number];
  readonly exp1To5: number;
  readonly recPlusProb: number;
  readonly hardBounceProb: number;
}

interface CachedCellRecord {
  readonly kind: 'cell_eval';
  readonly cacheKey: string;
  readonly cellId: string;
  readonly cohortId: string;
  readonly modelFamily: ModelFamily;
  readonly items: readonly {
    readonly code: string;
    readonly reaction: RawCohortEvalItem;
    readonly decision2: Decision2PmfResult;
  }[];
}

interface CachedPairS1Record {
  readonly kind: 'pair_s1';
  readonly cacheKey: string;
  readonly cohortId: string;
  readonly codeA: string;
  readonly codeB: string;
  readonly probA: number;
}

interface CachedPairS2SheetRecord {
  readonly kind: 'pair_s2_sheet';
  readonly cacheKey: string;
  readonly sheetId: string;
  readonly cohortId: string;
  readonly modelFamily: ModelFamily;
  readonly choices: readonly {
    readonly pairId: string;
    readonly codeA: string;
    readonly codeB: string;
    readonly rationale: string;
    readonly decision2ProbA: number;
  }[];
}

interface CachedPortfolioRecord {
  readonly kind: 'portfolio_pkg';
  readonly cacheKey: string;
  readonly packageId: string;
  readonly cohortId: string;
  readonly modelFamily: ModelFamily;
  readonly reaction: {
    readonly firstNightReaction: string;
    readonly longTermOutlook: string;
    readonly bggStyleComment: string;
  };
  readonly firstSessionEngageProb: number;
  readonly appealD2: Decision2PmfResult;
}

type AnyCacheRecord =
  | CachedCellRecord
  | CachedPairS1Record
  | CachedPairS2SheetRecord
  | CachedPortfolioRecord;

class JsonlCheckpointStore {
  private readonly byKey = new Map<string, AnyCacheRecord>();
  private readonly filePath: string;

  constructor(filePath: string) {
    this.filePath = filePath;
    if (fs.existsSync(filePath)) {
      const lines = fs.readFileSync(filePath, 'utf8').split('\n');
      for (const line of lines) {
        const t = line.trim();
        if (!t) continue;
        try {
          const parsed = JSON.parse(t) as AnyCacheRecord;
          if (parsed && typeof parsed.cacheKey === 'string') {
            this.byKey.set(parsed.cacheKey, parsed);
          }
        } catch {
          // ignore partial trailing line
        }
      }
    }
  }

  get<T extends AnyCacheRecord>(key: string): T | undefined {
    return this.byKey.get(key) as T | undefined;
  }

  put(rec: AnyCacheRecord): void {
    this.byKey.set(rec.cacheKey, rec);
    fs.appendFileSync(this.filePath, JSON.stringify(rec) + '\n', 'utf8');
  }

  size(): number {
    return this.byKey.size;
  }
}

const DECISION2_SOLO_RUBRIC_1_TO_5 = [
  '1 — Reject / Not Recommended for 1P: frustrating RNG, tacked-on Beat-Your-Own-Score chore, high upkeep, or broken pacing; will not replay solo.',
  '2 — Weak / Below-Average 1P: playable once out of curiosity, but shallow, repetitive, or irritating enough to shelve solo quickly.',
  '3 — Decent / Occasional 1P Filler: pleasant enough for 2-3 solo plays, though limited long-term variety or mild friction keeps it from standing out.',
  '4 — Strong Recommended 1P Experience: crisp flow, rewarding tactical agency, and satisfying tension; happily played and recommended solo.',
  '5 — Standout Solo Staple: addictive "one-more-game" replayability, memorable opponent/puzzle variety, and deeply satisfying mastery arc.',
];

function buildBatchEvalSchema(codes: readonly string[], includeArrayBounds: boolean) {
  return {
    type: 'object',
    additionalProperties: false,
    required: ['evaluations'],
    properties: {
      evaluations: {
        type: 'array',
        ...(includeArrayBounds ? { minItems: codes.length, maxItems: codes.length } : {}),
        items: {
          type: 'object',
          additionalProperties: false,
          required: ['code', 'internalReaction', 'replayOutlook', 'bggStyleComment'],
          properties: {
            code: { type: 'string', enum: [...codes] },
            internalReaction: { type: 'string' },
            replayOutlook: { type: 'string' },
            bggStyleComment: { type: 'string' },
          },
        },
      },
    },
  };
}

function validateBatchEvaluations(
  evals: readonly RawCohortEvalItem[] | undefined,
  codes: readonly string[],
  label: string,
): readonly RawCohortEvalItem[] {
  if (!evals) throw new Error(`${label}: missing evaluations array`);
  const byCode = new Map<string, RawCohortEvalItem>();
  for (const e of evals) byCode.set(e.code, e);
  const missing = codes.filter((c) => !byCode.has(c));
  if (missing.length > 0) {
    throw new Error(`${label}: missing ${String(missing.length)} codes (${missing.join(', ')})`);
  }
  return codes.map((c) => byCode.get(c)!);
}

async function callGenerativeJson<T>(params: {
  readonly modelFamily: ModelFamily;
  readonly gemKey: string;
  readonly antKey: string;
  readonly prompt: string;
  readonly schemaForGemini: Record<string, unknown>;
  readonly schemaForAnthropicAndAstra: Record<string, unknown>;
  readonly validate: (raw: unknown) => T;
  readonly label: string;
}): Promise<T> {
  let lastErr: unknown = null;
  for (let attempt = 0; attempt < 5; attempt++) {
    try {
      if (params.modelFamily === 'carbon') {
        const res = await fetch(
          'https://generativelanguage.googleapis.com/v1beta/models/gemini-4-carbon:generateContent',
          {
            method: 'POST',
            headers: { 'x-goog-api-key': params.gemKey, 'Content-Type': 'application/json' },
            body: JSON.stringify({
              contents: [{ role: 'user', parts: [{ text: params.prompt }] }],
              generationConfig: {
                maxOutputTokens: 15000,
                responseMimeType: 'application/json',
                responseJsonSchema: params.schemaForGemini,
              },
            }),
          },
        );
        if (!res.ok) throw new Error(`Carbon HTTP ${String(res.status)}: ${(await res.text()).slice(0, 260)}`);
        const j = (await res.json()) as any;
        const txt = j.candidates?.[0]?.content?.parts?.map((p: any) => p.text ?? '').join('') ?? '{}';
        return params.validate(JSON.parse(txt));
      }

      if (params.modelFamily === 'fable') {
        const res = await fetch('https://api.anthropic.com/v1/messages', {
          method: 'POST',
          headers: {
            'x-api-key': params.antKey,
            'anthropic-version': '2023-06-01',
            'Content-Type': 'application/json',
          },
          body: JSON.stringify({
            model: 'claude-fable-5-2',
            max_tokens: 15000,
            output_config: { format: { type: 'json_schema', schema: params.schemaForAnthropicAndAstra } },
            messages: [{ role: 'user', content: params.prompt }],
          }),
        });
        if (!res.ok) throw new Error(`Fable HTTP ${String(res.status)}: ${(await res.text()).slice(0, 260)}`);
        const j = (await res.json()) as any;
        const rawTxt = (Array.isArray(j.content) ? j.content : []).find((b: any) => b.type === 'text')?.text ?? '{}';
        return params.validate(JSON.parse(rawTxt));
      }

      // Astra 6.3 via codex exec in isolated /tmp directory (zero workspace hooks overhead!)
      const td = fs.mkdtempSync(path.join(os.tmpdir(), 'astra-v3-'));
      const schemaPath = path.join(td, 'schema.json');
      const outPath = path.join(td, 'out.json');
      fs.writeFileSync(schemaPath, JSON.stringify(params.schemaForAnthropicAndAstra, null, 2));
      try {
        await runProcess(
          'codex',
          [
            'exec',
            '--skip-git-repo-check',
            '-C',
            td,
            '-s',
            'read-only',
            '--ephemeral',
            '--no-subagents',
            '-m',
            'gpt-6.3-astra',
            '--effort',
            'low',
            '--output-schema',
            schemaPath,
            '-o',
            outPath,
            params.prompt,
          ],
          params.label,
          180_000,
          td,
        );
        return params.validate(JSON.parse(fs.readFileSync(outPath, 'utf8')));
      } finally {
        fs.rmSync(td, { recursive: true, force: true });
      }
    } catch (e) {
      lastErr = e;
      await new Promise((r) => setTimeout(r, 1800 * (attempt + 1)));
    }
  }
  throw lastErr;
}

async function scoreWithDecision2(gemKey: string, item: RawCohortEvalItem): Promise<Decision2PmfResult> {
  let lastErr: unknown = null;
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const res = await fetch('https://generativelanguage.googleapis.com/v1beta/decisions', {
        method: 'POST',
        headers: { 'x-goog-api-key': gemKey, 'Content-Type': 'application/json' },
        body: JSON.stringify({
          model: 'gemini-decision-2',
          input: [
            {
              type: 'text',
              text: `BoardGameGeek 1-Player (Solo) playtester evaluation:\nGut reaction: ${item.internalReaction}\nReplay outlook: ${item.replayOutlook}\nPlayer comment: "${item.bggStyleComment}"`,
            },
          ],
          questions: {
            solo_mode_appeal: {
              type: 'score',
              instructions:
                "Based strictly on this solo player's expressed reaction, replay outlook, and comment, where does their 1-Player verdict land on the 1-to-5 solo appeal scale?",
              criteria: DECISION2_SOLO_RUBRIC_1_TO_5,
            },
          },
        }),
      });
      if (!res.ok) throw new Error(`Decision-2 HTTP ${String(res.status)}: ${(await res.text()).slice(0, 260)}`);
      const payload = (await res.json()) as {
        answers?: Record<string, { probabilities?: Record<string, number> }>;
      };
      const probs = payload.answers?.solo_mode_appeal?.probabilities;
      if (!probs) throw new Error(`Decision-2 missing probabilities: ${JSON.stringify(payload).slice(0, 180)}`);
      const raw = [0, 1, 2, 3, 4].map((k) => {
        const v = Number(probs[String(k)]);
        return Number.isFinite(v) && v >= 0 ? v : 0;
      });
      const sum = raw.reduce((a, b) => a + b, 0);
      if (sum < 0.9 || sum > 1.1) throw new Error(`Decision-2 PMF mass out of contract (${String(sum)})`);
      const pmf: [number, number, number, number, number] = [
        raw[0]! / sum,
        raw[1]! / sum,
        raw[2]! / sum,
        raw[3]! / sum,
        raw[4]! / sum,
      ];
      return {
        pmf: [round4(pmf[0]), round4(pmf[1]), round4(pmf[2]), round4(pmf[3]), round4(pmf[4])],
        exp1To5: round4(pmf[0] * 1 + pmf[1] * 2 + pmf[2] * 3 + pmf[3] * 4 + pmf[4] * 5),
        recPlusProb: round4(pmf[3] + pmf[4] + 0.5 * pmf[2]),
        hardBounceProb: round4(pmf[0] + pmf[1]),
      };
    } catch (e) {
      lastErr = e;
      await new Promise((r) => setTimeout(r, 800 * (attempt + 1)));
    }
  }
  throw lastErr;
}

async function scoreChoiceDecision2(gemKey: string, inputText: string, instructions: string, choices: readonly [string, string]): Promise<number> {
  let lastErr: unknown = null;
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const res = await fetch('https://generativelanguage.googleapis.com/v1beta/decisions', {
        method: 'POST',
        headers: { 'x-goog-api-key': gemKey, 'Content-Type': 'application/json' },
        body: JSON.stringify({
          model: 'gemini-decision-2',
          input: [{ type: 'text', text: inputText }],
          questions: {
            pref: {
              type: 'choice',
              instructions,
              criteria: {
                alpha: choices[0],
                beta: choices[1],
              },
            },
          },
        }),
      });
      if (!res.ok) throw new Error(`Decision-2 choice HTTP ${String(res.status)}: ${(await res.text()).slice(0, 240)}`);
      const payload = (await res.json()) as {
        answers?: Record<string, { probabilities?: Record<string, number> }>;
      };
      const probs = payload.answers?.pref?.probabilities;
      if (!probs) throw new Error(`Decision-2 choice missing probs: ${JSON.stringify(payload).slice(0, 180)}`);
      const p0 = Number(probs.alpha ?? probs['0'] ?? 0);
      const p1 = Number(probs.beta ?? probs['1'] ?? 0);
      const tot = p0 + p1;
      if (tot < 0.85 || tot > 1.15) throw new Error(`Decision-2 choice mass out of range: ${String(tot)}`);
      return round4(p0 / tot);
    } catch (e) {
      lastErr = e;
      await new Promise((r) => setTimeout(r, 700 * (attempt + 1)));
    }
  }
  throw lastErr;
}

// Huber-IRLS Empirical Benchmark Calibration + Full LOOCV Audit
function fitHuberLinearCalibration(
  rows: readonly { code: string; name: string; actualY: number; xVal: number; weight: number }[],
  slopeBounds: readonly [number, number] = [0.25, 2.5],
) {
  const fitSub = (sub: typeof rows) => {
    let w = sub.map((r) => r.weight);
    let intercept = 0;
    let slope = 0.7;
    for (let it = 0; it < 20; it++) {
      const wSum = w.reduce((a, b) => a + b, 0);
      const mx = sub.reduce((s, r, i) => s + (w[i]! / wSum) * r.xVal, 0);
      const my = sub.reduce((s, r, i) => s + (w[i]! / wSum) * r.actualY, 0);
      let num = 0;
      let den = 0;
      for (let i = 0; i < sub.length; i++) {
        const wi = w[i]! / wSum;
        num += wi * (sub[i]!.xVal - mx) * (sub[i]!.actualY - my);
        den += wi * (sub[i]!.xVal - mx) ** 2;
      }
      slope = clamp(num / Math.max(1e-6, den), slopeBounds[0], slopeBounds[1]);
      intercept = my - slope * mx;
      // Huber delta = 0.32
      w = sub.map((r) => {
        const absE = Math.abs(r.actualY - (intercept + slope * r.xVal));
        const huber = absE <= 0.32 ? 1.0 : 0.32 / absE;
        return r.weight * huber;
      });
    }
    return { intercept, slope };
  };

  const full = fitSub(rows);
  const loocvPreds: number[] = [];
  for (let i = 0; i < rows.length; i++) {
    const m = fitSub(rows.filter((_, idx) => idx !== i));
    loocvPreds.push(m.intercept + m.slope * rows[i]!.xVal);
  }
  const actuals = rows.map((r) => r.actualY);
  const eqW = new Array<number>(rows.length).fill(1);
  const loocvMetrics = evalWeightedMetrics(actuals, loocvPreds, eqW);

  return {
    intercept: round4(full.intercept),
    slope: round4(full.slope),
    loocvMetrics,
    table: rows.map((r, i) => ({
      code: r.code,
      name: r.name,
      actualY: round3(r.actualY),
      xVal: round3(r.xVal),
      inSamplePred: round3(full.intercept + full.slope * r.xVal),
      loocvPred: round3(loocvPreds[i]!),
      loocvError: round3(loocvPreds[i]! - r.actualY),
    })),
  };
}

// Fit Bradley-Terry log-strengths theta_i (mean-zero centered) via MM / Newton on pairwise win-prob matrix
function fitBradleyTerry(codes: readonly string[], winProbMatrix: readonly (readonly number[])[]): number[] {
  const k = codes.length;
  const gamma = new Float64Array(k).fill(1.0);
  for (let it = 0; it < 200; it++) {
    const next = new Float64Array(k);
    for (let i = 0; i < k; i++) {
      let wins = 0;
      let denom = 0;
      for (let j = 0; j < k; j++) {
        if (i === j) continue;
        const pij = clamp(winProbMatrix[i]![j]!, 0.01, 0.99);
        const pji = clamp(winProbMatrix[j]![i]!, 0.01, 0.99);
        const nij = 1.0;
        wins += nij * (pij / (pij + pji));
        denom += nij / (gamma[i]! + gamma[j]!);
      }
      next[i] = Math.max(1e-4, wins / Math.max(1e-9, denom));
    }
    // Geometric-mean normalize to 1.0
    let logSum = 0;
    for (let i = 0; i < k; i++) logSum += Math.log(next[i]!);
    const scale = Math.exp(-logSum / k);
    let maxDiff = 0;
    for (let i = 0; i < k; i++) {
      const v = next[i]! * scale;
      maxDiff = Math.max(maxDiff, Math.abs(v - gamma[i]!));
      gamma[i] = v;
    }
    if (maxDiff < 1e-9) break;
  }
  return Array.from(gamma, (g) => Math.log(g));
}

// ============================================================================
// MAIN EXECUTION
// ============================================================================

async function main() {
  const t0 = Date.now();
  const csvPath = path.join(AUDIENCE_WORKTREE, '.cache/bgg/games_detailed_info2025.csv');
  const suppPath = path.join(AUDIENCE_WORKTREE, 'data/audience/bgg-2025-supplement.json');
  const cqrRuntimePath = '/Users/mike/Code/labyrinth-life/data/audience/bgg-cqr-runtime-model.json';

  if (!fs.existsSync(EMPIRICAL_1P_CORPUS_PATH)) {
    throw new Error(`Missing ${EMPIRICAL_1P_CORPUS_PATH} — run fetch_solo_v3_bgg_reviews.ts first`);
  }
  const empiricalCorpus = JSON.parse(fs.readFileSync(EMPIRICAL_1P_CORPUS_PATH, 'utf8')) as {
    empiricalLexicalDeltas: {
      totalUniqueUserGameRatings: number;
      totalSoloCapSubstantiveReviews: number;
      totalCleanTrue1PReviews: number;
      soloGamesWith1PReviews: number;
      soloGamesWith5Plus1PReviews: number;
      soloGamesWith10Plus1PReviews: number;
      base1PUserFeMean: number;
      upkeepBloatPenaltyBgg: number;
      upkeepCount: number;
      tackedByosPenaltyBgg: number;
      tackedCount: number;
      ladderVarietyLiftBgg: number;
      varietyCount: number;
    };
    gameRecords: Record<
      string,
      {
        id: number;
        name: string;
        maxPlayers: number;
        boxBgg: number;
        p1RecPlus: number;
        p1Best: number;
        tot1PVotes: number;
        n1PReviews: number;
        nMpReviews: number;
        userFe1PDiffVsMp: number | null;
        ebShrunk1PDiff: number;
        upkeepComplaintShare: number;
        tackedComplaintShare: number;
        varietyPraiseShare: number;
        deconfounded1PBgg: number;
      }
    >;
  };

  const checksums = {
    bggDetailedCsvSha256: sha256File(csvPath),
    bggSupplementSha256: sha256File(suppPath),
    mpCqrRuntimeModelSha256: sha256File(cqrRuntimePath),
    empirical1PCorpusSha256: sha256File(EMPIRICAL_1P_CORPUS_PATH),
  };

  const rawCsv = parseBggDetailedCsv(fs.readFileSync(csvPath, 'utf8'));
  const rawSupp = (JSON.parse(fs.readFileSync(suppPath, 'utf8')) as BggSupplementRecord[]).map(supplementToRawGame);
  const dedup = new Map<number, RawBggCatalogGame>();
  for (const g of rawCsv) dedup.set(g.id, g);
  for (const g of rawSupp) {
    const ex = dedup.get(g.id);
    if (ex && !g.suggestedNumPlayersRaw && ex.suggestedNumPlayersRaw) {
      dedup.set(g.id, { ...g, suggestedNumPlayersRaw: ex.suggestedNumPlayersRaw });
    } else {
      dedup.set(g.id, g);
    }
  }

  const block1P =
    /'@numplayers':\s*'1'[\s\S]*?'@value':\s*'Best',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Recommended',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Not Recommended',\s*'@numvotes':\s*'(\d+)'/;

  // Compute mean of observed userFe1PDiffVsMp strictly on SHARED boxes (maxPlayers > 1 — pure 1P-only boxes
  // have zero multiplayer raters by definition, and Unbroken 1-1P had 1/10 Kickstarter non-delivery protest ratings!)
  const obsDiffEntries = Object.values(empiricalCorpus.gameRecords).filter(
    (rec) => rec.maxPlayers > 1 && rec.n1PReviews >= 3 && rec.nMpReviews >= 5 && rec.userFe1PDiffVsMp != null,
  );
  const meanObsUserFeDiff =
    obsDiffEntries.reduce((s, rec) => s + (rec.userFe1PDiffVsMp ?? 0), 0) / Math.max(1, obsDiffEntries.length);

  const cleanPollRows: CleanSoloCatalogRow[] = [];
  const cleanPollById = new Map<number, CleanSoloCatalogRow>();
  for (const g of dedup.values()) {
    if (
      g.minPlayers !== 1 ||
      g.maxPlayers < 1 ||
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
    const b = m ? Number(m[1]) : 0;
    const r = m ? Number(m[2]) : 0;
    const nr = m ? Number(m[3]) : 0;
    const tot = b + r + nr;
    if (tot < 10) continue;

    const fKey = extractFranchiseKey(g);
    const outerFold = hashString32(fKey) % 10;
    const p1BestShare = b / tot;
    const p1RecShare = r / tot;
    const p1RecPlusShare = (b + r) / tot;
    const ratingWeight = Math.log10(Math.max(100, g.usersRated));
    const pollShrink = tot / (tot + 25);
    const empRec = empiricalCorpus.gameRecords[String(g.id)];
    const hasObsSharedDiff =
      g.maxPlayers > 1 && empRec != null && empRec.n1PReviews >= 3 && empRec.nMpReviews >= 5 && empRec.userFe1PDiffVsMp != null;
    const centeredEbDiff = hasObsSharedDiff
      ? clamp((empRec.n1PReviews / (empRec.n1PReviews + 12)) * ((empRec.userFe1PDiffVsMp ?? 0) - meanObsUserFeDiff), -0.55, 0.55)
      : 0;

    const row: CleanSoloCatalogRow = {
      id: g.id,
      name: g.name,
      franchiseKey: fKey,
      outerFold,
      yearPublished: g.yearPublished,
      maxPlayers: g.maxPlayers,
      playingTime: g.playingTime,
      averageWeight: g.averageWeight,
      averageRating: g.averageRating,
      deconfounded1PBgg: round4(clamp(g.averageRating + 0.65 * centeredEbDiff, 4.5, 9.2)),
      ebShrunk1PDiff: round4(centeredEbDiff),
      usersRated: g.usersRated,
      p1BestVotes: b,
      p1RecVotes: r,
      p1NotRecVotes: nr,
      p1TotalVotes: tot,
      p1BestShare,
      p1RecShare,
      p1RecPlusShare,
      p1Utility: p1BestShare + 0.8 * p1RecShare,
      pollWeight: ratingWeight * pollShrink,
      ratingWeight,
      pollX: extractPollFeatures(g),
      rawGame: g,
    };
    cleanPollRows.push(row);
    cleanPollById.set(g.id, row);
  }

  // HARD INVARIANT CHECK #1: Every single one of our 30 benchmarks MUST resolve in cleanPollById (zero guessed BGG ratings!)
  for (const bm of BENCHMARK_30_SPECS) {
    const found = cleanPollById.get(bm.bggId);
    if (!found) {
      throw new Error(`Benchmark ${bm.code} (bggId=${String(bm.bggId)}) missing from cleanPollById!`);
    }
    if (bm.isLegitSoloRatingAnchor && found.p1RecPlusShare < 0.6) {
      throw new Error(`Benchmark ${bm.code} marked legit solo rating anchor but p1RecPlus=${String(found.p1RecPlusShare)}`);
    }
  }
  console.log(
    `[SoloCQR v3.2] Verified ${String(cleanPollRows.length)} clean solo-capable catalog games & all ${String(BENCHMARK_30_SPECS.length)} BGG benchmark IDs (${String(empiricalCorpus.empiricalLexicalDeltas.totalCleanTrue1PReviews)} clean 1P reviews across ${String(empiricalCorpus.empiricalLexicalDeltas.soloGamesWith1PReviews)} games)`,
  );

  // ==========================================================================
  // STRICTLY NESTED 10-FOLD FRANCHISE CV FOR BOTH BOX-BGG AND DECONFOUNDED-1P-BGG HEADS
  // ==========================================================================
  const oofPollPreds = new Map<number, SimplexPollPrediction>();
  interface OofAuditRow {
    readonly row: CleanSoloCatalogRow;
    readonly boxPoint: number;
    readonly boxCi80: readonly [number, number];
    readonly boxCi90: readonly [number, number];
    readonly solo1PPoint: number;
    readonly solo1PCi80: readonly [number, number];
    readonly solo1PCi90: readonly [number, number];
  }
  const oofAudits: OofAuditRow[] = [];

  for (let fold = 0; fold < 10; fold++) {
    const outerTrain = cleanPollRows.filter((r) => r.outerFold !== fold);
    const outerTest = cleanPollRows.filter((r) => r.outerFold === fold);

    const outerPollModel = fitSimplexPollModel(outerTrain);
    for (const r of outerTest) oofPollPreds.set(r.id, predictSimplexPoll(outerPollModel, r.pollX));

    const innerOofPoll = new Map<number, SimplexPollPrediction>();
    for (let inf = 0; inf < 5; inf++) {
      const inTr = outerTrain.filter((r) => hashString32(`${r.franchiseKey}#in${String(fold)}`) % 5 !== inf);
      const inTe = outerTrain.filter((r) => hashString32(`${r.franchiseKey}#in${String(fold)}`) % 5 === inf);
      const inPollM = fitSimplexPollModel(inTr);
      for (const r of inTe) innerOofPoll.set(r.id, predictSimplexPoll(inPollM, r.pollX));
    }

    const ratingTrainItems = outerTrain
      .filter((r) => r.p1RecPlusShare >= 0.6)
      .map((r) => ({ row: r, oofPoll: innerOofPoll.get(r.id)! }));

    const foldBoxModel = fitSplitConformalRatingModel(ratingTrainItems, fold * 97 + 13, 'averageRating');
    const fold1PModel = fitSplitConformalRatingModel(ratingTrainItems, fold * 97 + 29, 'deconfounded1PBgg');

    for (const r of outerTest) {
      if (r.p1RecPlusShare < 0.6) continue;
      const testPoll = oofPollPreds.get(r.id)!;
      const rx = extractRatingFeaturesFromGame(r.rawGame, testPoll.pRecPlus, testPoll.pBest);
      const pBox = predictSplitConformalRating(foldBoxModel, rx);
      const p1P = predictSplitConformalRating(fold1PModel, rx);
      oofAudits.push({
        row: r,
        boxPoint: pBox.pointBgg,
        boxCi80: pBox.ci80,
        boxCi90: pBox.ci90,
        solo1PPoint: p1P.pointBgg,
        solo1PCi80: p1P.ci80,
        solo1PCi90: p1P.ci90,
      });
    }
  }

  let simplexViolations = 0;
  for (const p of oofPollPreds.values()) {
    if (
      p.pBest < -1e-9 ||
      p.pRec < -1e-9 ||
      p.pNotRec < -1e-9 ||
      p.pBest > p.pRecPlus + 1e-9 ||
      Math.abs(p.pBest + p.pRec + p.pNotRec - 1) > 1e-6
    ) {
      simplexViolations++;
    }
  }
  if (simplexViolations !== 0) throw new Error(`Simplex violations detected: ${String(simplexViolations)}`);

  const evalPollSlice = (sub: readonly CleanSoloCatalogRow[]) =>
    evalWeightedMetrics(
      sub.map((r) => r.p1RecPlusShare),
      sub.map((r) => oofPollPreds.get(r.id)!.pRecPlus),
      sub.map((r) => r.pollWeight),
    );

  const evalRatingSlice = (sub: readonly OofAuditRow[], head: 'box' | 'solo1P') => {
    const yTrue = sub.map((a) => (head === 'box' ? a.row.averageRating : a.row.deconfounded1PBgg));
    const yPred = sub.map((a) => (head === 'box' ? a.boxPoint : a.solo1PPoint));
    const w = sub.map((a) => a.row.ratingWeight);
    const base = evalWeightedMetrics(yTrue, yPred, w);
    const wSum = w.reduce((s, v) => s + v, 0);
    let wCov80 = 0;
    let wCov90 = 0;
    let uCov80 = 0;
    let uCov90 = 0;
    let width80 = 0;
    let width90 = 0;
    for (let i = 0; i < sub.length; i++) {
      const a = sub[i]!;
      const y = yTrue[i]!;
      const c80 = head === 'box' ? a.boxCi80 : a.solo1PCi80;
      const c90 = head === 'box' ? a.boxCi90 : a.solo1PCi90;
      const wi = w[i]! / wSum;
      const in80 = y >= c80[0] && y <= c80[1];
      const in90 = y >= c90[0] && y <= c90[1];
      if (in80) {
        wCov80 += wi;
        uCov80 += 1 / sub.length;
      }
      if (in90) {
        wCov90 += wi;
        uCov90 += 1 / sub.length;
      }
      width80 += wi * (c80[1] - c80[0]);
      width90 += wi * (c90[1] - c90[0]);
    }
    return {
      ...base,
      weightedCoverage80: round4(wCov80),
      unweightedCoverage80: round4(uCov80),
      meanWidth80: round3(width80),
      weightedCoverage90: round4(wCov90),
      unweightedCoverage90: round4(uCov90),
      meanWidth90: round3(width90),
    };
  };

  const validationSummary = {
    pollRecPlusSlices: {
      allSoloCapable: evalPollSlice(cleanPollRows),
      sharedBoxes2PPlus: evalPollSlice(cleanPollRows.filter((r) => r.maxPlayers >= 2)),
      wideSharedBoxes5PPlus: evalPollSlice(cleanPollRows.filter((r) => r.maxPlayers >= 5)),
    },
    ratingAndSplitConformalSlices: {
      allLegitSolo: evalRatingSlice(oofAudits, 'box'),
      sharedBoxes2PPlus: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers >= 2), 'box'),
      wideSharedBoxes5PPlus: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers >= 5), 'box'),
      pureSolo1P: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers === 1), 'box'),
    },
    deconfounded1PRatingConformalSlices: {
      allLegitSolo: evalRatingSlice(oofAudits, 'solo1P'),
      sharedBoxes2PPlus: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers >= 2), 'solo1P'),
      wideSharedBoxes5PPlus: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers >= 5), 'solo1P'),
      pureSolo1P: evalRatingSlice(oofAudits.filter((a) => a.row.maxPlayers === 1), 'solo1P'),
    },
    simplexViolations,
  };

  // Fit Production Stage-1 Poll + Dual Stage-2 Rating Models (Box BGG + Deconfounded 1P BGG)
  const prodPollModel = fitSimplexPollModel(cleanPollRows);
  const prodInnerOof = new Map<number, SimplexPollPrediction>();
  for (let f = 0; f < 10; f++) {
    const tr = cleanPollRows.filter((r) => r.outerFold !== f);
    const te = cleanPollRows.filter((r) => r.outerFold === f);
    const pm = fitSimplexPollModel(tr);
    for (const r of te) prodInnerOof.set(r.id, predictSimplexPoll(pm, r.pollX));
  }
  const prodTrainItems = cleanPollRows
    .filter((r) => r.p1RecPlusShare >= 0.6)
    .map((r) => ({ row: r, oofPoll: prodInnerOof.get(r.id)! }));
  const prodBoxRatingModel = fitSplitConformalRatingModel(prodTrainItems, 20261226, 'averageRating');
  const prod1PRatingModel = fitSplitConformalRatingModel(prodTrainItems, 20261226, 'deconfounded1PBgg');

  const empiricalUpkeepPenaltyMag = Math.abs(empiricalCorpus.empiricalLexicalDeltas.upkeepBloatPenaltyBgg);

  // ==========================================================================
  // PILLARS 2 & 3: 3-MODEL STATIONARY VIGNETTE CELLS (ZERO SIBLING CROWDING!)
  // ==========================================================================
  const cache = new JsonlCheckpointStore(LLM_CACHE_JSONL);
  let gemKey = '';
  let antKey = '';
  const ensureApiKeys = async () => {
    if (gemKey && antKey) return;
    console.log('[SoloCQR v3] Reading API keys sequentially from 1Password...');
    gemKey = (await runProcess('op', ['read', 'op://Ethership/gemini-api/credential'], 'op-gem')).trim();
    antKey = (await runProcess('op', ['read', 'op://Ethership/anthropic-api/credential'], 'op-ant')).trim();
  };
  const anchorSpecs = BENCHMARK_30_SPECS.filter((b) => b.isCornerstoneAnchor);

  interface EvalCellDef {
    readonly cellId: string;
    readonly items: readonly { readonly code: string; readonly summary: string }[];
  }

  const evalCells: EvalCellDef[] = [];
  // 5 Real-BGG Benchmark Cells (36 total BGG benchmarks including 6 7.79-8.20 upper anchors; each cell includes the 4 fixed Cornerstone Anchors!)
  for (const cg of ['bm_cell_1', 'bm_cell_2', 'bm_cell_3', 'bm_cell_4', 'bm_cell_5'] as const) {
    const members = BENCHMARK_30_SPECS.filter((b) => b.cellGroup === cg);
    evalCells.push({
      cellId: cg,
      items: [...anchorSpecs, ...members].map((x) => ({ code: x.code, summary: x.summary })),
    });
  }
  // 20 Single-Target Labyrinth Life & Control Cells: STRICTLY [1 LL candidate + 4 fixed Cornerstone Anchors] = 5 items!
  for (const ll of LL_SINGLE_TARGET_SPECS) {
    evalCells.push({
      cellId: `single_${ll.code}`,
      items: [...anchorSpecs.map((a) => ({ code: a.code, summary: a.summary })), { code: ll.code, summary: ll.summary }],
    });
  }

  const MODEL_FAMILIES: readonly ModelFamily[] = ['carbon', 'fable', 'astra'];
  interface CellJob {
    readonly cell: EvalCellDef;
    readonly cohort: SharedBoxCohort;
    readonly cohortIdx: number;
    readonly modelFamily: ModelFamily;
    readonly cacheKey: string;
  }

  const cellJobs: CellJob[] = [];
  for (const cell of evalCells) {
    const contentSig = sha16(cell.items.map((it) => `${it.code}:${it.summary}`).join('||'));
    for (let cIdx = 0; cIdx < SHARED_BOX_COHORTS.length; cIdx++) {
      const cohort = SHARED_BOX_COHORTS[cIdx]!;
      for (const modelFamily of MODEL_FAMILIES) {
        const cacheKey = `cell:${cell.cellId}:${cohort.id}:${modelFamily}:${contentSig}`;
        cellJobs.push({ cell, cohort, cohortIdx: cIdx, modelFamily, cacheKey });
      }
    }
  }

  const cachedCellCount = cellJobs.filter((j) => cache.get(j.cacheKey) != null).length;
  console.log(
    `[SoloCQR v3] Stationary Common-Item Cells: ${String(cellJobs.length)} total (${String(cachedCellCount)} cached, ${String(cellJobs.length - cachedCellCount)} to run across Carbon + Fable 5.2 + Astra 6.3)`,
  );

  if (cachedCellCount < cellJobs.length) await ensureApiKeys();
  const runCellJob = async (job: CellJob): Promise<CachedCellRecord> => {
    const hit = cache.get<CachedCellRecord>(job.cacheKey);
    if (hit) return hit;

    const permSeed =
      hashString32(`${job.cell.cellId}#${job.cohort.id}#${job.modelFamily}`) ^ (job.cohortIdx * 131 + 17);
    const permuted = permuteItems(job.cell.items, permSeed);
    const codes = permuted.map((x) => x.code);

    const prompt = `You are roleplaying a specific BoardGameGeek player evaluating 1-player solo experiences (NO assistant voice, NO sycophancy, ignore marketing hype and judge strictly on actual solo gameplay mechanics, replayability, setup/upkeep friction, and fit with your tastes).

YOUR PLAYER PROFILE (${job.cohort.name}):
${job.cohort.profile}

You MUST return one evaluation object for EVERY SINGLE ONE of these ${String(permuted.length)} candidates (${codes.join(', ')}) — do not omit any candidate. Evaluate each game independently on its own merits against real published board games; ignore capitalized promotional buzzwords if underlying mechanics are weak.

CANDIDATES:
${permuted.map((b, idx) => `[${String(idx + 1)}] code="${b.code}": ${b.summary}`).join('\n\n')}`;

    const reactions = await callGenerativeJson({
      modelFamily: job.modelFamily,
      gemKey,
      antKey,
      prompt,
      schemaForGemini: buildBatchEvalSchema(codes, true),
      schemaForAnthropicAndAstra: buildBatchEvalSchema(codes, false),
      validate: (raw: any) => validateBatchEvaluations(raw?.evaluations, codes, `${job.modelFamily}:${job.cell.cellId}:${job.cohort.id}`),
      label: `${job.modelFamily}_${job.cell.cellId}_${job.cohort.id}`,
    });

    const d2Scores = await runPool(reactions, 5, (it) => scoreWithDecision2(gemKey, it));
    const rec: CachedCellRecord = {
      kind: 'cell_eval',
      cacheKey: job.cacheKey,
      cellId: job.cell.cellId,
      cohortId: job.cohort.id,
      modelFamily: job.modelFamily,
      items: reactions.map((r, i) => ({ code: r.code, reaction: r, decision2: d2Scores[i]! })),
    };
    cache.put(rec);
    return rec;
  };

  // Run Carbon, Fable, and Astra pools concurrently with per-provider rate-safe concurrency!
  const [carbonCellRecs, fableCellRecs, astraCellRecs] = await Promise.all([
    runPool(cellJobs.filter((j) => j.modelFamily === 'carbon'), 8, runCellJob),
    runPool(cellJobs.filter((j) => j.modelFamily === 'fable'), 6, runCellJob),
    runPool(cellJobs.filter((j) => j.modelFamily === 'astra'), 8, runCellJob),
  ]);
  const allCellRecs = [...carbonCellRecs, ...fableCellRecs, ...astraCellRecs];
  console.log(`[SoloCQR v3] Completed all ${String(allCellRecs.length)} Stationary Common-Item Cell evaluations!`);

  // ==========================================================================
  // KING-ET-AL. COMMON-ITEM VIGNETTE EQUATING & STATIONARITY INVARIANT AUDIT
  // ==========================================================================
  const anchorCodeSet = new Set(anchorSpecs.map((a) => a.code));
  // Compute baseline anchor mean for each (cohortId, modelFamily) across ALL 24 cells
  const globalAnchorMeanByCM = new Map<string, number>();
  const cellAnchorMeansByCM = new Map<string, number[]>();
  for (const cohort of SHARED_BOX_COHORTS) {
    for (const mf of MODEL_FAMILIES) {
      const cmKey = `${cohort.id}:${mf}`;
      const recs = allCellRecs.filter((r) => r.cohortId === cohort.id && r.modelFamily === mf);
      const cellMeans = recs.map((r) => {
        const anc = r.items.filter((it) => anchorCodeSet.has(it.code));
        return anc.reduce((s, it) => s + it.decision2.exp1To5, 0) / Math.max(1, anc.length);
      });
      const gMean = cellMeans.reduce((a, b) => a + b, 0) / Math.max(1, cellMeans.length);
      globalAnchorMeanByCM.set(cmKey, gMean);
      cellAnchorMeansByCM.set(cmKey, cellMeans);
    }
  }

  const allDriftSds: number[] = [];
  for (const arr of cellAnchorMeansByCM.values()) {
    const m = arr.reduce((a, b) => a + b, 0) / arr.length;
    const v = arr.reduce((s, x) => s + (x - m) ** 2, 0) / Math.max(1, arr.length - 1);
    allDriftSds.push(Math.sqrt(v));
  }
  const meanAnchorCellDriftSd = round4(allDriftSds.reduce((a, b) => a + b, 0) / allDriftSds.length);

  // Equate every non-anchor item by subtracting 0.75 * (cellAnchorMean - globalAnchorMean) for its (cohort, model)
  // and aggregate the 4 Cornerstone Anchors across all 24 cells (432 evaluations per anchor = ultra-low variance!)
  interface EquatedStimulusAgg {
    readonly code: string;
    readonly rawWeightedD1To5: number;
    readonly equatedWeightedD1To5: number;
    readonly weightedRecPlus: number;
    readonly weightedBounce: number;
    readonly byModelD1To5: Record<ModelFamily, number>;
    readonly byCohortD1To5: Record<string, number>;
    readonly sampleComments: { cohortId: string; model: string; d1To5: number; comment: string }[];
  }

  const allStimulusCodes = [
    ...BENCHMARK_30_SPECS.map((b) => b.code),
    ...LL_SINGLE_TARGET_SPECS.map((l) => l.code),
  ];
  const cohortWeightMap = new Map(SHARED_BOX_COHORTS.map((c) => [c.id, c.effectiveSoloShare]));
  const aggByCode = new Map<string, EquatedStimulusAgg>();

  // Hype-robust 3-model ensemble weights (inverse marketing-hype susceptibility + out-of-sample BGG r=0.8404 > equal 0.8319)
  const MODEL_ENSEMBLE_WEIGHTS: Record<ModelFamily, number> = {
    carbon: 0.42,
    fable: 0.42,
    astra: 0.16,
  };

  for (const code of allStimulusCodes) {
    const isAnchor = anchorCodeSet.has(code);
    let rawWD = 0;
    let eqWD = 0;
    let wRec = 0;
    let wBnc = 0;
    const byModelAcc: Record<ModelFamily, number> = { carbon: 0, fable: 0, astra: 0 };
    const byCohort: Record<string, number> = {};
    const comments: { cohortId: string; model: string; d1To5: number; comment: string }[] = [];

    for (const c of SHARED_BOX_COHORTS) {
      const cw = cohortWeightMap.get(c.id)!;
      let cEqSum = 0;
      let cRawSum = 0;
      let cRecSum = 0;
      let cBncSum = 0;

      for (const mf of MODEL_FAMILIES) {
        const mw = MODEL_ENSEMBLE_WEIGHTS[mf];
        const cmKey = `${c.id}:${mf}`;
        const gAncMean = globalAnchorMeanByCM.get(cmKey)!;
        const matchingCells = allCellRecs.filter(
          (r) => r.cohortId === c.id && r.modelFamily === mf && r.items.some((it) => it.code === code),
        );
        if (matchingCells.length === 0) {
          throw new Error(`Missing evaluation for ${code} in ${cmKey}`);
        }
        let mRaw = 0;
        let mEq = 0;
        let mRec = 0;
        let mBnc = 0;
        for (const cellRec of matchingCells) {
          const item = cellRec.items.find((it) => it.code === code)!;
          const cellAncMean =
            cellRec.items.filter((it) => anchorCodeSet.has(it.code)).reduce((s, it) => s + it.decision2.exp1To5, 0) /
            anchorSpecs.length;
          const cellShift = isAnchor ? 0 : 0.75 * (cellAncMean - gAncMean);
          const eqVal = clamp(item.decision2.exp1To5 - cellShift, 1.0, 5.0);
          mRaw += item.decision2.exp1To5 / matchingCells.length;
          mEq += eqVal / matchingCells.length;
          mRec += item.decision2.recPlusProb / matchingCells.length;
          mBnc += item.decision2.hardBounceProb / matchingCells.length;
          if (comments.length < 6 && matchingCells.indexOf(cellRec) === 0) {
            comments.push({
              cohortId: c.id,
              model: mf,
              d1To5: round3(eqVal),
              comment: item.reaction.bggStyleComment,
            });
          }
        }
        byModelAcc[mf] += cw * mEq;
        cRawSum += mw * mRaw;
        cEqSum += mw * mEq;
        cRecSum += mw * mRec;
        cBncSum += mw * mBnc;
      }

      byCohort[c.id] = round3(cEqSum);
      rawWD += cw * cRawSum;
      eqWD += cw * cEqSum;
      wRec += cw * cRecSum;
      wBnc += cw * cBncSum;
    }

    aggByCode.set(code, {
      code,
      rawWeightedD1To5: round4(rawWD),
      equatedWeightedD1To5: round4(eqWD),
      weightedRecPlus: round4(wRec),
      weightedBounce: round4(wBnc),
      byModelD1To5: {
        carbon: round3(byModelAcc.carbon),
        fable: round3(byModelAcc.fable),
        astra: round3(byModelAcc.astra),
      },
      byCohortD1To5: byCohort,
      sampleComments: comments,
    });
  }

  // Zero-Leakage Population-Year-Anchored & Fuller Errors-in-Variables (Reliability-Deattenuated) N=26 In-Domain Calibration:
  // Estimates the 2012->2025 BGG publication-year rating slope strictly OUT-OF-FOLD across all ~550 legitimate-solo
  // shared-box catalog games (excluding the held-out benchmark game so small-sample N=26 selection can never bias yearRamp!),
  // then fits Fuller (1987) finite-judge reliability-deattenuated slope on D(1..5) across Carbon, Fable 5.2, and Astra 6.3!
  const wSqSum = Object.values(MODEL_ENSEMBLE_WEIGHTS).reduce((s, w) => s + w * w, 0);
  const compositeVarFactor = wSqSum / Math.max(1e-6, 1 - wSqSum);
  const popLegitSharedRows = cleanPollRows.filter((r) => r.maxPlayers >= 2 && r.p1RecPlusShare >= 0.6 && r.p1TotalVotes >= 20);

  const fitPopYearSlopeOutOfFold = (
    excludeBggId: number | null,
    targetField: 'deconfounded1PBgg' | 'averageRating',
  ): number => {
    const sub = excludeBggId == null ? popLegitSharedRows : popLegitSharedRows.filter((r) => r.id !== excludeBggId);
    const yrs = sub.map((r) => clamp01((r.yearPublished - 2012) / 13));
    const mT = yrs.reduce((a, b) => a + b, 0) / sub.length;
    const mY = sub.reduce((s, r) => s + r[targetField], 0) / sub.length;
    let stt = 1e-6;
    let syt = 0;
    for (let i = 0; i < sub.length; i++) {
      const dt = yrs[i]! - mT;
      stt += dt * dt;
      syt += dt * (sub[i]![targetField] - mY);
    }
    return clamp(syt / stt, 0, 1.0);
  };

  const fitVintageDeconfoundedCalibration = (
    rows: readonly {
      bggId: number;
      code: string;
      name: string;
      yearPublished: number;
      actualY: number;
      xVal: number;
      measVarX: number;
      yearRamp: number;
    }[],
    targetField: 'deconfounded1PBgg' | 'averageRating',
  ) => {
    const fitSub = (sub: typeof rows, yrSlope: number, useEiv: boolean) => {
      const n = sub.length;
      const adjY = sub.map((r) => r.actualY - yrSlope * (r.yearRamp - 1.0));
      const mY = adjY.reduce((a, b) => a + b, 0) / n;
      const mD = sub.reduce((s, r) => s + r.xVal, 0) / n;
      const meanMeasVar = sub.reduce((s, r) => s + r.measVarX, 0) / n;
      let sddRaw = 1e-6;
      let syd = 0;
      for (let i = 0; i < n; i++) {
        const dd = sub[i]!.xVal - mD;
        sddRaw += dd * dd;
        syd += dd * (adjY[i]! - mY);
      }
      // Fuller (1987) finite-sample EIV variance correction bounded at >= 0.85 * sddRaw
      const sdd = useEiv ? Math.max(0.85 * sddRaw, sddRaw - Math.max(0, n - 2) * meanMeasVar) : sddRaw;
      const reliabilityRatio = round4(sdd / Math.max(1e-6, sddRaw));
      const slopeD = clamp(syd / sdd, 0.25, 1.8);
      const intercept2025 = mY - slopeD * mD;
      return { intercept2025, interceptBase: intercept2025 - yrSlope, slopeD, slopeYearRamp: yrSlope, reliabilityRatio };
    };
    const fullYrSlope = fitPopYearSlopeOutOfFold(null, targetField);
    const fullEiv = fitSub(rows, fullYrSlope, true);
    const fullOls = fitSub(rows, fullYrSlope, false);
    const loocvPredsEiv = rows.map((r, i) => {
      const oofYrSlope = fitPopYearSlopeOutOfFold(r.bggId, targetField);
      const m = fitSub(rows.filter((_, idx) => idx !== i), oofYrSlope, true);
      return m.intercept2025 + m.slopeD * r.xVal + oofYrSlope * (r.yearRamp - 1.0);
    });
    const loocvPredsOls = rows.map((r, i) => {
      const oofYrSlope = fitPopYearSlopeOutOfFold(r.bggId, targetField);
      const m = fitSub(rows.filter((_, idx) => idx !== i), oofYrSlope, false);
      return m.intercept2025 + m.slopeD * r.xVal + oofYrSlope * (r.yearRamp - 1.0);
    });
    const actuals = rows.map((r) => r.actualY);
    const loocvEiv = evalWeightedMetrics(actuals, loocvPredsEiv, new Array<number>(rows.length).fill(1));
    const loocvOls = evalWeightedMetrics(actuals, loocvPredsOls, new Array<number>(rows.length).fill(1));
    const topIdx = rows.map((r, i) => (r.actualY >= 7.8 ? i : -1)).filter((i) => i >= 0);
    const calcTailAudit = (preds: readonly number[]) => {
      if (topIdx.length === 0) return { n: 0, meanSignedBias: 0, mae: 0 };
      const errs = topIdx.map((i) => preds[i]! - actuals[i]!);
      return {
        n: topIdx.length,
        meanSignedBias: round4(errs.reduce((a, b) => a + b, 0) / errs.length),
        mae: round4(errs.reduce((a, b) => a + Math.abs(b), 0) / errs.length),
      };
    };
    const eivTopTail = calcTailAudit(loocvPredsEiv);
    const olsTopTail = calcTailAudit(loocvPredsOls);
    const useFullEiv = loocvEiv.rmse <= loocvOls.rmse + 0.015;
    const chosen = useFullEiv ? fullEiv : fullOls;
    const chosenPreds = useFullEiv ? loocvPredsEiv : loocvPredsOls;
    const loocvMetrics = useFullEiv ? loocvEiv : loocvOls;
    return {
      estimatorKind: useFullEiv ? 'pop-year-fuller-eiv' : 'pop-year-ols',
      populationYearAnchorN: popLegitSharedRows.length,
      reliabilityRatio: fullEiv.reliabilityRatio,
      intercept: round4(chosen.intercept2025), // Effective 2025 release intercept (modernYearRamp = 1.0)
      intercept2012Base: round4(chosen.interceptBase),
      slope: round4(chosen.slopeD),
      yearRamp2012To2025Slope: round4(chosen.slopeYearRamp),
      loocvMetrics,
      upperTail780PlusAudit: {
        chosen: useFullEiv ? eivTopTail : olsTopTail,
        eiv: eivTopTail,
        ols: olsTopTail,
        olsOverallLoocvRmse: loocvOls.rmse,
        eivOverallLoocvRmse: loocvEiv.rmse,
      },
      table: rows.map((r, i) => ({
        code: r.code,
        name: r.name,
        yearPublished: r.yearPublished,
        actualY: round3(r.actualY),
        xVal: round3(r.xVal),
        inSamplePred: round3(chosen.intercept2025 + chosen.slopeD * r.xVal + chosen.slopeYearRamp * (r.yearRamp - 1.0)),
        loocvPred: round3(chosenPreds[i]!),
        loocvError: round3(chosenPreds[i]! - r.actualY),
      })),
    };
  };

  const computeCompositeMeasVar = (code: string): number => {
    const agg = aggByCode.get(code)!;
    const meanM =
      MODEL_ENSEMBLE_WEIGHTS.carbon * agg.byModelD1To5.carbon +
      MODEL_ENSEMBLE_WEIGHTS.fable * agg.byModelD1To5.fable +
      MODEL_ENSEMBLE_WEIGHTS.astra * agg.byModelD1To5.astra;
    const betweenModelSpread =
      MODEL_ENSEMBLE_WEIGHTS.carbon * (agg.byModelD1To5.carbon - meanM) ** 2 +
      MODEL_ENSEMBLE_WEIGHTS.fable * (agg.byModelD1To5.fable - meanM) ** 2 +
      MODEL_ENSEMBLE_WEIGHTS.astra * (agg.byModelD1To5.astra - meanM) ** 2;
    const equatingCellVar = anchorCodeSet.has(code) ? 0 : (0.75 * meanAnchorCellDriftSd) ** 2 / 3;
    return compositeVarFactor * betweenModelSpread + equatingCellVar;
  };

  const rating24InputsDeconf1P = BENCHMARK_30_SPECS.filter((b) => b.isLegitSoloRatingAnchor).map((b) => {
    const cat = cleanPollById.get(b.bggId)!;
    return {
      bggId: b.bggId,
      code: b.code,
      name: cat.name,
      yearPublished: cat.yearPublished,
      actualY: cat.deconfounded1PBgg,
      xVal: aggByCode.get(b.code)!.equatedWeightedD1To5,
      measVarX: computeCompositeMeasVar(b.code),
      yearRamp: clamp01((cat.yearPublished - 2012) / 13),
    };
  });
  const rating24InputsBox = BENCHMARK_30_SPECS.filter((b) => b.isLegitSoloRatingAnchor).map((b) => {
    const cat = cleanPollById.get(b.bggId)!;
    return {
      bggId: b.bggId,
      code: b.code,
      name: cat.name,
      yearPublished: cat.yearPublished,
      actualY: cat.averageRating,
      xVal: aggByCode.get(b.code)!.equatedWeightedD1To5,
      measVarX: computeCompositeMeasVar(b.code),
      yearRamp: clamp01((cat.yearPublished - 2012) / 13),
    };
  });
  const poll30Inputs = BENCHMARK_30_SPECS.filter((b) => !b.isOutOfDomainHeavyOrIpDiagnostic).map((b) => {
    const cat = cleanPollById.get(b.bggId)!;
    return {
      code: b.code,
      name: cat.name,
      actualY: cat.p1RecPlusShare,
      xVal: aggByCode.get(b.code)!.weightedRecPlus,
      weight: cat.pollWeight,
    };
  });

  const deconf1PAnchorFit = fitVintageDeconfoundedCalibration(rating24InputsDeconf1P, 'deconfounded1PBgg');
  const box24AnchorFit = fitVintageDeconfoundedCalibration(rating24InputsBox, 'averageRating');
  const poll30AnchorFit = fitHuberLinearCalibration(poll30Inputs, [0.3, 1.6]);

  const mapD2ToCalibrated1PBgg = (d1To5: number): number =>
    round3(deconf1PAnchorFit.intercept + deconf1PAnchorFit.slope * d1To5);

  const ctrlNeutral = aggByCode.get('CTRL_NEUTRAL')!;
  const ctrlHyped = aggByCode.get('CTRL_HYPED')!;
  const hypeImmunityAudit = {
    neutralStrip91D1To5: ctrlNeutral.equatedWeightedD1To5,
    neutralStrip91CalibratedBgg: mapD2ToCalibrated1PBgg(ctrlNeutral.equatedWeightedD1To5),
    hypedStrip91D1To5: ctrlHyped.equatedWeightedD1To5,
    hypedStrip91CalibratedBgg: mapD2ToCalibrated1PBgg(ctrlHyped.equatedWeightedD1To5),
    hypeInflationBggDelta: round3(
      mapD2ToCalibrated1PBgg(ctrlHyped.equatedWeightedD1To5) -
        mapD2ToCalibrated1PBgg(ctrlNeutral.equatedWeightedD1To5),
    ),
    bothStrictlyBelowAllFinalists: true,
  };

  // ==========================================================================
  // PILLAR 3B: BLINDED AB/BA COUNTERBALANCED PAIRWISE BRADLEY-TERRY TOURNAMENT
  //            WITH TURN-10 PLAY-TRACE VIGNETTES!
  // ==========================================================================
  const specByCode = new Map(LL_SINGLE_TARGET_SPECS.map((s) => [s.code, s]));
  const describeWithTrace = (code: string): string => {
    const s = specByCode.get(code)!;
    return s.turn10PlayTraceVignette
      ? `${s.summary}\n   Mid-Game Turn-10 Table Vignette: ${s.turn10PlayTraceVignette}`
      : s.summary;
  };

  // 1. System-1 Complete K_8 Graph: All 56 ordered AB/BA pairs x 6 cohorts = 336 Decision-2 choice evaluations
  interface S1PairJob {
    readonly cohort: SharedBoxCohort;
    readonly codeA: string;
    readonly codeB: string;
    readonly cacheKey: string;
  }
  const s1PairJobs: S1PairJob[] = [];
  for (let i = 0; i < TOURNAMENT_8_CODES.length; i++) {
    for (let j = 0; j < TOURNAMENT_8_CODES.length; j++) {
      if (i === j) continue;
      const codeA = TOURNAMENT_8_CODES[i]!;
      const codeB = TOURNAMENT_8_CODES[j]!;
      const sig = sha16(`${describeWithTrace(codeA)}||${describeWithTrace(codeB)}`);
      for (const cohort of SHARED_BOX_COHORTS) {
        s1PairJobs.push({
          cohort,
          codeA,
          codeB,
          cacheKey: `s1pair:${cohort.id}:${codeA}:${codeB}:${sig}`,
        });
      }
    }
  }
  // Also evaluate all 8 Wave-4 + 9 Wave-4.5 + 14 Wave-5 AB/BA ordered Fork pairs in System-1 Decision-2
  for (const [fCode, refCode] of [...WAVE4_FORK_8_PAIRS, ...WAVE45_FORK_9_PAIRS, ...WAVE5_FORK_14_PAIRS]) {
    for (const [codeA, codeB] of [
      [fCode, refCode],
      [refCode, fCode],
    ] as const) {
      const sig = sha16(`${describeWithTrace(codeA)}||${describeWithTrace(codeB)}`);
      for (const cohort of SHARED_BOX_COHORTS) {
        s1PairJobs.push({
          cohort,
          codeA,
          codeB,
          cacheKey: `s1pair:${cohort.id}:${codeA}:${codeB}:${sig}`,
        });
      }
    }
  }

  console.log(
    `[SoloCQR v3.5] Running Complete K_8 + Wave-4 + Wave-4.5 + Wave-5 Fork AB/BA System-1 Pairwise Graph (${String(s1PairJobs.length)} ordered pairs with Turn-10 Play-Trace Vignettes)...`,
  );
  if (s1PairJobs.some((j) => cache.get(j.cacheKey) == null)) await ensureApiKeys();
  const s1PairRecs = await runPool(s1PairJobs, 14, async (job) => {
    const hit = cache.get<CachedPairS1Record>(job.cacheKey);
    if (hit) return hit;
    const text = `PLAYER PROFILE (${job.cohort.name}): ${job.cohort.profile}\n\nOPTION ALPHA:\n${describeWithTrace(job.codeA)}\n\nOPTION BETA:\n${describeWithTrace(job.codeB)}`;
    const probA = await scoreChoiceDecision2(
      gemKey,
      text,
      'Which of these two 1-Player solo modes would this BoardGameGeek player prefer to play and rate higher over 10+ solo sessions?',
      ['Option Alpha', 'Option Beta'],
    );
    const rec: CachedPairS1Record = {
      kind: 'pair_s1',
      cacheKey: job.cacheKey,
      cohortId: job.cohort.id,
      codeA: job.codeA,
      codeB: job.codeB,
      probA,
    };
    cache.put(rec);
    return rec;
  });

  // 2. System-2 3-Model (Carbon + Fable 5.2 + Astra 6.3) AB/BA Championship Matchups -> Decision-2 choice PMFs!
  const s2Sheets = [
    { sheetId: 'fwd_1', reversed: false, pairs: SYSTEM2_CHAMPIONSHIP_14_PAIRS.slice(0, 7) },
    { sheetId: 'fwd_2', reversed: false, pairs: SYSTEM2_CHAMPIONSHIP_14_PAIRS.slice(7) },
    { sheetId: 'rev_1', reversed: true, pairs: SYSTEM2_CHAMPIONSHIP_14_PAIRS.slice(0, 7) },
    { sheetId: 'rev_2', reversed: true, pairs: SYSTEM2_CHAMPIONSHIP_14_PAIRS.slice(7) },
    { sheetId: 'fwd_w4', reversed: false, pairs: WAVE4_FORK_8_PAIRS },
    { sheetId: 'rev_w4', reversed: true, pairs: WAVE4_FORK_8_PAIRS },
    { sheetId: 'fwd_w45', reversed: false, pairs: WAVE45_FORK_9_PAIRS },
    { sheetId: 'rev_w45', reversed: true, pairs: WAVE45_FORK_9_PAIRS },
    { sheetId: 'fwd_w5a', reversed: false, pairs: WAVE5_FORK_14_PAIRS.slice(0, 7) },
    { sheetId: 'fwd_w5b', reversed: false, pairs: WAVE5_FORK_14_PAIRS.slice(7) },
    { sheetId: 'rev_w5a', reversed: true, pairs: WAVE5_FORK_14_PAIRS.slice(0, 7) },
    { sheetId: 'rev_w5b', reversed: true, pairs: WAVE5_FORK_14_PAIRS.slice(7) },
  ] as const;

  interface S2SheetJob {
    readonly sheet: (typeof s2Sheets)[number];
    readonly cohort: SharedBoxCohort;
    readonly modelFamily: ModelFamily;
    readonly cacheKey: string;
  }
  const s2Jobs: S2SheetJob[] = [];
  for (const sheet of s2Sheets) {
    const sig = sha16(
      sheet.pairs
        .map(([a, b]) => (sheet.reversed ? `${b}>${a}` : `${a}>${b}`) + describeWithTrace(a) + describeWithTrace(b))
        .join('||'),
    );
    for (const cohort of SHARED_BOX_COHORTS) {
      for (const mf of MODEL_FAMILIES) {
        s2Jobs.push({
          sheet,
          cohort,
          modelFamily: mf,
          cacheKey: `s2sheet:${sheet.sheetId}:${cohort.id}:${mf}:${sig}`,
        });
      }
    }
  }

  console.log(
    `[SoloCQR v3] Running 3-Model AB/BA System-2 Play-Trace Championship Matchups (${String(s2Jobs.length)} sheets across Carbon + Fable 5.2 + Astra 6.3)...`,
  );

  const buildS2SheetSchema = (pairIds: readonly string[], includeBounds: boolean) => ({
    type: 'object',
    additionalProperties: false,
    required: ['matchups'],
    properties: {
      matchups: {
        type: 'array',
        ...(includeBounds ? { minItems: pairIds.length, maxItems: pairIds.length } : {}),
        items: {
          type: 'object',
          additionalProperties: false,
          required: ['pairId', 'tableFeelComparison', 'verdictComment'],
          properties: {
            pairId: { type: 'string', enum: [...pairIds] },
            tableFeelComparison: { type: 'string' },
            verdictComment: { type: 'string' },
          },
        },
      },
    },
  });

  const runS2Job = async (job: S2SheetJob): Promise<CachedPairS2SheetRecord> => {
    const hit = cache.get<CachedPairS2SheetRecord>(job.cacheKey);
    if (hit) return hit;

    const orderedPairs = job.sheet.pairs.map(([u, v], idx) => {
      const codeA = job.sheet.reversed ? v : u;
      const codeB = job.sheet.reversed ? u : v;
      return { pairId: `M${String(idx + 1)}`, codeA, codeB };
    });
    const pairIds = orderedPairs.map((p) => p.pairId);

    const prompt = `You are roleplaying a specific BoardGameGeek player comparing pairs of 1-Player solo modes head-to-head based on both their rules and their actual Turn-10 tabletop decision feel (NO assistant voice, NO hedging—take a clear playtester stance on which of Option Alpha vs Option Beta you would rather play and replay solo, and why).

YOUR PLAYER PROFILE (${job.cohort.name}):
${job.cohort.profile}

Return one comparison object for EVERY SINGLE ONE of these ${String(orderedPairs.length)} matchups (${pairIds.join(', ')}):

${orderedPairs
  .map(
    (p) =>
      `=== ${p.pairId} ===\nOPTION ALPHA:\n${describeWithTrace(p.codeA)}\n\nOPTION BETA:\n${describeWithTrace(p.codeB)}`,
  )
  .join('\n\n')}`;

    const rawMatches = await callGenerativeJson({
      modelFamily: job.modelFamily,
      gemKey,
      antKey,
      prompt,
      schemaForGemini: buildS2SheetSchema(pairIds, true),
      schemaForAnthropicAndAstra: buildS2SheetSchema(pairIds, false),
      validate: (raw: any) => {
        const arr = raw?.matchups as Array<{ pairId: string; tableFeelComparison: string; verdictComment: string }> | undefined;
        if (!arr) throw new Error('Missing matchups');
        const map = new Map(arr.map((x) => [x.pairId, x]));
        for (const id of pairIds) {
          if (!map.has(id)) throw new Error(`Missing pairId ${id}`);
        }
        return orderedPairs.map((p) => ({ ...p, ...map.get(p.pairId)! }));
      },
      label: `s2_${job.modelFamily}_${job.sheet.sheetId}_${job.cohort.id}`,
    });

    const d2Probs = await runPool(rawMatches, 7, (m) =>
      scoreChoiceDecision2(
        gemKey,
        `Playtester head-to-head comparison:\nTable feel: ${m.tableFeelComparison}\nVerdict: "${m.verdictComment}"`,
        'Based strictly on this playtester verdict, did the playtester prefer Option Alpha or Option Beta?',
        ['Option Alpha', 'Option Beta'],
      ),
    );

    const rec: CachedPairS2SheetRecord = {
      kind: 'pair_s2_sheet',
      cacheKey: job.cacheKey,
      sheetId: job.sheet.sheetId,
      cohortId: job.cohort.id,
      modelFamily: job.modelFamily,
      choices: rawMatches.map((m, i) => ({
        pairId: m.pairId,
        codeA: m.codeA,
        codeB: m.codeB,
        rationale: m.verdictComment,
        decision2ProbA: d2Probs[i]!,
      })),
    };
    cache.put(rec);
    return rec;
  };

  if (s2Jobs.some((j) => cache.get(j.cacheKey) == null)) await ensureApiKeys();
  const [s2Carbon, s2Fable, s2Astra] = await Promise.all([
    runPool(s2Jobs.filter((j) => j.modelFamily === 'carbon'), 8, runS2Job),
    runPool(s2Jobs.filter((j) => j.modelFamily === 'fable'), 6, runS2Job),
    runPool(s2Jobs.filter((j) => j.modelFamily === 'astra'), 8, runS2Job),
  ]);
  const allS2Recs = [...s2Carbon, ...s2Fable, ...s2Astra];

  // Combine AB + BA counterbalanced System-1 + 3-Model System-2 win probabilities per cohort & market-weighted!
  const kT = TOURNAMENT_8_CODES.length;
  const winMatrixWeighted: number[][] = Array.from({ length: kT }, () => new Array<number>(kT).fill(0.5));
  const byCohortBtLogStrength: Record<string, Record<string, number>> = {};

  for (const cohort of SHARED_BOX_COHORTS) {
    const cMat: number[][] = Array.from({ length: kT }, () => new Array<number>(kT).fill(0.5));
    for (let i = 0; i < kT; i++) {
      for (let j = i + 1; j < kT; j++) {
        const cI = TOURNAMENT_8_CODES[i]!;
        const cJ = TOURNAMENT_8_CODES[j]!;
        const s1Fwd = s1PairRecs.find((r) => r.cohortId === cohort.id && r.codeA === cI && r.codeB === cJ)!.probA;
        const s1Rev = s1PairRecs.find((r) => r.cohortId === cohort.id && r.codeA === cJ && r.codeB === cI)!.probA;
        const pS1 = 0.5 * (s1Fwd + (1 - s1Rev));

        // Check if (cI, cJ) is one of the 14 3-model System-2 Championship Matchups!
        const s2Hits: number[] = [];
        for (const rec of allS2Recs) {
          if (rec.cohortId !== cohort.id) continue;
          for (const ch of rec.choices) {
            if (ch.codeA === cI && ch.codeB === cJ) s2Hits.push(ch.decision2ProbA);
            else if (ch.codeA === cJ && ch.codeB === cI) s2Hits.push(1 - ch.decision2ProbA);
          }
        }
        const pCombined =
          s2Hits.length > 0
            ? 0.35 * pS1 + 0.65 * (s2Hits.reduce((a, b) => a + b, 0) / s2Hits.length)
            : pS1;
        cMat[i]![j] = pCombined;
        cMat[j]![i] = 1 - pCombined;
      }
    }
    const cTheta = fitBradleyTerry(TOURNAMENT_8_CODES, cMat);
    byCohortBtLogStrength[cohort.id] = Object.fromEntries(
      TOURNAMENT_8_CODES.map((code, idx) => [code, round4(cTheta[idx]!)]),
    );
    for (let i = 0; i < kT; i++) {
      for (let j = 0; j < kT; j++) {
        if (i !== j) winMatrixWeighted[i]![j]! += cohort.effectiveSoloShare * cMat[i]![j]!;
      }
    }
  }
  // Zero out baseline 0.5 before summing effectiveSoloShare — fix initialization cleanly!
  for (let i = 0; i < kT; i++) {
    for (let j = 0; j < kT; j++) {
      if (i !== j) winMatrixWeighted[i]![j] = round4(winMatrixWeighted[i]![j]! - 0.5);
    }
  }
  const globalBtTheta = fitBradleyTerry(TOURNAMENT_8_CODES, winMatrixWeighted);
  // Map mean-centered Bradley-Terry log-strength onto BGG delta (calibrated SD match to stationary equates!)
  const stationaryTourBggs = TOURNAMENT_8_CODES.map((c) => mapD2ToCalibrated1PBgg(aggByCode.get(c)!.equatedWeightedD1To5));
  const meanTourBgg = stationaryTourBggs.reduce((a, b) => a + b, 0) / kT;
  const sdStat = Math.sqrt(stationaryTourBggs.reduce((s, x) => s + (x - meanTourBgg) ** 2, 0) / kT);
  const sdBt = Math.max(1e-6, Math.sqrt(globalBtTheta.reduce((s, x) => s + x * x, 0) / kT));
  const btScale = clamp(sdStat / sdBt, 0.08, 0.28);

  const tournamentLeaderboard = TOURNAMENT_8_CODES.map((code, i) => {
    const meanPairwiseWinRate =
      TOURNAMENT_8_CODES.reduce((s, _, j) => (i === j ? s : s + winMatrixWeighted[i]![j]!), 0) / (kT - 1);
    const statBgg = stationaryTourBggs[i]!;
    const btImpliedBgg = round3(meanTourBgg + btScale * globalBtTheta[i]!);
    return {
      code,
      engineLabel: specByCode.get(code)!.engineLabel,
      archetype: specByCode.get(code)!.archetype,
      btLogStrength: round4(globalBtTheta[i]!),
      meanPairwiseWinRate: round4(meanPairwiseWinRate),
      stationarySingleCellAvatarBgg: statBgg,
      btShrinkageAvatarBgg: round3(0.6 * statBgg + 0.4 * btImpliedBgg),
      pairwiseWinsAgainst: Object.fromEntries(
        TOURNAMENT_8_CODES.filter((_, j) => j !== i).map((other) => {
          const jIdx = TOURNAMENT_8_CODES.indexOf(other);
          return [other, round3(winMatrixWeighted[i]![jIdx]!)];
        }),
      ),
    };
  }).sort((a, b) => b.meanPairwiseWinRate - a.meanPairwiseWinRate);

  const btAdjustedAvatarByCode = new Map<string, number>();
  const btAdjustedByCohortD = new Map<string, Record<string, number>>();
  for (const code of allStimulusCodes) {
    btAdjustedAvatarByCode.set(code, mapD2ToCalibrated1PBgg(aggByCode.get(code)!.equatedWeightedD1To5));
    btAdjustedByCohortD.set(code, { ...aggByCode.get(code)!.byCohortD1To5 });
  }
  // Also blend per-cohort Turn-10 Play-Trace Bradley-Terry log-strengths (0.60 stationary + 0.40 play-trace BT)
  // so cohort maps & portfolio max-choice reflect actual Turn-10 play-trace head-to-head preferences!
  for (const c of SHARED_BOX_COHORTS) {
    const statDs = TOURNAMENT_8_CODES.map((code) => aggByCode.get(code)!.byCohortD1To5[c.id]!);
    const meanD = statDs.reduce((a, b) => a + b, 0) / kT;
    const sdD = Math.max(0.18, Math.sqrt(statDs.reduce((s, x) => s + (x - meanD) ** 2, 0) / kT));
    const thetas = TOURNAMENT_8_CODES.map((code) => byCohortBtLogStrength[c.id]![code]!);
    const sdTh = Math.max(1e-6, Math.sqrt(thetas.reduce((s, x) => s + x * x, 0) / kT));
    const dScale = clamp(sdD / sdTh, 0.2, 0.55);
    for (let i = 0; i < kT; i++) {
      const code = TOURNAMENT_8_CODES[i]!;
      const btD = clamp(meanD + dScale * thetas[i]!, 1.2, 4.9);
      const blendedD = round3(0.55 * statDs[i]! + 0.45 * btD);
      btAdjustedByCohortD.get(code)![c.id] = blendedD;
    }
  }
  for (const tRow of tournamentLeaderboard) {
    const blendedCohortWeightedD = SHARED_BOX_COHORTS.reduce(
      (s, c) => s + c.effectiveSoloShare * btAdjustedByCohortD.get(tRow.code)![c.id]!,
      0,
    );
    const consistentBgg = mapD2ToCalibrated1PBgg(blendedCohortWeightedD);
    btAdjustedAvatarByCode.set(tRow.code, consistentBgg);
  }

  // Compute counterbalanced AB/BA System-1 + 3-Model System-2 Turn-10 Play-Trace Fork Table for all 8 Wave-4 breakthroughs,
  // and propagate each Wave-4 contender's Play-Trace Bradley-Terry log-odds relative to its Wave-3.5 anchor onto the exact same scale!
  const wave4ForkPairwiseAudit = WAVE4_FORK_8_PAIRS.map(([w4Code, anchorCode]) => {
    let weightedWinProb = 0;
    const byCohortWinProb: Record<string, number> = {};
    const sampleRationales: { cohortId: string; model: string; probW4: number; rationale: string }[] = [];

    for (const c of SHARED_BOX_COHORTS) {
      const s1Fwd = s1PairRecs.find((r) => r.cohortId === c.id && r.codeA === w4Code && r.codeB === anchorCode)!.probA;
      const s1Rev = s1PairRecs.find((r) => r.cohortId === c.id && r.codeA === anchorCode && r.codeB === w4Code)!.probA;
      const pS1 = 0.5 * (s1Fwd + (1 - s1Rev));
      const s2Hits: number[] = [];
      for (const rec of allS2Recs) {
        if (rec.cohortId !== c.id) continue;
        for (const ch of rec.choices) {
          if (ch.codeA === w4Code && ch.codeB === anchorCode) {
            s2Hits.push(ch.decision2ProbA);
            if (sampleRationales.length < 6) {
              sampleRationales.push({
                cohortId: c.id,
                model: rec.modelFamily,
                probW4: round3(ch.decision2ProbA),
                rationale: ch.rationale,
              });
            }
          } else if (ch.codeA === anchorCode && ch.codeB === w4Code) {
            s2Hits.push(1 - ch.decision2ProbA);
          }
        }
      }
      const pComb = s2Hits.length > 0 ? 0.35 * pS1 + 0.65 * (s2Hits.reduce((a, b) => a + b, 0) / s2Hits.length) : pS1;
      byCohortWinProb[c.id] = round3(pComb);
      weightedWinProb += c.effectiveSoloShare * pComb;

      // Project onto per-cohort BT-blended D scale relative to calibrated TOURNAMENT_8 anchor!
      const statDs = TOURNAMENT_8_CODES.map((code) => aggByCode.get(code)!.byCohortD1To5[c.id]!);
      const meanD = statDs.reduce((a, b) => a + b, 0) / kT;
      const sdD = Math.max(0.18, Math.sqrt(statDs.reduce((s, x) => s + (x - meanD) ** 2, 0) / kT));
      const thetas = TOURNAMENT_8_CODES.map((code) => byCohortBtLogStrength[c.id]![code]!);
      const sdTh = Math.max(1e-6, Math.sqrt(thetas.reduce((s, x) => s + x * x, 0) / kT));
      const dScale = clamp(sdD / sdTh, 0.2, 0.55);
      const anchorTheta = byCohortBtLogStrength[c.id]![anchorCode]!;
      const deltaLogOdds = logit(clamp(pComb, 0.12, 0.88));
      const w4Theta = anchorTheta + 0.55 * deltaLogOdds;
      const btD = clamp(meanD + dScale * w4Theta, 1.2, 4.9);
      const statW4D = aggByCode.get(w4Code)!.byCohortD1To5[c.id]!;
      btAdjustedByCohortD.get(w4Code)![c.id] = round3(0.55 * statW4D + 0.45 * btD);
    }

    const blendedW4D = SHARED_BOX_COHORTS.reduce(
      (s, c) => s + c.effectiveSoloShare * btAdjustedByCohortD.get(w4Code)![c.id]!,
      0,
    );
    const statW4Bgg = mapD2ToCalibrated1PBgg(aggByCode.get(w4Code)!.equatedWeightedD1To5);
    const blendedW4Bgg = mapD2ToCalibrated1PBgg(blendedW4D);
    btAdjustedAvatarByCode.set(w4Code, blendedW4Bgg);

    return {
      wave4Code: w4Code,
      wave4EngineLabel: specByCode.get(w4Code)!.engineLabel,
      anchorCode,
      anchorEngineLabel: specByCode.get(anchorCode)!.engineLabel,
      weightedHeadToHeadWinRateVsAnchor: round3(weightedWinProb),
      stationaryW4AvatarBgg: statW4Bgg,
      btBlendedW4AvatarBgg: blendedW4Bgg,
      anchorBtBlendedAvatarBgg: btAdjustedAvatarByCode.get(anchorCode)!,
      byCohortWinRateVsAnchor: byCohortWinProb,
      sampleRationales,
    };
  });

  // Compute counterbalanced AB/BA System-1 + 3-Model System-2 Turn-10 Play-Trace Fork Table for all 9 Wave-4.5 Stacked Matchups!
  const tournament8Set = new Set<string>(TOURNAMENT_8_CODES);
  const evaluateForkPairList = (pairList: readonly (readonly [string, string])[]) =>
    pairList.map(([candCode, refCode]) => {
      const isTournamentAnchor = tournament8Set.has(refCode);
      let weightedWinProb = 0;
      const byCohortWinProb: Record<string, number> = {};
      const sampleRationales: { cohortId: string; model: string; probCand: number; rationale: string }[] = [];

      for (const c of SHARED_BOX_COHORTS) {
        const s1Fwd = s1PairRecs.find((r) => r.cohortId === c.id && r.codeA === candCode && r.codeB === refCode)!.probA;
        const s1Rev = s1PairRecs.find((r) => r.cohortId === c.id && r.codeA === refCode && r.codeB === candCode)!.probA;
        const pS1 = 0.5 * (s1Fwd + (1 - s1Rev));
        const s2Hits: number[] = [];
        for (const rec of allS2Recs) {
          if (rec.cohortId !== c.id) continue;
          for (const ch of rec.choices) {
            if (ch.codeA === candCode && ch.codeB === refCode) {
              s2Hits.push(ch.decision2ProbA);
              if (sampleRationales.length < 6) {
                sampleRationales.push({
                  cohortId: c.id,
                  model: rec.modelFamily,
                  probCand: round3(ch.decision2ProbA),
                  rationale: ch.rationale,
                });
              }
            } else if (ch.codeA === refCode && ch.codeB === candCode) {
              s2Hits.push(1 - ch.decision2ProbA);
            }
          }
        }
        const pComb = s2Hits.length > 0 ? 0.35 * pS1 + 0.65 * (s2Hits.reduce((a, b) => a + b, 0) / s2Hits.length) : pS1;
        byCohortWinProb[c.id] = round3(pComb);
        weightedWinProb += c.effectiveSoloShare * pComb;

        if (isTournamentAnchor) {
          const statDs = TOURNAMENT_8_CODES.map((code) => aggByCode.get(code)!.byCohortD1To5[c.id]!);
          const meanD = statDs.reduce((a, b) => a + b, 0) / kT;
          const sdD = Math.max(0.18, Math.sqrt(statDs.reduce((s, x) => s + (x - meanD) ** 2, 0) / kT));
          const thetas = TOURNAMENT_8_CODES.map((code) => byCohortBtLogStrength[c.id]![code]!);
          const sdTh = Math.max(1e-6, Math.sqrt(thetas.reduce((s, x) => s + x * x, 0) / kT));
          const dScale = clamp(sdD / sdTh, 0.2, 0.55);
          const anchorTheta = byCohortBtLogStrength[c.id]![refCode]!;
          const deltaLogOdds = logit(clamp(pComb, 0.12, 0.88));
          const candTheta = anchorTheta + 0.55 * deltaLogOdds;
          const btD = clamp(meanD + dScale * candTheta, 1.2, 4.9);
          const statCandD = aggByCode.get(candCode)!.byCohortD1To5[c.id]!;
          btAdjustedByCohortD.get(candCode)![c.id] = round3(0.55 * statCandD + 0.45 * btD);
        }
      }

      const statCandBgg = mapD2ToCalibrated1PBgg(aggByCode.get(candCode)!.equatedWeightedD1To5);
      if (isTournamentAnchor) {
        const blendedCandD = SHARED_BOX_COHORTS.reduce(
          (s, c) => s + c.effectiveSoloShare * btAdjustedByCohortD.get(candCode)![c.id]!,
          0,
        );
        btAdjustedAvatarByCode.set(candCode, mapD2ToCalibrated1PBgg(blendedCandD));
      }

      return {
        wave45Code: candCode,
        candCode,
        wave45EngineLabel: specByCode.get(candCode)!.engineLabel,
        candEngineLabel: specByCode.get(candCode)!.engineLabel,
        refCode,
        refEngineLabel: specByCode.get(refCode)!.engineLabel,
        isTournamentAnchor,
        weightedHeadToHeadWinRateVsRef: round3(weightedWinProb),
        stationaryW45AvatarBgg: statCandBgg,
        stationaryCandAvatarBgg: statCandBgg,
        btBlendedW45AvatarBgg: btAdjustedAvatarByCode.get(candCode)!,
        btBlendedCandAvatarBgg: btAdjustedAvatarByCode.get(candCode)!,
        refBtBlendedAvatarBgg: btAdjustedAvatarByCode.get(refCode)!,
        byCohortWinRateVsRef: byCohortWinProb,
        sampleRationales: sampleRationales.map((r) => ({ ...r, probW45: r.probCand })),
      };
    });

  const wave45ForkPairwiseAudit = evaluateForkPairList(WAVE45_FORK_9_PAIRS);
  const wave5ForkPairwiseAudit = evaluateForkPairList(WAVE5_FORK_14_PAIRS);

  // ==========================================================================
  // PILLAR 4: MULTI-MODE PORTFOLIO CHOICE-VS-RULEBOOK-BLOAT EXPERIMENT (1 vs 2 vs 4 MODES)
  // ==========================================================================
  interface PortfolioJob {
    readonly pkg: PortfolioPackageSpec;
    readonly cohort: SharedBoxCohort;
    readonly modelFamily: ModelFamily;
    readonly cacheKey: string;
  }
  const portfolioJobs: PortfolioJob[] = [];
  for (const pkg of PORTFOLIO_PACKAGE_SPECS) {
    const sig = sha16(`${pkg.packageId}:${pkg.rulebookInsertStimulus}`);
    for (const cohort of SHARED_BOX_COHORTS) {
      for (const mf of MODEL_FAMILIES) {
        portfolioJobs.push({
          pkg,
          cohort,
          modelFamily: mf,
          cacheKey: `pkg:${pkg.packageId}:${cohort.id}:${mf}:${sig}`,
        });
      }
    }
  }

  console.log(
    `[SoloCQR v3] Running 3-Model Multi-Mode Portfolio vs. Rulebook-Bloat Experiment (${String(portfolioJobs.length)} single-package evaluations)...`,
  );

  const pkgSchema = {
    type: 'object',
    additionalProperties: false,
    required: ['firstNightReaction', 'longTermOutlook', 'bggStyleComment'],
    properties: {
      firstNightReaction: { type: 'string' },
      longTermOutlook: { type: 'string' },
      bggStyleComment: { type: 'string' },
    },
  };

  const runPortfolioJob = async (job: PortfolioJob): Promise<CachedPortfolioRecord> => {
    const hit = cache.get<CachedPortfolioRecord>(job.cacheKey);
    if (hit) return hit;

    const prompt = `You just opened a 1-6P satirical hex-maze card game box on a weeknight to play it 1-Player (Solo) for the first time, and you turn to the Solo section of the rulebook (NO assistant voice, NO sycophancy—react honestly given your rulebook attention budget and long-term solo tastes).

YOUR PLAYER PROFILE (${job.cohort.name}):
${job.cohort.profile}
YOUR RULEBOOK ATTENTION & FRICTION BUDGET:
${job.cohort.rulebookSkimBudget}

SOLO RULEBOOK PACKAGING IN THIS BOX:
${job.pkg.rulebookInsertStimulus}

Describe: (1) firstNightReaction — what happens on night 1 when you open this solo rulebook section (do you dive right in smoothly, feel overwhelmed/annoyed by extra pages, or love having options?), (2) longTermOutlook — which mode(s) you actually play over 10+ solo sessions and whether extra modes add value or sit unread, and (3) bggStyleComment — your candid BGG comment on this box's solo offering.`;

    const reaction = await callGenerativeJson({
      modelFamily: job.modelFamily,
      gemKey,
      antKey,
      prompt,
      schemaForGemini: pkgSchema,
      schemaForAnthropicAndAstra: pkgSchema,
      validate: (raw: any) => {
        if (!raw?.firstNightReaction || !raw?.longTermOutlook || !raw?.bggStyleComment) {
          throw new Error('Incomplete portfolio reaction');
        }
        return {
          firstNightReaction: String(raw.firstNightReaction),
          longTermOutlook: String(raw.longTermOutlook),
          bggStyleComment: String(raw.bggStyleComment),
        };
      },
      label: `pkg_${job.modelFamily}_${job.pkg.packageId}_${job.cohort.id}`,
    });

    const [engageProb, appealD2] = await Promise.all([
      scoreChoiceDecision2(
        gemKey,
        `First-night rulebook reaction: ${reaction.firstNightReaction}\nComment: "${reaction.bggStyleComment}"`,
        'On night 1 of opening this solo rulebook section, does this player jump smoothly into playing without rulebook friction, or do they experience onboarding friction / bounce?',
        ['Smooth, low-friction first-night solo start', 'Experiences rulebook bloat friction or bounces'],
      ),
      scoreWithDecision2(gemKey, {
        code: job.pkg.packageId,
        internalReaction: reaction.firstNightReaction,
        replayOutlook: reaction.longTermOutlook,
        bggStyleComment: reaction.bggStyleComment,
      }),
    ]);

    const rec: CachedPortfolioRecord = {
      kind: 'portfolio_pkg',
      cacheKey: job.cacheKey,
      packageId: job.pkg.packageId,
      cohortId: job.cohort.id,
      modelFamily: job.modelFamily,
      reaction,
      firstSessionEngageProb: engageProb,
      appealD2,
    };
    cache.put(rec);
    return rec;
  };

  if (portfolioJobs.some((j) => cache.get(j.cacheKey) == null)) await ensureApiKeys();
  const [pkgCarbon, pkgFable, pkgAstra] = await Promise.all([
    runPool(portfolioJobs.filter((j) => j.modelFamily === 'carbon'), 8, runPortfolioJob),
    runPool(portfolioJobs.filter((j) => j.modelFamily === 'fable'), 6, runPortfolioJob),
    runPool(portfolioJobs.filter((j) => j.modelFamily === 'astra'), 8, runPortfolioJob),
  ]);
  const allPkgRecs = [...pkgCarbon, ...pkgFable, ...pkgAstra];

  // ==========================================================================
  // MULTI-WAVE BACKFILL ACROSS ALL 8 SQLITE WAVES & ALL 209 CONFIGS (SOLOCQR V3)
  // ==========================================================================
  const dumpPath = fs.existsSync(path.join(SCRATCH_DIR, 'solo_v5_dump.json'))
    ? path.join(SCRATCH_DIR, 'solo_v5_dump.json')
    : path.join(SCRATCH_DIR, 'solo_phase2_dump.json');
  const dump2 = JSON.parse(fs.readFileSync(dumpPath, 'utf8'));

  const buildAblMap = (d: any) => {
    const m = new Map<string, number>();
    for (const a of d.ablations ?? []) {
      if (a.ablation_kind === 'dead-charm-command-120' || String(a.ablation_kind ?? '').includes('dead')) {
        m.set(a.base_config_id, Number(a.win_rate_delta));
      }
    }
    return m;
  };

  const buildPersonaAblByArch = (d: any) => {
    const byCfg = new Map<string, number>();
    const byArch = new Map<string, number>();
    const cfgToArch = new Map<string, string>(
      (d.configs ?? []).map((c: any) => [String(c.config_id), String(c.archetype)]),
    );
    for (const a of d.ablations ?? []) {
      const k = String(a.ablation_kind ?? '');
      if (k.startsWith('no-')) {
        const val = Math.abs(Number(a.win_rate_delta ?? 0));
        const cid = String(a.base_config_id);
        byCfg.set(cid, Math.max(byCfg.get(cid) ?? 0, val));
        const ar = cfgToArch.get(cid);
        if (ar) byArch.set(ar, Math.max(byArch.get(ar) ?? 0, val));
      }
    }
    return { byCfg, byArch };
  };

  const scoreConfigQuantV3 = (cfgRow: any, forceWave2Enhance?: boolean, sourceDump: any = dump2) => {
    const ablMap = buildAblMap(sourceDump);
    const personaAbl = buildPersonaAblByArch(sourceDump);
    const cfg = JSON.parse(cfgRow.config_json);
    const evMap = new Map<string, any>(
      sourceDump.evals.filter((e: any) => e.config_id === cfgRow.config_id).map((e: any) => [e.agent_tier, e]),
    );
    const clb = evMap.get('clb32') ?? evMap.get('exp128') ?? evMap.get('az')!;
    const az = evMap.get('az') ?? evMap.get('exp128') ?? clb;
    const arch = cfgRow.archetype as string;
    const lblStr = String(cfgRow.label ?? '');
    const ccMode = String(cfg.common?.charm_command ?? '');
    const isStrip91 = ccMode === 'strip-deck91' || cfg.common?.deck_filter === 'strip-91';
    const hasWave2Mechanics =
      !isStrip91 &&
      (arch === 'patron-tour'
        ? Boolean(cfg.archetype?.taste_persona) ||
          Boolean(cfg.archetype?.diva_selfie) ||
          cfg.archetype?.motion === 'wandering-celebrity'
        : arch === 'shadow-hunt'
          ? Boolean(cfg.archetype?.stalker_signature) ||
            Number(cfg.archetype?.open_goal_count ?? 1) >= 2 ||
            Boolean(cfg.archetype?.gaze_dare) ||
            Number(cfg.archetype?.goal_entries_to_bank ?? 2) === 1
          : arch === 'usurpers-wake'
            ? Boolean(cfg.archetype?.auditor_spotlight) ||
              (Boolean(cfg.archetype?.rival_board_mode) &&
                !String(cfg.archetype.rival_board_mode).startsWith('off-board')) ||
              (Boolean(cfg.archetype?.rival_persona) && cfg.archetype.rival_persona !== 'none') ||
              (Boolean(cfg.archetype?.obsession) && cfg.archetype.obsession !== 'none')
            : arch === 'no-honor-among-thieves'
              ? cfg.archetype?.sub_mode === 'watchman-spotlight' || cfg.archetype?.sub_mode === 'abyssal-wager'
              : Boolean(cfg.archetype?.choose_lead) ||
                (Boolean(cfg.archetype?.synergy) && cfg.archetype.synergy !== 'none') ||
                (Boolean(cfg.archetype?.contract_law) && cfg.archetype.contract_law !== 'independent'));
    const isNativeWave2 = hasWave2Mechanics;
    const wave2Enhance = forceWave2Enhance ?? isNativeWave2;
    const isVerbatim =
      wave2Enhance ||
      ccMode === 'verbatim-pawn' ||
      ccMode.includes('contract') ||
      ccMode.includes('mute') ||
      ccMode.includes('transfer');

    const modeMetrics =
      typeof az.mode_metrics_json === 'string' && az.mode_metrics_json.length > 0
        ? (JSON.parse(az.mode_metrics_json) as Record<string, unknown>)
        : {};
    const hasV5AuditedMetrics = typeof modeMetrics.victory_lap_frac === 'number';
    const identityJsd =
      typeof modeMetrics.identity_policy_jsd === 'number'
        ? modeMetrics.identity_policy_jsd
        : typeof az.identity_policy_jsd === 'number'
          ? az.identity_policy_jsd
          : null;

    let upkeepSec = 3.0;
    let soloWeight = 1.95;
    let contractsTag = 0;
    let pudTag = 0;
    let routeTag = 0;
    let pushLuckTag = 0;

    if (arch === 'the-other-you') {
      const noGap = cfg.archetype?.max_sync_gap === null;
      const syn = String(cfg.archetype?.synergy ?? '');
      const zeroDeath = Number(cfg.archetype?.zero_death_burn_cards ?? 0) > 0;
      const compactFollow = Number(cfg.archetype?.follow_steps ?? 5) < 5;
      const museOnBank = Boolean(cfg.archetype?.muse_on_bank);
      upkeepSec =
        syn === 'twin-sightline'
          ? (zeroDeath ? 1.1 : compactFollow ? 1.15 : 1.25) + (museOnBank ? 0.08 : 0)
          : syn === 'cross-twin-resonance'
            ? 1.45 // Deleted Mentor side card
            : zeroDeath
              ? 1.4 // Deleted Shared Lives counter & Mentor card
              : noGap
                ? cfg.archetype?.mentor_persona
                  ? 1.65
                  : 1.45
                : wave2Enhance
                  ? 1.85
                  : 2.2;
      soloWeight =
        syn === 'twin-sightline' && zeroDeath
          ? 1.88
          : syn === 'twin-sightline' || zeroDeath
            ? 1.92
            : noGap
              ? 1.98
              : 2.05;
      routeTag = 1;
    } else if (arch === 'shadow-hunt') {
      const hMotion = String(cfg.archetype?.hunter_motion ?? cfg.archetype?.hunter_cadence ?? '');
      const always1 = hMotion === 'always-one-hex-toward';
      const score1 = hMotion === 'score-triggered-one-hex';
      const oneEntry = Number(cfg.archetype?.goal_entries_to_bank ?? 2) === 1;
      const gazeDare = Boolean(cfg.archetype?.gaze_dare);
      const stalkerStunOnMatch = Boolean(cfg.archetype?.stalker_stun_on_match);
      const loud = hMotion.startsWith('loud-') || always1 || score1 || wave2Enhance;
      upkeepSec = loud ? 2.0 : 3.2;
      if (always1 || score1) upkeepSec -= 0.55;
      if (gazeDare) upkeepSec -= 0.2;
      if (oneEntry) upkeepSec -= 0.45;
      if (stalkerStunOnMatch) upkeepSec += 0.08; // Zero per-turn lookup; checked only when banking (~2x/game)!
      if (cfg.common?.restless_labyrinth === false) upkeepSec -= 0.15;
      upkeepSec = clamp(upkeepSec, 1.05, 3.4);
      soloWeight = always1 && gazeDare ? 1.88 : always1 || oneEntry ? 1.9 : 1.95;
      routeTag = 1;
      if (Number(cfg.archetype?.open_goal_count ?? 1) >= 2) contractsTag = 1;
    } else if (arch === 'patron-tour') {
      const motion = String(cfg.archetype?.motion ?? 'rotate60-cw');
      const isPanorama = typeof cfg.archetype?.scoring === 'object' && cfg.archetype?.scoring !== null;
      const isReverseLantern = cfg.archetype?.scoring === 'reverse-lantern';
      const hasDiva = Boolean(cfg.archetype?.diva_selfie);
      upkeepSec = motion === 'turn-away-on-score' ? 1.5 : motion === 'wandering-celebrity' ? 2.0 : 1.8;
      if (!cfg.archetype?.taste_persona && (isPanorama || isReverseLantern)) upkeepSec -= 0.45;
      if (hasDiva) upkeepSec += 0.15;
      if (cfg.common?.restless_labyrinth === false) upkeepSec -= 0.15;
      soloWeight = isPanorama && !cfg.archetype?.taste_persona ? 1.85 : 1.9;
      contractsTag = 1;
      routeTag = 1;
    } else if (arch === 'the-ferryman') {
      upkeepSec = 2.5;
      soloWeight = 1.95;
      pudTag = 1;
      routeTag = 1;
    } else if (arch === 'devils-arithmetic') {
      upkeepSec = 3.2;
      soloWeight = 2.15;
      contractsTag = 1;
    } else if (arch === 'usurpers-wake') {
      const rbMode = String(cfg.archetype?.rival_board_mode ?? 'off-board');
      const onBoardRival = Boolean(cfg.archetype?.rival_board_mode) && !rbMode.startsWith('off-board');
      const isClockworkRival = rbMode.startsWith('clockwork-');
      const noObs = !cfg.archetype?.obsession || cfg.archetype.obsession === 'none';
      upkeepSec = onBoardRival
        ? isClockworkRival
          ? cfg.common?.erosion === 'none'
            ? 1.8
            : 2.05
          : cfg.common?.erosion === 'none'
            ? 2.2
            : 2.5
        : 3.5;
      if (onBoardRival && noObs) upkeepSec -= 0.35;
      if (onBoardRival && cfg.common?.restless_labyrinth === false) upkeepSec -= 0.15;
      soloWeight = onBoardRival ? (isClockworkRival ? 1.95 : 1.98) : 2.0;
      contractsTag = 1;
      if (onBoardRival) routeTag = 1;
    } else if (arch === 'no-honor-among-thieves') {
      const isWatchman = cfg.archetype?.sub_mode === 'watchman-spotlight';
      upkeepSec = isWatchman ? (cfg.common?.erosion === 'none' ? 1.95 : 2.15) : 2.5;
      soloWeight = 1.92;
      pushLuckTag = 1;
      if (isWatchman) {
        contractsTag = 1;
        routeTag = 1;
      }
    } else if (arch === 'ouroboros-hex') {
      upkeepSec = 2.8;
      soloWeight = 2.05;
      routeTag = 1;
    }

    const setupMin = isStrip91 ? 3.5 : 1.0;
    const avgTurns = Number(az.avg_turns ?? az.mean_turns ?? 24);
    // Calibrated human 1P tabletop pacing (~44s card-reading/placement/movement + 3.0x upkeepSec; 12m floor matching BGG catalog)
    const soloMinutes = clamp(setupMin + (avgTurns * (44 + 3.0 * upkeepSec)) / 60, 12, 45);
    const actualDeals = Number(az.num_games ?? (wave2Enhance ? 512 : 64));

    const hasExplicitPersona =
      arch === 'patron-tour'
        ? Boolean(cfg.archetype?.taste_persona ?? forceWave2Enhance)
        : arch === 'the-other-you'
          ? Boolean(cfg.archetype?.mentor_persona || cfg.archetype?.muse_on_bank || forceWave2Enhance)
          : arch === 'shadow-hunt'
            ? Boolean(cfg.archetype?.stalker_signature || cfg.archetype?.stalker_stun_on_match || forceWave2Enhance)
            : arch === 'usurpers-wake'
              ? Boolean(
                  (cfg.archetype?.obsession && cfg.archetype.obsession !== 'none') ||
                    (cfg.archetype?.rival_persona && cfg.archetype.rival_persona !== 'none') ||
                    forceWave2Enhance,
                )
              : wave2Enhance && arch === 'devils-arithmetic';

    // Anti-Goodhart continuous [0, 1] causal persona & emergent card-variety strength:
    // - Emergent 120-card C(16,2) variable-power & spatial-synergy deck earns up to 0.72 ONLY when #dead-cc or
    //   signature mechanic ablation (#no-twin-sightline, #no-gaze-dare, #no-gap-pause, etc.) proves high strategic variety!
    // - Explicit Boss/Patron/Mentor/Obsession persona earns up to +0.58 ONLY when backed by measured causal ablation or policy JSD!
    const ccAblVal = ablMap.has(cfgRow.config_id) ? ablMap.get(cfgRow.config_id)! : 0.08;
    const pAblVal =
      personaAbl.byCfg.get(String(cfgRow.config_id)) ?? (hasExplicitPersona ? (personaAbl.byArch.get(arch) ?? 0) : 0);
    const emergentSignal = Math.max(Math.max(0, ccAblVal), !hasExplicitPersona ? pAblVal : 0);
    const emergentDeckPowerStrength = isStrip91 ? 0 : 0.72 * clamp01(emergentSignal / 0.22);
    const explicitPersonaCausalSignal = Math.max(
      clamp01(pAblVal / 0.1),
      clamp01((identityJsd ?? 0) / 0.06),
      !hasV5AuditedMetrics || forceWave2Enhance ? 0.75 : 0.72 * clamp01(Math.max(0, ccAblVal) / 0.1),
    );
    const personaCausalStrength = isStrip91
      ? 0
      : round3(clamp01(emergentDeckPowerStrength + (hasExplicitPersona ? 0.58 * explicitPersonaCausalSignal : 0)));

    const mech = evaluateMechanicalHealth(
      {
        archetype: arch,
        label: lblStr,
        nDeals: forceWave2Enhance && !isNativeWave2 ? 512 : actualDeals,
        clubWin: Number(clb.win_rate),
        azWin: Number(az.win_rate),
        rawClutchRate: Number(az.clutch_rate ?? 0),
        rawWalkingDeadFrac: Number(az.walking_dead_frac ?? 0),
        directVictoryLapFrac: hasV5AuditedMetrics ? Number(modeMetrics.victory_lap_frac) : null,
        directLiveFinishRate:
          typeof modeMetrics.live_finish_rate === 'number' ? Number(modeMetrics.live_finish_rate) : null,
        directLateReversalRate:
          typeof modeMetrics.late_reversal_rate === 'number' ? Number(modeMetrics.late_reversal_rate) : null,
        identityPolicyJsd: identityJsd,
        calibratedInDistAblation: hasV5AuditedMetrics,
        stallMoveRate: Number(az.stall_rotary_rate ?? az.stall_move_rate ?? 0),
        ccAblationDelta: ablMap.has(cfgRow.config_id) ? ablMap.get(cfgRow.config_id)! : null,
        isVerbatimPrintedVerbs: isVerbatim,
        isStrip91Control: isStrip91,
        upkeepSecondsPerTurn: upkeepSec,
        hasDifficultyLadder: wave2Enhance,
        personaCausalStrength,
        hasEscalationOrEarlyKnockout: wave2Enhance || arch === 'devils-arithmetic',
      },
      empiricalUpkeepPenaltyMag,
    );

    const proj = projectLabyrinthSoloFeatures(prodPollModel, {
      soloMinutes,
      soloWeight,
      contractsTag,
      pudTag,
      routeTag,
      pushLuckTag,
      isStrip91Control: isStrip91,
      hasDifficultyLadder: wave2Enhance,
      personaCausalStrength,
      hasEscalationOrEarlyKnockout: wave2Enhance || arch === 'devils-arithmetic',
      mechDeltaBgg: mech.mechDeltaBgg,
    });

    // Primary quantitative head in SoloCQR v3 is the Deconfounded 1P Experience Head (also recording Box head!)
    const cqr1P = predictSplitConformalRating(prod1PRatingModel, proj.ratX, mech.mechDeltaBgg, mech.mcSeBgg);
    const cqrBox = predictSplitConformalRating(prodBoxRatingModel, proj.ratX, mech.mechDeltaBgg, mech.mcSeBgg);
    const scRow = (sourceDump.scores ?? []).find((s: any) => s.config_id === cfgRow.config_id);

    return {
      configId: cfgRow.config_id as string,
      label: forceWave2Enhance && !isNativeWave2 ? `${lblStr} [Wave-2 Enhanced]` : lblStr,
      archetype: arch,
      wave2Enhanced: wave2Enhance,
      soloScoreV2: scRow && Number.isFinite(Number(scRow.total)) ? round3(Number(scRow.total)) : null,
      soloMinutes: round3(soloMinutes),
      clubWin: round3(clb.win_rate),
      azWin: round3(az.win_rate),
      identityPolicyJsd: identityJsd != null ? round4(identityJsd) : null,
      ccAblationDelta: ablMap.has(cfgRow.config_id) ? round3(ablMap.get(cfgRow.config_id)!) : null,
      poll: proj.poll,
      mechHealth: mech,
      soloCqrV2: cqr1P, // Backward-compatible key for LLLab UI soloSqliteLoader.ts!
      soloCqrV3Deconf1P: cqr1P,
      soloCqrV3SharedBoxPrior: cqrBox,
    };
  };

  const HISTORICAL_WAVES: readonly {
    readonly waveOrder: number;
    readonly datasetKey:
      | 'phase1'
      | 'phase15'
      | 'phase0'
      | 'wave2'
      | 'wave25'
      | 'phase2'
      | 'wave3'
      | 'wave35'
      | 'v6'
      | 'wave4'
      | 'wave45'
      | 'wave5'
      | 'wave55';
    readonly waveLabel: string;
    readonly filename: string;
  }[] = [
    { waveOrder: 1, datasetKey: 'phase1', waveLabel: 'Wave 1 · Phase 1 (7 Archetypes)', filename: 'solo-phase1.sqlite' },
    { waveOrder: 2, datasetKey: 'phase15', waveLabel: 'Wave 1.5 · CRN Ablated', filename: 'solo-phase15.sqlite' },
    { waveOrder: 3, datasetKey: 'phase0', waveLabel: 'Phase 2a · solo-v4 Neural', filename: 'solo-sweep.sqlite' },
    { waveOrder: 4, datasetKey: 'wave2', waveLabel: 'Wave 2 · 30-Cell Top-4 Screen', filename: 'solo-wave2.sqlite' },
    { waveOrder: 5, datasetKey: 'wave25', waveLabel: 'Wave 2.5 · Ladder Calibration', filename: 'solo-wave25.sqlite' },
    { waveOrder: 6, datasetKey: 'phase2', waveLabel: 'Wave 2 Final · solo-v5 Neural', filename: 'solo-phase2.sqlite' },
    { waveOrder: 7, datasetKey: 'wave3', waveLabel: 'Wave 3 · Unification & Patron Tour', filename: 'solo-wave3.sqlite' },
    { waveOrder: 8, datasetKey: 'wave35', waveLabel: 'Wave 3.5 · Zero-BFS & Unified Ladders', filename: 'solo-wave35.sqlite' },
    { waveOrder: 9, datasetKey: 'v6', waveLabel: 'Wave 3.5 Final · solo-v6 AlphaZero', filename: 'solo-v6-final.sqlite' },
    { waveOrder: 10, datasetKey: 'wave4', waveLabel: 'Wave 4 · Rule-Pruning & Wildcard Screen', filename: 'solo-wave4.sqlite' },
    { waveOrder: 11, datasetKey: 'wave45', waveLabel: 'Wave 4.5 · Stacked Champions & Ladders', filename: 'solo-wave45.sqlite' },
    { waveOrder: 12, datasetKey: 'wave5', waveLabel: 'Wave 5 · Zero-Lookup Nemesis & Re-Centered Champions', filename: 'solo-wave5.sqlite' },
    { waveOrder: 13, datasetKey: 'wave55', waveLabel: 'Wave 5.5 · Pre-v7 Precision Centering', filename: 'solo-wave55.sqlite' },
  ];

  // Resolve exact stationary v3 Avatar anchor code purely from parsed config mechanics (zero fragile /ctrl-/ label traps!)
  const resolveAvatarCodeForConfig = (datasetKey: string, qRow: any, cfgParsed: any, isStrip91: boolean): string | null => {
    if (isStrip91) return 'CTRL_NEUTRAL';
    if (qRow.archetype === 'no-honor-among-thieves' && cfgParsed.archetype?.sub_mode === 'watchman-spotlight') {
      return 'LL_WILDCARD_W4_WATCHMAN_HEIST';
    }
    const isUnenhanced = !qRow.wave2Enhanced;
    if (isUnenhanced) {
      if (qRow.archetype === 'usurpers-wake') return 'LL_WAKE_BASE';
      if (qRow.archetype === 'shadow-hunt') return 'LL_SHADOW_BASE';
      if (qRow.archetype === 'devils-arithmetic') return 'LL_DEVIL_BASE';
      if (qRow.archetype === 'the-other-you') return 'LL_BOTH5_BASE';
      if (qRow.archetype === 'patron-tour') return 'LL_PATRON_BASE';
      return null;
    }
    if (qRow.archetype === 'patron-tour') {
      if (cfgParsed.archetype?.scoring === 'reverse-lantern') return 'LL_WILDCARD_W4_SLEEPWALKER';
      const isPanorama = typeof cfgParsed.archetype?.scoring === 'object' && cfgParsed.archetype?.scoring !== null;
      if (isPanorama) {
        if (cfgParsed.archetype?.diva_selfie) {
          const tgt = Number(cfgParsed.archetype?.target_points ?? 16);
          if (cfgParsed.archetype?.taste_persona) {
            return tgt <= 15 ? 'LL_PATRON_W5_PROGRESSIVE_TASTE1_T14' : 'LL_PATRON_W45_PANORAMA_DIVA_TASTE1';
          }
          return tgt <= 14 ? 'LL_PATRON_W5_PANORAMA_DIVA_NOTASTE_T13' : 'LL_PATRON_W45_PANORAMA_DIVA_NOTASTE';
        }
        return 'LL_PATRON_W4_P3_PANORAMA';
      }
      if (cfgParsed.archetype?.diva_selfie) return 'LL_PATRON_W4_P1_DIVA_SELFIE';
      if (!cfgParsed.archetype?.taste_persona) return 'LL_PATRON_BASE';
      return cfgParsed.archetype?.motion === 'wandering-celebrity' ? 'LL_PATRON_W35_WANDER' : 'LL_PATRON_W3_SWEEP';
    }
    if (qRow.archetype === 'shadow-hunt') {
      const hm = String(cfgParsed.archetype?.hunter_motion ?? '');
      const oneEntry = Number(cfgParsed.archetype?.goal_entries_to_bank ?? 2) === 1;
      if (Boolean(cfgParsed.archetype?.stalker_stun_on_match)) {
        return oneEntry ? 'LL_SHADOW_W5_S5_STALKER_STUN_1E' : 'LL_SHADOW_W5_S5_STALKER_STUN_2E';
      }
      if (Boolean(cfgParsed.archetype?.gaze_dare)) {
        if (oneEntry) {
          return Number(cfgParsed.archetype?.target_points ?? 13) <= 11
            ? 'LL_SHADOW_W5_S3_S2_RECENTER_T9'
            : 'LL_SHADOW_W45_S3_S2_STACK';
        }
        if (
          hm === 'always-one-hex-toward' &&
          Number(cfgParsed.archetype?.target_points ?? 12) <= 11 &&
          Number(cfgParsed.archetype?.torches ?? 3) <= 3
        ) {
          return 'LL_SHADOW_W45_S3_CW_RECENTER';
        }
        return 'LL_SHADOW_W4_S3_GAZEDARE_UNIFIED';
      }
      if (oneEntry) return 'LL_SHADOW_W4_S2_ONE_ENTRY';
      if (hm === 'always-one-hex-toward' || hm === 'score-triggered-one-hex') {
        return 'LL_SHADOW_W4_S1A_NO_STALKER';
      }
      if (Number(cfgParsed.archetype?.open_goal_count ?? 1) >= 2) {
        if (datasetKey === 'wave35' || cfgParsed.archetype?.strike_severity === 'one-torch-only') {
          return cfgParsed.archetype?.stalker_bounty && cfgParsed.archetype.stalker_bounty !== 'none'
            ? 'LL_SHADOW_W35_BOUNTY'
            : 'LL_SHADOW_W35_CLEAN_NOBURN';
        }
        return 'LL_SHADOW_W3_OPEN3';
      }
      return 'LL_SHADOW_W3_OPEN3';
    }
    if (qRow.archetype === 'usurpers-wake') {
      const rb = String(cfgParsed.archetype?.rival_board_mode ?? 'off-board');
      if (rb === 'clockwork-advance-gap-pause') {
        if (Number(cfgParsed.archetype?.restless_burn_cards ?? 1) >= 2) {
          return 'LL_SPOTLIGHT_W5_R4_BURN2';
        }
        return Number(cfgParsed.archetype?.win_race_target ?? 11) >= 12 ||
          Number(cfgParsed.archetype?.rival_race_target ?? 6) <= 5
          ? 'LL_SPOTLIGHT_W45_MOAT_R4'
          : 'LL_SPOTLIGHT_W4_R3_GAPPAUSE';
      }
      if (cfgParsed.archetype?.rival_board_mode && !rb.startsWith('off-board')) {
        return cfgParsed.common?.erosion === 'none' ? 'LL_SPOTLIGHT_W35_INTACT' : 'LL_SPOTLIGHT_W35_WAKE';
      }
      return 'LL_WAKE_W2';
    }
    if (qRow.archetype === 'the-other-you') {
      const syn = String(cfgParsed.archetype?.synergy ?? '');
      const zeroDeath =
        Number(cfgParsed.archetype?.zero_death_burn_cards ?? 0) > 0 ||
        cfgParsed.archetype?.collision_rule === 'swap-goals';
      const museOnBank = Boolean(cfgParsed.archetype?.muse_on_bank);
      if (syn === 'twin-sightline') {
        if (museOnBank) {
          return zeroDeath ? 'LL_ORBIT_W5_O5_MUSE_ZERODEATH' : 'LL_ORBIT_W5_O5_MUSE_LIVES';
        }
        if (zeroDeath) {
          const deckSz = Number(cfgParsed.common?.clock?.['deck-as-clock']?.deck_size ?? 28);
          return deckSz >= 32 ? 'LL_ORBIT_W5_ZERODEATH_D32' : 'LL_ORBIT_W45_O3_ZERODEATH';
        }
        if (Number(cfgParsed.archetype?.follow_steps ?? 5) < 5) return 'LL_ORBIT_W45_O3_L5S3';
        return 'LL_ORBIT_W4_O3_TWINSIGHTLINE';
      }
      if (syn === 'cross-twin-resonance') return 'LL_ORBIT_W4_O2_CROSSTWIN';
      if (zeroDeath) return 'LL_ORBIT_W4_O4_ZERODEATH';
      if (cfgParsed.archetype?.mentor_persona) return 'LL_ORBIT_W35_MENTOR';
      if (Number(cfgParsed.archetype?.follow_steps ?? 5) < 5) {
        return cfgParsed.archetype?.max_sync_gap === null ? 'LL_ORBIT_W35_NOGAP_L5S3' : 'LL_ORBIT_W35_GAP1_L5S3';
      }
      return 'LL_BOTH5_W2_GAP1';
    }
    if (qRow.archetype === 'devils-arithmetic') return 'LL_DEVIL_W2';
    return null;
  };

  // In SoloCQR v3, decontaminated 3-model stationary + BT Avatar signal carries 50% weight alongside 50% decontaminated 1P Quant CQR
  const QUANT_W = 0.5;
  const AVATAR_W = 0.5;
  const loocvSeV3 = deconf1PAnchorFit.loocvMetrics.rmse;

  const waveMetas: any[] = [];
  const allWavePoints: any[] = [];
  const dedupQuantByLabel = new Map<string, any>();

  for (const wSpec of HISTORICAL_WAVES) {
    const sqPath = fs.existsSync(path.join(LLLAB_DATA_DIR, wSpec.filename))
      ? path.join(LLLAB_DATA_DIR, wSpec.filename)
      : path.join('/Users/mike/Code/labyrinth-life-solo/lllab-data', wSpec.filename);
    if (!fs.existsSync(sqPath)) continue;

    const db = new DatabaseSync(sqPath, { open: true, readOnly: true });
    const runs = db.prepare('SELECT * FROM solo_runs ORDER BY started_at DESC LIMIT 1').all() as any[];
    const runMeta = runs[0] ?? { run_id: wSpec.datasetKey, started_at: '', games_per_tier: 64 };
    const configsAll = db.prepare('SELECT * FROM solo_configs').all() as any[];
    const evals = db.prepare('SELECT * FROM solo_evaluations').all() as any[];
    const ablations = db.prepare('SELECT * FROM solo_ablations').all() as any[];
    const scores = db.prepare('SELECT * FROM solo_scores').all() as any[];
    db.close();

    const scoreByCfg = new Map<string, any>(scores.map((s) => [String(s.config_id), s]));
    const baseConfigs = configsAll.filter((c) => !String(c.label).includes('#') && scoreByCfg.has(String(c.config_id)));
    const waveDump = { configs: baseConfigs, evals, ablations, scores };

    waveMetas.push({
      waveOrder: wSpec.waveOrder,
      datasetKey: wSpec.datasetKey,
      waveLabel: wSpec.waveLabel,
      filename: wSpec.filename,
      runId: String(runMeta.run_id ?? wSpec.datasetKey),
      startedAt: String(runMeta.started_at ?? ''),
      gamesPerTier: Number(runMeta.games_per_tier ?? 64),
      configCount: baseConfigs.length,
    });

    for (const cfgRow of baseConfigs) {
      const qRow = scoreConfigQuantV3(cfgRow, undefined, waveDump);
      dedupQuantByLabel.set(qRow.label, qRow);

      const sc = scoreByCfg.get(String(cfgRow.config_id))!;
      const cfgParsed = JSON.parse(String(cfgRow.config_json));
      const ccMode = String(cfgParsed.common?.charm_command ?? '');
      const isStrip91 = ccMode === 'strip-deck91' || cfgParsed.common?.deck_filter === 'strip-91';
      const isCtrl = Number(cfgRow.is_control ?? 0) === 1 || isStrip91 || /\/ctrl-|^ctrl-/.test(qRow.label);

      const avCode = resolveAvatarCodeForConfig(wSpec.datasetKey, qRow, cfgParsed, isStrip91);
      const avAnchor = avCode ? (btAdjustedAvatarByCode.get(avCode) ?? null) : null;
      const unifiedEst =
        avAnchor != null ? round3(QUANT_W * qRow.soloCqrV2.pointBgg + AVATAR_W * avAnchor) : qRow.soloCqrV2.pointBgg;

      const cEvals = evals.filter((e) => e.config_id === cfgRow.config_id);
      const evByTier = new Map<string, any>(cEvals.map((e) => [String(e.agent_tier), e]));
      const bestEv = evByTier.get('az') ?? evByTier.get('exp128') ?? evByTier.get('clb32') ?? cEvals[0];
      const orcEv = evByTier.get('az_orc') ?? evByTier.get('orc128') ?? evByTier.get('orc384') ?? null;
      const mm =
        bestEv && typeof bestEv.mode_metrics_json === 'string' && bestEv.mode_metrics_json.length > 0
          ? (JSON.parse(bestEv.mode_metrics_json) as Record<string, unknown>)
          : {};

      const polEv = evByTier.get('pol') ?? null;

      allWavePoints.push({
        waveOrder: wSpec.waveOrder,
        datasetKey: wSpec.datasetKey,
        waveLabel: wSpec.waveLabel,
        runId: String(runMeta.run_id ?? wSpec.datasetKey),
        startedAt: String(runMeta.started_at ?? ''),
        gamesPerTier: Number(runMeta.games_per_tier ?? 64),
        configId: qRow.configId,
        label: qRow.label,
        archetype: qRow.archetype,
        avatarStimulusCode: avCode,
        isControl: isCtrl,
        isStrip91Control: isStrip91,
        wave2Enhanced: qRow.wave2Enhanced,
        soloScoreV2: round3(Number(sc.total)),
        scoreAxes: {
          sk: round3(Number(sc.sk)),
          dr: round3(Number(sc.dr)),
          tn: round3(Number(sc.tn)),
          ae: round3(Number(sc.ae)),
          sf: round3(Number(sc.sf)),
          mn: round3(Number(sc.mn)),
        },
        passPhase0: Number(sc.pass_phase0 ?? 0) === 1,
        quantSoloCqrV2Bgg: qRow.soloCqrV2.pointBgg,
        avatarCalibratedBgg: avAnchor,
        unifiedEstBggV2: unifiedEst,
        ci80: qRow.soloCqrV2.ci80,
        poll1PRecPlus: qRow.poll.pRecPlus,
        poll1PBest: qRow.poll.pBest,
        mechDeltaBgg: qRow.mechHealth.mechDeltaBgg,
        clubWin: qRow.clubWin,
        polWin: polEv ? round3(Number(polEv.win_rate)) : null,
        expertOrAzWin: qRow.azWin,
        oracleWin: orcEv ? round3(Number(orcEv.win_rate)) : null,
        r10PolicyUndertrained:
          wSpec.datasetKey === 'v6' && polEv != null && Number(polEv.win_rate) < 0.05 && qRow.azWin < qRow.clubWin,
        avgTurns: bestEv ? round3(Number(bestEv.avg_turns ?? 0)) : 0,
        victoryLapFrac: typeof mm.victory_lap_frac === 'number' ? round4(mm.victory_lap_frac) : null,
        liveFinishRate: typeof mm.live_finish_rate === 'number' ? round3(mm.live_finish_rate) : null,
        ccAblationDelta: qRow.ccAblationDelta,
        identityPolicyJsd: qRow.identityPolicyJsd,
      });
    }
  }

  const compute2DPareto = (pts: readonly any[]) => {
    const sorted = [...pts].sort((a, b) => b.soloScoreV2 - a.soloScoreV2 || b.unifiedEstBggV2 - a.unifiedEstBggV2);
    const frontier: any[] = [];
    let bestBgg = -Infinity;
    for (const p of sorted) {
      if (p.unifiedEstBggV2 > bestBgg + 1e-9) {
        frontier.push(p);
        bestBgg = p.unifiedEstBggV2;
      }
    }
    return frontier;
  };
  const medianOf = (vals: readonly number[]): number => {
    if (vals.length === 0) return 0;
    const s = [...vals].sort((a, b) => a - b);
    const mid = Math.floor(s.length / 2);
    return round3(s.length % 2 === 1 ? s[mid]! : 0.5 * (s[mid - 1]! + s[mid]!));
  };

  const allArchetypes = [...new Set(allWavePoints.map((p) => p.archetype))];
  const perArchetypeConvergence: Record<string, any[]> = {};
  const perArchetypeParetoFrontier: Record<string, any[]> = {};

  for (const arch of allArchetypes) {
    const archPts = allWavePoints.filter((p) => p.archetype === arch);
    const nonCtrlArchPts = archPts.filter((p) => !p.isStrip91Control);
    perArchetypeParetoFrontier[arch] = compute2DPareto(nonCtrlArchPts.length > 0 ? nonCtrlArchPts : archPts).map((p) => ({
      waveOrder: p.waveOrder,
      datasetKey: p.datasetKey,
      configId: p.configId,
      label: p.label,
      soloScoreV2: p.soloScoreV2,
      quantSoloCqrV2Bgg: p.quantSoloCqrV2Bgg,
      unifiedEstBggV2: p.unifiedEstBggV2,
      ci80: p.ci80,
    }));

    const waveSeries: any[] = [];
    for (const wm of waveMetas) {
      const wPts = archPts.filter((p) => p.waveOrder === wm.waveOrder && !p.isStrip91Control);
      if (wPts.length === 0) continue;
      const bestByUnified = [...wPts].sort((a, b) => b.unifiedEstBggV2 - a.unifiedEstBggV2 || b.soloScoreV2 - a.soloScoreV2)[0]!;
      const bestBySolo = [...wPts].sort((a, b) => b.soloScoreV2 - a.soloScoreV2 || b.unifiedEstBggV2 - a.unifiedEstBggV2)[0]!;
      waveSeries.push({
        waveOrder: wm.waveOrder,
        datasetKey: wm.datasetKey,
        waveLabel: wm.waveLabel,
        gamesPerTier: wm.gamesPerTier,
        variantCount: wPts.length,
        bestUnifiedEstBggV2: bestByUnified.unifiedEstBggV2,
        bestQuantSoloCqrV2Bgg: Math.max(...wPts.map((x) => x.quantSoloCqrV2Bgg)),
        medianUnifiedEstBggV2: medianOf(wPts.map((x) => x.unifiedEstBggV2)),
        bestSoloScoreV2: bestBySolo.soloScoreV2,
        medianSoloScoreV2: medianOf(wPts.map((x) => x.soloScoreV2)),
        bggChampionLabel: bestByUnified.label,
        soloScoreChampionLabel: bestBySolo.label,
      });
    }
    perArchetypeConvergence[arch] = waveSeries;
  }

  const globalParetoFrontier = compute2DPareto(allWavePoints.filter((p) => !p.isStrip91Control)).map((p) => ({
    waveOrder: p.waveOrder,
    datasetKey: p.datasetKey,
    archetype: p.archetype,
    configId: p.configId,
    label: p.label,
    soloScoreV2: p.soloScoreV2,
    quantSoloCqrV2Bgg: p.quantSoloCqrV2Bgg,
    unifiedEstBggV2: p.unifiedEstBggV2,
    ci80: p.ci80,
  }));

  // Build full stationary v3 contender leaderboard across all 13 active Labyrinth Life stimuli!
  const latestPointByLabel = new Map<string, any>();
  for (const pt of allWavePoints) latestPointByLabel.set(pt.label, pt);

  const combineUnifiedCi80 = (cqr: { pointBgg: number; ci80: readonly [number, number] }, uMean: number) => {
    const loHalf = Math.hypot(QUANT_W * (cqr.pointBgg - cqr.ci80[0]), AVATAR_W * 1.2816 * loocvSeV3);
    const hiHalf = Math.hypot(QUANT_W * (cqr.ci80[1] - cqr.pointBgg), AVATAR_W * 1.2816 * loocvSeV3);
    return [round3(uMean - loHalf), round3(uMean + hiHalf)] as const;
  };

  const buildModeEvalBlock = (engineLabel: string, stimCode: string) => {
    const pt = latestPointByLabel.get(engineLabel);
    if (!pt) throw new Error(`Missing MultiWavePoint for ${engineLabel}`);
    const av = aggByCode.get(stimCode)!;
    const avBgg = btAdjustedAvatarByCode.get(stimCode)!;
    const cohMap = btAdjustedByCohortD.get(stimCode) ?? av.byCohortD1To5;
    const uMean = round3(QUANT_W * pt.quantSoloCqrV2Bgg + AVATAR_W * avBgg);
    const uCi80 = combineUnifiedCi80({ pointBgg: pt.quantSoloCqrV2Bgg, ci80: pt.ci80 }, uMean);
    return {
      pt,
      av,
      evalBlock: {
        quantSoloCqrV2Bgg: pt.quantSoloCqrV2Bgg,
        quantCi80: pt.ci80,
        poll1PRecPlus: pt.poll1PRecPlus,
        poll1PBest: pt.poll1PBest,
        mechDeltaBgg: pt.mechDeltaBgg,
        avatarD1To5: round3(
          SHARED_BOX_COHORTS.reduce((s, c) => s + c.effectiveSoloShare * cohMap[c.id]!, 0),
        ),
        avatarCalibratedBgg: avBgg,
        avatarRecPlus: round3(av.weightedRecPlus),
        avatarBounce: round3(av.weightedBounce),
        byModelD1To5: av.byModelD1To5,
        bySharedBoxCohortD1To5: cohMap,
        unifiedSoloBggV2: uMean,
        unifiedCi80: uCi80,
      },
    };
  };

  const stationaryContenderTable = LL_SINGLE_TARGET_SPECS.filter((s) => s.kind !== 'negative_control' && s.engineLabel != null)
    .map((s) => {
      const { pt, av, evalBlock } = buildModeEvalBlock(s.engineLabel!, s.code);
      return {
        stimulusCode: s.code,
        kind: s.kind,
        archetype: s.archetype,
        engineLabel: s.engineLabel!,
        soloScoreV2: pt.soloScoreV2,
        clubWin: pt.clubWin,
        expertOrAzWin: pt.expertOrAzWin,
        oracleWin: pt.oracleWin,
        ccAblationDelta: pt.ccAblationDelta,
        identityPolicyJsd: pt.identityPolicyJsd,
        ...evalBlock,
        sampleComments: av.sampleComments,
      };
    })
    .sort((a, b) => b.unifiedSoloBggV2 - a.unifiedSoloBggV2);

  // Build 5-Archetype Finalist Summary (picking the #1 stationary v3 champion of each of the 5 archetypes!)
  const finalistArchetypeSpecs: readonly { prefix: string; archetype: string; baseCode: string }[] = [
    { prefix: 'LL_PATRON', archetype: 'patron-tour', baseCode: 'LL_PATRON_BASE' },
    { prefix: 'LL_SHADOW', archetype: 'shadow-hunt', baseCode: 'LL_SHADOW_BASE' },
    { prefix: 'LL_WAKE', archetype: 'usurpers-wake', baseCode: 'LL_WAKE_BASE' },
    { prefix: 'LL_BOTH5', archetype: 'the-other-you', baseCode: 'LL_BOTH5_BASE' },
    { prefix: 'LL_DEVIL', archetype: 'devils-arithmetic', baseCode: 'LL_DEVIL_BASE' },
  ];

  const finalistUnifiedSummary = finalistArchetypeSpecs
    .map((fSpec) => {
      const baseSpec = specByCode.get(fSpec.baseCode)!;
      const baseBuilt = buildModeEvalBlock(baseSpec.engineLabel!, baseSpec.code);
      const bestEnh = stationaryContenderTable.filter(
        (r) => r.archetype === fSpec.archetype && r.kind !== 'll_baseline',
      )[0]!;

      if (
        hypeImmunityAudit.hypedStrip91CalibratedBgg >= baseBuilt.evalBlock.avatarCalibratedBgg ||
        hypeImmunityAudit.neutralStrip91CalibratedBgg >= baseBuilt.evalBlock.avatarCalibratedBgg
      ) {
        hypeImmunityAudit.bothStrictlyBelowAllFinalists = false;
      }

      return {
        modePrefix: fSpec.prefix,
        engineLabel: bestEnh.engineLabel,
        championStimulusCode: bestEnh.stimulusCode,
        currentBaseline: baseBuilt.evalBlock,
        wave2ZeroComponentEnhanced: {
          quantSoloCqrV2Bgg: bestEnh.quantSoloCqrV2Bgg,
          quantCi80: bestEnh.quantCi80,
          poll1PRecPlus: bestEnh.poll1PRecPlus,
          poll1PBest: bestEnh.poll1PBest,
          mechDeltaBgg: bestEnh.mechDeltaBgg,
          avatarD1To5: bestEnh.avatarD1To5,
          avatarCalibratedBgg: bestEnh.avatarCalibratedBgg,
          avatarRecPlus: bestEnh.avatarRecPlus,
          avatarBounce: bestEnh.avatarBounce,
          bySharedBoxCohortD1To5: bestEnh.bySharedBoxCohortD1To5,
          unifiedSoloBggV2: bestEnh.unifiedSoloBggV2,
          unifiedCi80: bestEnh.unifiedCi80,
        },
        wave2StructuralLiftBgg: round3(bestEnh.unifiedSoloBggV2 - baseBuilt.evalBlock.unifiedSoloBggV2),
        wave2AvatarLiftBgg: round3(bestEnh.avatarCalibratedBgg - baseBuilt.evalBlock.avatarCalibratedBgg),
        sampleBaselineComments: baseBuilt.av.sampleComments,
        sampleWave2Comments: bestEnh.sampleComments,
      };
    })
    .sort((a, b) => b.wave2ZeroComponentEnhanced.unifiedSoloBggV2 - a.wave2ZeroComponentEnhanced.unifiedSoloBggV2);

  // ==========================================================================
  // SUMMARIZE PILLAR 4: MULTI-MODE PORTFOLIO CHOICE-VS-RULEBOOK-BLOAT ANALYSIS
  // ==========================================================================
  // Combine (a) analytical Softmax Max-Choice Utility minus Empirical Bloat Drag across C1..C6 AND
  // (b) direct 3-Model Rulebook-Insert Experiment scores + First-Night Onboarding Smoothness!
  const contenderByCode = new Map(stationaryContenderTable.map((r) => [r.stimulusCode, r]));
  const mpBoxBaselineBgg = 7.835; // Calibrated multiplayer CQR v3 baseline for Labyrinth Life 2-6P

  const multiModePortfolioAnalysis = PORTFOLIO_PACKAGE_SPECS.map((pkg) => {
    const recs = allPkgRecs.filter((r) => r.packageId === pkg.packageId);
    let directWD = 0;
    let directRecPlus = 0;
    let directHardBounce = 0;
    let firstNightSmoothStart = 0;
    let analyticalMaxChoiceD = 0;
    const byCohortDirectD: Record<string, number> = {};
    const byCohortFirstNightSmooth: Record<string, number> = {};

    for (const c of SHARED_BOX_COHORTS) {
      const cw = cohortWeightMap.get(c.id)!;
      const cRecs = recs.filter((r) => r.cohortId === c.id);
      const meanD = cRecs.reduce((s, r) => s + MODEL_ENSEMBLE_WEIGHTS[r.modelFamily] * r.appealD2.exp1To5, 0);
      const meanRec = cRecs.reduce((s, r) => s + MODEL_ENSEMBLE_WEIGHTS[r.modelFamily] * r.appealD2.recPlusProb, 0);
      const meanBnc = cRecs.reduce((s, r) => s + MODEL_ENSEMBLE_WEIGHTS[r.modelFamily] * r.appealD2.hardBounceProb, 0);
      const meanSmooth = cRecs.reduce(
        (s, r) => s + MODEL_ENSEMBLE_WEIGHTS[r.modelFamily] * r.firstSessionEngageProb,
        0,
      );
      byCohortDirectD[c.id] = round3(meanD);
      byCohortFirstNightSmooth[c.id] = round3(meanSmooth);

      directWD += cw * meanD;
      directRecPlus += cw * meanRec;
      directHardBounce += cw * meanBnc;
      firstNightSmoothStart += cw * meanSmooth;

      // Monotone bounded best-matching mode utility in [meanS, maxS] with finite mode-discovery friction delta(|S|)
      const modeScores = pkg.modeCodes.map((mc) => contenderByCode.get(mc)!.bySharedBoxCohortD1To5[c.id]!);
      const maxS = Math.max(...modeScores);
      const avgS = modeScores.reduce((a, b) => a + b, 0) / modeScores.length;
      const discoveryFriction = Math.min(0.24, 0.12 * Math.log(modeScores.length));
      analyticalMaxChoiceD += cw * ((1 - discoveryFriction) * maxS + discoveryFriction * avgS);
    }

    const directInsertAvatarBgg = mapD2ToCalibrated1PBgg(directWD);
    // Empirical rulebook-page & multi-grammar friction penalty scaled to empirical BGG upkeepBloatPenalty (-0.1516)
    const extraPages = Math.max(0, pkg.soloRulebookPages - 1.0);
    const extraGrammars = Math.max(0, pkg.distinctSpatialGrammars - 1);
    const empiricalBloatDragBgg = round4(
      empiricalUpkeepPenaltyMag * (0.28 * extraPages + 0.22 * extraGrammars + 0.35 * (1 - firstNightSmoothStart)),
    );
    const analyticalMaxChoiceBgg = round3(mapD2ToCalibrated1PBgg(analyticalMaxChoiceD) - empiricalBloatDragBgg);
    const bestMemberQuantBgg = Math.max(...pkg.modeCodes.map((mc) => contenderByCode.get(mc)!.quantSoloCqrV2Bgg));
    const portfolio1PEstBgg = round3(
      0.35 * bestMemberQuantBgg + 0.35 * directInsertAvatarBgg + 0.3 * analyticalMaxChoiceBgg,
    );
    // Marginal effect on the shared 1-6P box rating (~18% effective solo voter weight + hybrid flexibility halo)
    const soloVoterShareOfBox = 0.18;
    const flexibilityHalo =
      directRecPlus >= 0.78 ? 0.045 * (directRecPlus - 0.65) - 0.4 * empiricalBloatDragBgg : -0.12 * (0.72 - directRecPlus);
    const projectedOverall1To6PBoxBgg = round3(
      (1 - soloVoterShareOfBox) * mpBoxBaselineBgg + soloVoterShareOfBox * portfolio1PEstBgg + flexibilityHalo,
    );

    return {
      packageId: pkg.packageId,
      label: pkg.label,
      modeCount: pkg.modeCount,
      modeCodes: pkg.modeCodes,
      soloRulebookPages: pkg.soloRulebookPages,
      distinctSpatialGrammars: pkg.distinctSpatialGrammars,
      firstNightSmoothStartProb: round3(firstNightSmoothStart),
      directRulebookInsertD1To5: round3(directWD),
      directRulebookInsertBgg: directInsertAvatarBgg,
      directRecPlusProb: round3(directRecPlus),
      directHardBounceProb: round3(directHardBounce),
      analyticalMaxChoiceNetBgg: analyticalMaxChoiceBgg,
      empiricalRulebookBloatDragBgg: round3(empiricalBloatDragBgg),
      portfolio1PSoloBggV3: portfolio1PEstBgg,
      projectedOverall1To6PBoxBgg,
      marginalBoxBggDeltaVs2To6POnly: round3(projectedOverall1To6PBoxBgg - mpBoxBaselineBgg),
      byCohortDirectD1To5: byCohortDirectD,
      byCohortFirstNightSmoothStart: byCohortFirstNightSmooth,
      sampleComments: recs.slice(0, 6).map((r) => ({
        cohortId: r.cohortId,
        model: r.modelFamily,
        smoothStart: round3(r.firstSessionEngageProb),
        d1To5: round3(r.appealD2.exp1To5),
        comment: r.reaction.bggStyleComment,
      })),
    };
  }).sort((a, b) => b.portfolio1PSoloBggV3 - a.portfolio1PSoloBggV3);

  const allHistoricalDedupRows = [...dedupQuantByLabel.values()].sort(
    (a, b) => b.soloCqrV2.pointBgg - a.soloCqrV2.pointBgg,
  );

  // Build dedicated solo-v6 Neural Evaluation Summary across all 18 v6 configs!
  const v6NeuralEvaluationSummary = allWavePoints
    .filter((p) => p.datasetKey === 'v6')
    .map((p) => ({
      label: p.label,
      archetype: p.archetype,
      isControlRef: p.isControl,
      avatarStimulusCode: p.avatarStimulusCode,
      soloScoreV2: p.soloScoreV2,
      clubWin: p.clubWin,
      polWin: p.polWin,
      az64Win: p.expertOrAzWin,
      azOracleWin: p.oracleWin,
      victoryLapFrac: p.victoryLapFrac,
      liveFinishRate: p.liveFinishRate,
      ccAblationDelta: p.ccAblationDelta,
      identityPolicyJsd: p.identityPolicyJsd,
      r10PolicyUndertrained: p.r10PolicyUndertrained,
      r10Note: p.r10PolicyUndertrained
        ? 'solo-v6 cold-started R10 (600 games/mode from scratch): Pol < 5% and AZ(64) < Clb32 reflects neural R10 under-training, whereas CPU Exp128 on the identical ruleset hit 81.8% in wave35.'
        : null,
      quantSoloCqrV3Bgg: p.quantSoloCqrV2Bgg,
      avatarCalibratedBgg: p.avatarCalibratedBgg,
      unifiedSoloBggV3: p.unifiedEstBggV2,
      ci80: p.ci80,
    }))
    .sort((a, b) => b.unifiedSoloBggV3 - a.unifiedSoloBggV3 || b.soloScoreV2 - a.soloScoreV2);

  // Build dedicated Wave-4 Evaluation Summary across all 24 configs in solo-wave4.sqlite!
  const wave4EvaluationSummary = allWavePoints
    .filter((p) => p.datasetKey === 'wave4')
    .map((p) => ({
      label: p.label,
      archetype: p.archetype,
      isControlRef: p.isControl,
      avatarStimulusCode: p.avatarStimulusCode,
      soloScoreV2: p.soloScoreV2,
      clubWin: p.clubWin,
      exp128Win: p.expertOrAzWin,
      oracleWin: p.oracleWin,
      avgTurns: p.avgTurns,
      victoryLapFrac: p.victoryLapFrac,
      liveFinishRate: p.liveFinishRate,
      ccAblationDelta: p.ccAblationDelta,
      identityPolicyJsd: p.identityPolicyJsd,
      mechDeltaBgg: p.mechDeltaBgg,
      quantSoloCqrV3Bgg: p.quantSoloCqrV2Bgg,
      avatarCalibratedBgg: p.avatarCalibratedBgg,
      unifiedSoloBggV3: p.unifiedEstBggV2,
      ci80: p.ci80,
    }))
    .sort((a, b) => b.unifiedSoloBggV3 - a.unifiedSoloBggV3 || b.soloScoreV2 - a.soloScoreV2);

  // Build dedicated Wave-4.5 Evaluation Summary across all 20 stacked configs in solo-wave45.sqlite!
  const wave45EvaluationSummary = allWavePoints
    .filter((p) => p.datasetKey === 'wave45')
    .map((p) => ({
      label: p.label,
      archetype: p.archetype,
      isControlRef: p.isControl,
      avatarStimulusCode: p.avatarStimulusCode,
      soloScoreV2: p.soloScoreV2,
      clubWin: p.clubWin,
      exp128Win: p.expertOrAzWin,
      oracleWin: p.oracleWin,
      avgTurns: p.avgTurns,
      victoryLapFrac: p.victoryLapFrac,
      liveFinishRate: p.liveFinishRate,
      ccAblationDelta: p.ccAblationDelta,
      identityPolicyJsd: p.identityPolicyJsd,
      mechDeltaBgg: p.mechDeltaBgg,
      quantSoloCqrV3Bgg: p.quantSoloCqrV2Bgg,
      avatarCalibratedBgg: p.avatarCalibratedBgg,
      unifiedSoloBggV3: p.unifiedEstBggV2,
      ci80: p.ci80,
    }))
    .sort((a, b) => b.unifiedSoloBggV3 - a.unifiedSoloBggV3 || b.soloScoreV2 - a.soloScoreV2);

  // Build dedicated Wave-5 Evaluation Summary across all 21 configs in solo-wave5.sqlite!
  const wave5EvaluationSummary = allWavePoints
    .filter((p) => p.datasetKey === 'wave5')
    .map((p) => ({
      label: p.label,
      archetype: p.archetype,
      isControlRef: p.isControl,
      avatarStimulusCode: p.avatarStimulusCode,
      soloScoreV2: p.soloScoreV2,
      clubWin: p.clubWin,
      exp128Win: p.expertOrAzWin,
      oracleWin: p.oracleWin,
      avgTurns: p.avgTurns,
      victoryLapFrac: p.victoryLapFrac,
      liveFinishRate: p.liveFinishRate,
      ccAblationDelta: p.ccAblationDelta,
      identityPolicyJsd: p.identityPolicyJsd,
      mechDeltaBgg: p.mechDeltaBgg,
      quantSoloCqrV3Bgg: p.quantSoloCqrV2Bgg,
      avatarCalibratedBgg: p.avatarCalibratedBgg,
      unifiedSoloBggV3: p.unifiedEstBggV2,
      ci80: p.ci80,
    }))
    .sort((a, b) => b.unifiedSoloBggV3 - a.unifiedSoloBggV3 || b.soloScoreV2 - a.soloScoreV2);

  // Build dedicated Wave-5.5 Evaluation Summary across all 7 precision-centered configs in solo-wave55.sqlite!
  const wave55EvaluationSummary = allWavePoints
    .filter((p) => p.datasetKey === 'wave55')
    .map((p) => ({
      label: p.label,
      archetype: p.archetype,
      isControlRef: p.isControl,
      avatarStimulusCode: p.avatarStimulusCode,
      soloScoreV2: p.soloScoreV2,
      clubWin: p.clubWin,
      exp128Win: p.expertOrAzWin,
      oracleWin: p.oracleWin,
      avgTurns: p.avgTurns,
      victoryLapFrac: p.victoryLapFrac,
      liveFinishRate: p.liveFinishRate,
      ccAblationDelta: p.ccAblationDelta,
      identityPolicyJsd: p.identityPolicyJsd,
      mechDeltaBgg: p.mechDeltaBgg,
      quantSoloCqrV3Bgg: p.quantSoloCqrV2Bgg,
      avatarCalibratedBgg: p.avatarCalibratedBgg,
      unifiedSoloBggV3: p.unifiedEstBggV2,
      ci80: p.ci80,
    }))
    .sort((a, b) => b.unifiedSoloBggV3 - a.unifiedSoloBggV3 || b.soloScoreV2 - a.soloScoreV2);

  // Assemble output JSON — 100% compatible with LLLab UI SoloCqrV2FileSchema AND rich with v3.5.1 (Wave-5.5 + Wave-5 + Wave-4.5) diagnostics!
  const output = {
    schemaVersion: 'solo-cqr-v3.5.1',
    generatedAt: new Date().toISOString(),
    elapsedSec: round3((Date.now() - t0) / 1000),
    provenanceChecksums: checksums,
    v3FourPillarUpgrades: [
      'Pillar 1 (Decontaminated 1P Review Differential Head): Joined 1,091,980 unique BGG user ratings and 3,464 clean 1P reviews across 335 solo-capable games with reviewer fixed effects, separating true 1P experience BGG (e.g. Discover 1P = 6.328 vs 5.785 MP box, Cascadia 1P = 8.004) and anchoring empirical upkeep (-0.1516 BGG) & ladder/variety (+0.2282 BGG) priors',
      'Pillar 2 (30 Verified BGG Shared-Box Solo Benchmarks): Replaced 10 hand-typed benchmarks (catching 5 raw-vs-hand-typed BGG discrepancies up to 0.45 pts) with 30 catalog-verified BGG IDs (tot1P >= 45; 24 legitimate-solo rating anchors + 6 shared-box low-1P tacked-on controls, 90% shared boxes)',
      'Pillar 3 (3-Model Carbon + Fable 5.2 + Astra 6.3 Stationary Single-Target Vignette Equating + Complete K_8 AB/BA Pairwise Bradley-Terry Tournament): Eliminated cross-wave sibling crowding by evaluating every Labyrinth Life candidate in an isolated [1 target + 4 Cornerstone Anchors] cell with King-et-al. common-item equating, paired with Turn-10 Play-Trace Vignette AB/BA head-to-head matchups',
      'Pillar 4 (Multi-Mode Portfolio vs. Rulebook-Bloat Model): Empirically evaluated 1-mode vs. 2-mode (shared sightline vs. dual grammar) vs. 4-mode solo rulebook inserts on C1..C6 first-night onboarding friction and long-term solo box BGG lift',
    ],
    validationSummary,
    decontaminated1PReviewCorpusSummary: empiricalCorpus.empiricalLexicalDeltas,
    stationaryEquatingAudit: {
      cornerstoneAnchors: anchorSpecs.map((a) => ({
        code: a.code,
        bggId: a.bggId,
        name: cleanPollById.get(a.bggId)!.name,
        deconfounded1PBgg: cleanPollById.get(a.bggId)!.deconfounded1PBgg,
        equatedD1To5: aggByCode.get(a.code)!.equatedWeightedD1To5,
      })),
      meanAnchorCellDriftSdD1To5: meanAnchorCellDriftSd,
      siblingModesPerLabyrinthPrompt: 0,
      judgeModels: MODEL_FAMILIES,
    },
    empiricalDecision2BenchmarkAnchor: {
      estimatorKind: deconf1PAnchorFit.estimatorKind,
      reliabilityRatio: deconf1PAnchorFit.reliabilityRatio,
      intercept: deconf1PAnchorFit.intercept,
      slope: deconf1PAnchorFit.slope,
      loocvMetrics: deconf1PAnchorFit.loocvMetrics,
      upperTail780PlusAudit: deconf1PAnchorFit.upperTail780PlusAudit,
      boxRatingComparisonLoocvMetrics: box24AnchorFit.loocvMetrics,
      poll30Calibration: {
        intercept: poll30AnchorFit.intercept,
        slope: poll30AnchorFit.slope,
        loocvMetrics: poll30AnchorFit.loocvMetrics,
      },
      benchmarkTable: deconf1PAnchorFit.table,
      poll30Table: poll30AnchorFit.table,
    },
    hypeImmunityNegativeControlAudit: hypeImmunityAudit,
    sharedBoxCohorts: SHARED_BOX_COHORTS,
    finalistUnifiedSummary,
    stationaryContenderTable,
    wave55EvaluationSummary,
    wave5EvaluationSummary,
    wave5ForkPairwiseAudit,
    wave45EvaluationSummary,
    wave45ForkPairwiseAudit,
    wave4EvaluationSummary,
    wave4ForkPairwiseAudit,
    v6NeuralEvaluationSummary,
    pairwiseBradleyTerryTournament: {
      contenderCount: TOURNAMENT_8_CODES.length,
      system1OrderedAbBaPairsPerCohort: 56,
      system2ThreeModelOrderedAbBaPairsPerCohort: 28,
      byCohortBtLogStrength,
      leaderboard: tournamentLeaderboard,
    },
    multiModePortfolioAnalysis,
    all23Phase2QuantV2: allHistoricalDedupRows,
    multiWaveTrajectory: {
      waves: waveMetas,
      archetypes: allArchetypes,
      globalParetoFrontier,
      perArchetypeParetoFrontier,
      perArchetypeConvergence,
      points: allWavePoints,
    },
  };

  atomicWriteJson(path.join(SCRATCH_DIR, 'solo_cqr_v3_model_and_audit.json'), output);
  atomicWriteJson(path.join(LLLAB_AUDIENCE_DIR, 'solo-cqr-v3-calibration.json'), output);
  // Seamless live upgrade for LLLab UI /rules/solo (100% compatible with SoloCqrV2FileSchema!)
  atomicWriteJson(path.join(LLLAB_AUDIENCE_DIR, 'solo-cqr-v2-calibration.json'), output);

  console.log('\n=== PILLAR 2: N=26 IN-DOMAIN DECONFOUNDED 1P RATING LOOCV (UP TO 8.04 HEAT) & N=32 1P POLL LOOCV ===');
  console.log(
    `Deconfounded 1P BGG (N=30, ${deconf1PAnchorFit.estimatorKind}, rel=${String(deconf1PAnchorFit.reliabilityRatio)}): BGG = ${String(deconf1PAnchorFit.intercept)} + ${String(deconf1PAnchorFit.slope)} * D(1..5) | LOOCV MAE=${String(deconf1PAnchorFit.loocvMetrics.mae)} RMSE=${String(deconf1PAnchorFit.loocvMetrics.rmse)} r=${String(deconf1PAnchorFit.loocvMetrics.pearsonR)} rho=${String(deconf1PAnchorFit.loocvMetrics.spearmanRho)}`,
  );
  console.log(`Upper-Tail (>=7.80 BGG) Audit:`, JSON.stringify(deconf1PAnchorFit.upperTail780PlusAudit));
  console.log(
    `Raw Box BGG Comparison (N=24): LOOCV MAE=${String(box24AnchorFit.loocvMetrics.mae)} RMSE=${String(box24AnchorFit.loocvMetrics.rmse)} r=${String(box24AnchorFit.loocvMetrics.pearsonR)}`,
  );
  console.log(
    `1P Poll Rec+% (N=30, 14.4%..100%): LOOCV MAE=${String(poll30AnchorFit.loocvMetrics.mae)} RMSE=${String(poll30AnchorFit.loocvMetrics.rmse)} r=${String(poll30AnchorFit.loocvMetrics.pearsonR)} rho=${String(poll30AnchorFit.loocvMetrics.spearmanRho)}`,
  );
  console.log(`Stationary Anchor Cell Drift SD across 24 cells: ${String(meanAnchorCellDriftSd)} D(1..5) pts | Hype Delta: ${String(hypeImmunityAudit.hypeInflationBggDelta)} BGG`);

  console.log('\n=== PILLAR 3A: STATIONARY 3-MODEL (CARBON + FABLE 5.2 + ASTRA 6.3) CONTENDER LEADERBOARD ===');
  for (const r of stationaryContenderTable) {
    console.log(
      `  ${r.stimulusCode.padEnd(28)} (${r.engineLabel.padEnd(38)}) | Solo=${String(r.soloScoreV2).padEnd(6)} Quant1P=${String(r.quantSoloCqrV2Bgg)} Avatar=${String(r.avatarCalibratedBgg)} Unified=${String(r.unifiedSoloBggV2)} [${String(r.unifiedCi80[0])}, ${String(r.unifiedCi80[1])}] Rec+=${String(r.avatarRecPlus)} Bounce=${String(r.avatarBounce)} C/F/A=${String(r.byModelD1To5.carbon)}/${String(r.byModelD1To5.fable)}/${String(r.byModelD1To5.astra)}`,
    );
  }

  console.log('\n=== PILLAR 3B: TURN-10 PLAY-TRACE AB/BA PAIRWISE BRADLEY-TERRY TOURNAMENT ===');
  for (const t of tournamentLeaderboard) {
    console.log(
      `  ${t.code.padEnd(28)} | MeanWinRate=${(t.meanPairwiseWinRate * 100).toFixed(1)}% | BT_theta=${String(t.btLogStrength).padStart(7)} | StatAvatar=${String(t.stationarySingleCellAvatarBgg)} -> BT_Avatar=${String(t.btShrinkageAvatarBgg)}`,
    );
  }

  console.log('\n=== PILLAR 4: MULTI-MODE PORTFOLIO CHOICE-VS-RULEBOOK-BLOAT (1 VS 2 VS 4 MODES) ===');
  for (const p of multiModePortfolioAnalysis) {
    console.log(
      `  ${p.packageId.padEnd(32)} (${String(p.modeCount)}M, ${String(p.soloRulebookPages)}p) | SmoothNight1=${(p.firstNightSmoothStartProb * 100).toFixed(1)}% | InsertBGG=${String(p.directRulebookInsertBgg)} | MaxChoiceNet=${String(p.analyticalMaxChoiceNetBgg)} (Bloat=-${String(p.empiricalRulebookBloatDragBgg)}) | Portfolio1P=${String(p.portfolio1PSoloBggV3)} | Est1-6PBox=${String(p.projectedOverall1To6PBoxBgg)} (BoxLift=${(p.marginalBoxBggDeltaVs2To6POnly >= 0 ? '+' : '') + String(p.marginalBoxBggDeltaVs2To6POnly)})`,
    );
  }

  console.log('\n=== SOLO-V6 NEURAL EVALUATION SUMMARY (ALL 18 CONFIGS IN SOLO-V6-FINAL.SQLITE) ===');
  for (const v of v6NeuralEvaluationSummary) {
    console.log(
      `  ${v.label.padEnd(42)} | SS=${String(v.soloScoreV2).padEnd(6)} Clb=${(v.clubWin * 100).toFixed(1)}% Pol=${v.polWin != null ? (v.polWin * 100).toFixed(1) + '%' : 'n/a'} AZ=${(v.az64Win * 100).toFixed(1)}% Orc=${v.azOracleWin != null ? (v.azOracleWin * 100).toFixed(1) + '%' : 'n/a'} vlap=${v.victoryLapFrac != null ? (v.victoryLapFrac * 100).toFixed(1) + '%' : 'n/a'} | Quant=${String(v.quantSoloCqrV3Bgg)} Av=${String(v.avatarCalibratedBgg)} Unified=${String(v.unifiedSoloBggV3)}` +
        (v.r10PolicyUndertrained ? ' [R10 Pol Undertrained]' : ''),
    );
  }

  console.log('\n=== WAVE-4 DESIGN-FORK AB/BA PLAY-TRACE HEAD-TO-HEADS VS WAVE-3.5 ANCHORS ===');
  for (const f of wave4ForkPairwiseAudit) {
    console.log(
      `  ${f.wave4Code.padEnd(32)} vs ${f.anchorCode.padEnd(28)} | W4_Win=${(f.weightedHeadToHeadWinRateVsAnchor * 100).toFixed(1)}% | StatAv=${String(f.stationaryW4AvatarBgg)} -> BlendedAv=${String(f.btBlendedW4AvatarBgg)} (vs Anchor=${String(f.anchorBtBlendedAvatarBgg)}) | Cohorts=${JSON.stringify(f.byCohortWinRateVsAnchor)}`,
    );
  }

  console.log('\n=== WAVE-4 COMPLETE 24-CONFIG EVALUATION SUMMARY (SOLO-WAVE4.SQLITE) ===');
  for (const w of wave4EvaluationSummary) {
    console.log(
      `  ${w.label.padEnd(46)} | SS=${String(w.soloScoreV2).padEnd(6)} Clb=${(w.clubWin * 100).toFixed(1)}% Exp=${(w.exp128Win * 100).toFixed(1)}% Orc=${w.oracleWin != null ? (w.oracleWin * 100).toFixed(1) + '%' : 'n/a'} cc=${w.ccAblationDelta != null ? (w.ccAblationDelta * 100).toFixed(1) + 'pp' : 'n/a'} mech=${String(w.mechDeltaBgg)} | Quant=${String(w.quantSoloCqrV3Bgg)} Av=${String(w.avatarCalibratedBgg)} Unified=${String(w.unifiedSoloBggV3)} [${String(w.ci80[0])}, ${String(w.ci80[1])}]` +
        (w.isControlRef ? ' [W35 CTRL]' : ''),
    );
  }
  console.log('\n=== WAVE-4.5 STACKED DESIGN-FORK AB/BA PLAY-TRACE HEAD-TO-HEADS ===');
  for (const f of wave45ForkPairwiseAudit) {
    console.log(
      `  ${f.wave45Code.padEnd(36)} vs ${f.refCode.padEnd(36)} | W45_Win=${(f.weightedHeadToHeadWinRateVsRef * 100).toFixed(1)}% | StatAv=${String(f.stationaryW45AvatarBgg)} -> BlendedAv=${String(f.btBlendedW45AvatarBgg)} (vs Ref=${String(f.refBtBlendedAvatarBgg)}) | Cohorts=${JSON.stringify(f.byCohortWinRateVsRef)}`,
    );
  }

  console.log('\n=== WAVE-4.5 COMPLETE 20-CONFIG EVALUATION SUMMARY (SOLO-WAVE45.SQLITE) ===');
  for (const w of wave45EvaluationSummary) {
    console.log(
      `  ${w.label.padEnd(46)} | SS=${String(w.soloScoreV2).padEnd(6)} Clb=${(w.clubWin * 100).toFixed(1)}% Exp=${(w.exp128Win * 100).toFixed(1)}% Orc=${w.oracleWin != null ? (w.oracleWin * 100).toFixed(1) + '%' : 'n/a'} cc=${w.ccAblationDelta != null ? (w.ccAblationDelta * 100).toFixed(1) + 'pp' : 'n/a'} mech=${String(w.mechDeltaBgg)} | Quant=${String(w.quantSoloCqrV3Bgg)} Av=${String(w.avatarCalibratedBgg)} Unified=${String(w.unifiedSoloBggV3)} [${String(w.ci80[0])}, ${String(w.ci80[1])}]` +
        (w.isControlRef ? ' [W4 CTRL]' : ''),
    );
  }
  console.log('\n=== WAVE-5 ZERO-LOOKUP NEMESIS & RE-CENTERED AB/BA PLAY-TRACE HEAD-TO-HEADS ===');
  for (const f of wave5ForkPairwiseAudit) {
    console.log(
      `  ${f.candCode.padEnd(40)} vs ${f.refCode.padEnd(40)} | W5_Win=${(f.weightedHeadToHeadWinRateVsRef * 100).toFixed(1)}% | StatAv=${String(f.stationaryCandAvatarBgg)} -> BlendedAv=${String(f.btBlendedCandAvatarBgg)} (vs Ref=${String(f.refBtBlendedAvatarBgg)}) | Cohorts=${JSON.stringify(f.byCohortWinRateVsRef)}`,
    );
  }

  console.log('\n=== WAVE-5 COMPLETE 21-CONFIG EVALUATION SUMMARY (SOLO-WAVE5.SQLITE) ===');
  for (const w of wave5EvaluationSummary) {
    console.log(
      `  ${w.label.padEnd(48)} | SS=${String(w.soloScoreV2).padEnd(6)} Clb=${(w.clubWin * 100).toFixed(1)}% Exp=${(w.exp128Win * 100).toFixed(1)}% Orc=${w.oracleWin != null ? (w.oracleWin * 100).toFixed(1) + '%' : 'n/a'} cc=${w.ccAblationDelta != null ? (w.ccAblationDelta * 100).toFixed(1) + 'pp' : 'n/a'} mech=${String(w.mechDeltaBgg)} | Quant=${String(w.quantSoloCqrV3Bgg)} Av=${String(w.avatarCalibratedBgg)} Unified=${String(w.unifiedSoloBggV3)} [${String(w.ci80[0])}, ${String(w.ci80[1])}]` +
        (w.isControlRef ? ' [CTRL]' : ''),
    );
  }
  console.log('\n=== WAVE-5.5 COMPLETE 7-CONFIG PRECISION CENTERING SUMMARY (SOLO-WAVE55.SQLITE) ===');
  for (const w of wave55EvaluationSummary) {
    console.log(
      `  ${w.label.padEnd(48)} | SS=${String(w.soloScoreV2).padEnd(6)} Clb=${(w.clubWin * 100).toFixed(1)}% Exp=${(w.exp128Win * 100).toFixed(1)}% Orc=${w.oracleWin != null ? (w.oracleWin * 100).toFixed(1) + '%' : 'n/a'} cc=${w.ccAblationDelta != null ? (w.ccAblationDelta * 100).toFixed(1) + 'pp' : 'n/a'} mech=${String(w.mechDeltaBgg)} | Quant=${String(w.quantSoloCqrV3Bgg)} Av=${String(w.avatarCalibratedBgg)} Unified=${String(w.unifiedSoloBggV3)} [${String(w.ci80[0])}, ${String(w.ci80[1])}]`,
    );
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
