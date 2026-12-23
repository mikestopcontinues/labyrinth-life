import {
  buildBggTransferPoolV3,
  BggSupplementRecordSchema,
  deriveFranchiseKey,
  iterateCsvRecords,
  parseBggDetailedCsv,
  parsePythonStringList,
  supplementToRawGame,
  type BggSupplementRecord,
  type BggTransferPoolRecordV3,
  type RawBggCatalogGame,
} from './catalog';
import {
  assembleDense76Vector,
  buildFullRidgeFeatureSpecs,
  computeFeatureSpecHash,
  CQR_V3_DENSE_FEATURE_SPECS,
  LABYRINTH_LIFE_CORE_RELEVANT_TAGS,
  type SignConstraint,
  type WithinGameReviewModel,
} from './features';
import {
  parseAndValidateCqrModelV3,
  predictFlatGbdtEnsemble,
  predictResidualQuantileHead,
  predictRidgeChecked,
  predictVoterArrivalShares6,
  type FlatGbdtEnsemble,
  type SerializedBggCqrModelV3,
  type SerializedResidualQuantileHead,
  type SerializedRidgeWeights,
} from './model';

export {
  BggSupplementRecordSchema,
  buildBggTransferPoolV3,
  deriveFranchiseKey,
  iterateCsvRecords,
  parseBggDetailedCsv,
  parsePythonStringList,
  supplementToRawGame,
  type BggSupplementRecord,
  type BggTransferPoolRecordV3,
  type RawBggCatalogGame,
};

const clamp = (val: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, val));
const clamp01 = (val: number): number => Math.max(0, Math.min(1, val));
const round4 = (val: number): number => Math.round(val * 10_000) / 10_000;

export interface RawBggReviewRow {
  readonly u: string;
  readonly g: number;
  readonly r: number;
  readonly c: string;
}

function isPlainRecord(val: unknown): val is Record<string, unknown> {
  return typeof val === 'object' && val !== null && !Array.isArray(val);
}

export function parseRawBggReviewRow(val: unknown): RawBggReviewRow | null {
  if (!isPlainRecord(val)) return null;
  if (typeof val.g !== 'number' || typeof val.r !== 'number') return null;
  if (!Number.isFinite(val.r) || val.r <= 0 || val.r > 10) return null;
  const u = typeof val.u === 'string' ? val.u : '';
  const c = typeof val.c === 'string' ? val.c : '';
  return { u, g: val.g, r: val.r, c };
}

export const EXEC_ASPECT_ORDER = [
  'ap_downtime',
  'chaos_random',
  'rule_clutter',
  'flat_toothless',
  'take_that_mean',
  'visual_praise',
  'agency_combo',
  'good_chaos_fun',
] as const;

export type ExecAspectKey = (typeof EXEC_ASPECT_ORDER)[number];

const EXEC_ASPECT_PATTERNS: Readonly<Record<ExecAspectKey, readonly RegExp[]>> = {
  ap_downtime: [
    /\banalysis paralysis\b/i,
    /\b(?:too much|prone to|heavy) ap\b/i,
    /\bdowntime\b/i,
    /\bslow(?:s|ed)? down\b/i,
    /\bdrag(?:s|ged)?\b/i,
    /\boverstay/i,
  ],
  chaos_random: [
    /\bchaotic\b/i,
    /\btoo random\b/i,
    /\bluck[- ]fest\b/i,
    /\bno control\b/i,
    /\bkingmak/i,
    /\bcrapshoot\b/i,
    /\buncontrollable\b/i,
  ],
  rule_clutter: [
    /\bfiddly\b/i,
    /\bclunky\b/i,
    /\bconvoluted\b/i,
    /\bambiguous\b/i,
    /\badministrative\b/i,
    /\bexception/i,
    /\bconfusing rule/i,
    /\bbad rulebook\b/i,
    /\bhard to read\b/i,
    /\bconfusing icon/i,
  ],
  flat_toothless: [
    /\bsolitaire\b/i,
    /\bno interaction\b/i,
    /\blittle interaction\b/i,
    /\black of interaction\b/i,
    /\btoothless\b/i,
    /\bpointless\b/i,
    /\bauto[- ]?pilot\b/i,
    /\bon rails\b/i,
    /\bno tension\b/i,
  ],
  take_that_mean: [
    /\btake[- ]that\b/i,
    /\bmean\b/i,
    /\bcutthroat\b/i,
    /\bsabotage\b/i,
    /\bgang(?:ing)? up\b/i,
    /\bbash the leader\b/i,
  ],
  visual_praise: [
    /\bgorgeous\b/i,
    /\bbeautiful\b/i,
    /\bclean design\b/i,
    /\bminimalist\b/i,
    /\btable presence\b/i,
    /\btactile\b/i,
    /\bgraphic design\b/i,
  ],
  agency_combo: [
    /\bmulti[- ]use\b/i,
    /\bcombo/i,
    /\bchain(?:ing|s)?\b/i,
    /\bclever\b/i,
    /\bsynerg/i,
    /\btactical\b/i,
    /\bmeaningful (?:choice|decision)/i,
  ],
  good_chaos_fun: [
    /\bhilarious\b/i,
    /\blaugh/i,
    /\bchaotic fun\b/i,
    /\bgreat chaos\b/i,
    /\btable talk\b/i,
    /\buproarious\b/i,
    /\bwild ride\b/i,
  ],
};

function invertSymmetricMatrix(matIn: readonly (readonly number[])[]): number[][] {
  const p = matIn.length;
  const aug = matIn.map((row, rIdx) => [
    ...row,
    ...Array.from({ length: p }, (_, cIdx) => (rIdx === cIdx ? 1 : 0)),
  ]);

  for (let col = 0; col < p; col++) {
    let pivot = col;
    let bestAbs = Math.abs(aug[col]![col]!);
    for (let r = col + 1; r < p; r++) {
      const cand = Math.abs(aug[r]![col]!);
      if (cand > bestAbs) {
        bestAbs = cand;
        pivot = r;
      }
    }
    if (pivot !== col) {
      const tmp = aug[col]!;
      aug[col] = aug[pivot]!;
      aug[pivot] = tmp;
    }
    const diag = aug[col]![col]!;
    const safeDiag = Math.abs(diag) < 1e-9 ? 1e-9 : diag;
    for (let c = 0; c < 2 * p; c++) {
      aug[col]![c]! /= safeDiag;
    }
    for (let r = 0; r < p; r++) {
      if (r === col) continue;
      const factor = aug[r]![col]!;
      if (factor === 0) continue;
      for (let c = 0; c < 2 * p; c++) {
        aug[r]![c]! -= factor * aug[col]![c]!;
      }
    }
  }

  return aug.map((row) => row.slice(p));
}

export interface ReviewAspectCoefficient {
  readonly aspect: ExecAspectKey;
  readonly mentions: number;
  readonly empiricalRate: number;
  readonly betaPts: number;
  readonly stdErr: number;
  readonly tStat: number;
}

export interface CombinedReviewAndBipartiteAnalysis {
  readonly withinGameReviewModel: WithinGameReviewModel;
  readonly coefficients: readonly ReviewAspectCoefficient[];
  readonly empiricalArrivalSharesByGameId: ReadonlyMap<number, readonly number[]>;
  readonly empiricalAspectRatesByGameId: ReadonlyMap<number, readonly number[]>;
  readonly targetGamesWithComments: number;
  readonly clusteredRepeatUsers: number;
}

/**
 * Fits the within-game fixed-effects OLS demeaning EVERY rating against the game's true full-population
 * BGG catalog `averageRating` (preventing commenter-only sample-mean bias on stratified quantile pages),
 * while simultaneously clustering all repeat BGG users across the full 1,078-game bipartite rating graph
 * into 6 structural taste cohorts (`C1..C6`) to estimate empirical voter-arrival shares.
 */
export function fitCombinedReviewAndBipartiteArrival(params: {
  readonly reviewRows: Iterable<RawBggReviewRow>;
  readonly transferPool: readonly BggTransferPoolRecordV3[];
}): CombinedReviewAndBipartiteAnalysis {
  const poolById = new Map<number, BggTransferPoolRecordV3>(
    params.transferPool.map((g) => [g.id, g]),
  );

  const seenGameUser = new Set<string>();
  const sampleGameSum = new Map<number, number>();
  const sampleGameCnt = new Map<number, number>();
  const commentRecords: Array<{ readonly g: number; readonly r: number; readonly mask: number }> =
    [];
  const mentions = Array.from<number>({ length: EXEC_ASPECT_ORDER.length }).fill(0);
  const perGameCommentCnt = new Map<number, number>();
  const perGameAspectCnt = new Map<number, number[]>();

  // Bipartite user -> rated games (`g`, `r`) across ALL catalog games
  const userRatings = new Map<string, Array<{ readonly g: number; readonly r: number }>>();
  let totalRatingsDemeaned = 0;

  for (const row of params.reviewRows) {
    const uKey = row.u.trim().toLowerCase();
    if (uKey.length > 0) {
      const gu = `${String(row.g)}:${uKey}`;
      if (seenGameUser.has(gu)) continue;
      seenGameUser.add(gu);

      if (poolById.has(row.g)) {
        let list = userRatings.get(uKey);
        if (!list) {
          list = [];
          userRatings.set(uKey, list);
        }
        list.push({ g: row.g, r: row.r });
      }
    }

    totalRatingsDemeaned++;
    sampleGameSum.set(row.g, (sampleGameSum.get(row.g) ?? 0) + row.r);
    sampleGameCnt.set(row.g, (sampleGameCnt.get(row.g) ?? 0) + 1);

    if (row.c.length >= 20) {
      let mask = 0;
      let ac = perGameAspectCnt.get(row.g);
      if (!ac) {
        ac = Array.from<number>({ length: EXEC_ASPECT_ORDER.length }).fill(0);
        perGameAspectCnt.set(row.g, ac);
      }
      for (let j = 0; j < EXEC_ASPECT_ORDER.length; j++) {
        const key = EXEC_ASPECT_ORDER[j]!;
        if (EXEC_ASPECT_PATTERNS[key].some((rx) => rx.test(row.c))) {
          mask |= 1 << j;
          mentions[j]! += 1;
          ac[j]! += 1;
        }
      }
      perGameCommentCnt.set(row.g, (perGameCommentCnt.get(row.g) ?? 0) + 1);
      commentRecords.push({ g: row.g, r: row.r, mask });
    }
  }

  // Demean against TRUE catalog population `actualBggRating` when available!
  const baselineMeanForGame = (gid: number): number => {
    const cat = poolById.get(gid);
    if (cat) return cat.actualBggRating;
    return (sampleGameSum.get(gid) ?? 7.0) / Math.max(1, sampleGameCnt.get(gid) ?? 1);
  };

  const k = EXEC_ASPECT_ORDER.length;
  const p = k + 1;
  const xtx = Array.from({ length: p }, () => Array.from<number>({ length: p }).fill(0));
  const xty = Array.from<number>({ length: p }).fill(0);

  for (const rec of commentRecords) {
    const y = rec.r - baselineMeanForGame(rec.g);
    xtx[0]![0]! += 1;
    xty[0]! += y;
    for (let j = 0; j < k; j++) {
      if ((rec.mask & (1 << j)) === 0) continue;
      xtx[0]![j + 1]! += 1;
      xtx[j + 1]![0]! += 1;
      xty[j + 1]! += y;
      for (let m = 0; m < k; m++) {
        if ((rec.mask & (1 << m)) !== 0) xtx[j + 1]![m + 1]! += 1;
      }
    }
  }
  for (let j = 1; j < p; j++) xtx[j]![j]! += 1e-3;

  const inv = invertSymmetricMatrix(xtx);
  const beta =
    commentRecords.length >= 25
      ? inv.map((row) => row.reduce((acc, val, j) => acc + val * xty[j]!, 0))
      : [0, -0.38, -0.58, -0.44, -0.88, -0.12, 0.28, 0.09, 0.36];

  let rss = 0;
  for (const rec of commentRecords) {
    const y = rec.r - baselineMeanForGame(rec.g);
    let pred = beta[0]!;
    for (let j = 0; j < k; j++) {
      if ((rec.mask & (1 << j)) !== 0) pred += beta[j + 1]!;
    }
    const err = y - pred;
    rss += err * err;
  }
  const sigma2 = rss / Math.max(1, commentRecords.length - p);

  const nComTotal = Math.max(1, commentRecords.length);
  const globalAspectRates = EXEC_ASPECT_ORDER.map((_, j) => mentions[j]! / nComTotal);

  const coefficients: ReviewAspectCoefficient[] = EXEC_ASPECT_ORDER.map((aspect, j) => {
    const b = beta[j + 1]!;
    const se = Math.sqrt(Math.max(1e-10, sigma2 * inv[j + 1]![j + 1]!));
    return {
      aspect,
      mentions: mentions[j]!,
      empiricalRate: round4(globalAspectRates[j]!),
      betaPts: round4(b),
      stdErr: round4(se),
      tStat: round4(b / se),
    };
  });

  const empiricalAspectRatesByGameId = new Map<number, readonly number[]>();
  for (const [gid, nCom] of perGameCommentCnt.entries()) {
    const ac = perGameAspectCnt.get(gid);
    if (!ac || nCom < 3) continue;
    const kPrior = 20;
    empiricalAspectRatesByGameId.set(
      gid,
      ac.map((cnt, j) => round4((cnt + kPrior * globalAspectRates[j]!) / (nCom + kPrior))),
    );
  }

  // Full 1,078-game Bipartite Taste Assignment across all repeat users (>= 4 rated catalog games)
  // Assigns each repeat user to C1..C6 by matching their two-way demeaned preference vector across
  // 6 orthogonal catalog taste axes (`comboTactical`, `spatialConflict`, `satireCard`, `designSpatial`, `heavyEuro`, `peacefulCozy`)
  const gameTasteAxes = new Map<
    number,
    readonly [number, number, number, number, number, number]
  >();
  for (const g of params.transferPool) {
    const d = g.design;
    gameTasteAxes.set(g.id, [
      0.55 * d.multiUseCardCombo + 0.45 * d.agencyControl - 0.35 * d.arbitraryChaosRisk, // C1 Tactician
      0.5 * d.livingSpatialMap + 0.5 * d.directConflictTeeth + 0.2 * d.briskPacing, // C2 Spatial Mischief Racer
      0.55 * d.characterSatireWarmth + 0.45 * d.multiUseCardCombo + 0.2 * d.directConflictTeeth, // C3 Theme Comboist
      0.55 * d.craftVisualPresence + 0.45 * d.livingSpatialMap - 0.25 * d.arbitraryChaosRisk, // C4 Design Spatial
      clamp01((d.weight - 1.8) / 1.2) - 0.6 * d.directConflictTeeth - 0.5 * d.arbitraryChaosRisk, // C5 Euro Purist
      0.65 * d.peacefulCozySignal + 0.35 * d.craftVisualPresence - 0.7 * d.directConflictTeeth, // C6 Cozy Peaceful
    ]);
  }

  const perGameCohortCounts = new Map<number, [number, number, number, number, number, number]>();
  const globalCohortCounts = [0, 0, 0, 0, 0, 0];
  let clusteredRepeatUsers = 0;

  for (const ratings of userRatings.values()) {
    if (ratings.length < 4) continue;
    clusteredRepeatUsers++;
    const userMeanDelta =
      ratings.reduce((acc, item) => acc + (item.r - baselineMeanForGame(item.g)), 0) /
      ratings.length;

    const scores = [0, 0, 0, 0, 0, 0];
    for (const item of ratings) {
      const twoWayDelta = item.r - baselineMeanForGame(item.g) - userMeanDelta;
      const ax = gameTasteAxes.get(item.g);
      if (!ax) continue;
      for (let c = 0; c < 6; c++) {
        scores[c]! += twoWayDelta * ax[c]!;
      }
    }
    let bestC = 0;
    for (let c = 1; c < 6; c++) {
      if (scores[c]! > scores[bestC]!) bestC = c;
    }
    globalCohortCounts[bestC]! += 1;

    for (const item of ratings) {
      let rowCnt = perGameCohortCounts.get(item.g);
      if (!rowCnt) {
        rowCnt = [0, 0, 0, 0, 0, 0];
        perGameCohortCounts.set(item.g, rowCnt);
      }
      rowCnt[bestC]! += 1;
    }
  }

  const priorShares =
    clusteredRepeatUsers > 0
      ? globalCohortCounts.map((c) => c / clusteredRepeatUsers)
      : [0.14, 0.2, 0.19, 0.25, 0.12, 0.1];

  const empiricalArrivalSharesByGameId = new Map<number, readonly number[]>();
  for (const [gid, cnts] of perGameCohortCounts.entries()) {
    const tot = cnts[0] + cnts[1] + cnts[2] + cnts[3] + cnts[4] + cnts[5];
    if (tot < 4) continue;
    const kPrior = 10;
    empiricalArrivalSharesByGameId.set(
      gid,
      cnts.map((c, j) => round4((c + kPrior * priorShares[j]!) / (tot + kPrior))),
    );
  }

  const betaOf = (key: ExecAspectKey): number => {
    const idx = EXEC_ASPECT_ORDER.indexOf(key);
    return round4(beta[idx + 1] ?? 0);
  };
  const rateOf = (key: ExecAspectKey, fallback: number): number => {
    const idx = EXEC_ASPECT_ORDER.indexOf(key);
    const val = globalAspectRates[idx] ?? fallback;
    return round4(val > 0 ? val : fallback);
  };

  return {
    withinGameReviewModel: {
      totalRatingsDemeaned,
      totalSubstantiveComments: commentRecords.length,
      apDowntimeBeta: betaOf('ap_downtime'),
      chaosRandomBeta: betaOf('chaos_random'),
      ruleClutterBeta: betaOf('rule_clutter'),
      flatToothlessBeta: betaOf('flat_toothless'),
      takeThatMeanBeta: betaOf('take_that_mean'),
      visualPraiseBeta: betaOf('visual_praise'),
      agencyComboBeta: betaOf('agency_combo'),
      goodChaosFunBeta: betaOf('good_chaos_fun'),
      // Scale empirical single-comment mention rates (~1.5%..3.5%) onto session-level incidence baseline
      baselineApRate: round4(clamp(rateOf('ap_downtime', 0.015) * 4.5, 0.04, 0.14)),
      baselineChaosRate: round4(clamp(rateOf('chaos_random', 0.022) * 4.5, 0.06, 0.18)),
      baselineClutterRate: round4(clamp(rateOf('rule_clutter', 0.012) * 4.5, 0.04, 0.14)),
      baselineFlatRate: round4(clamp(rateOf('flat_toothless', 0.008) * 3.5, 0.02, 0.09)),
      baselineMeanTakeThatRate: round4(clamp(rateOf('take_that_mean', 0.028) * 5.0, 0.1, 0.24)),
    },
    coefficients,
    empiricalArrivalSharesByGameId,
    empiricalAspectRatesByGameId,
    targetGamesWithComments: perGameCommentCnt.size,
    clusteredRepeatUsers,
  };
}

// ============================================================================
// Sign-Constrained Sparse Weighted Ridge + Quantile IRLS + Flat Preorder GBDT
// ============================================================================

export interface FittedRidgeModel {
  readonly intercept: number;
  readonly means: readonly number[];
  readonly sds: readonly number[];
  readonly betaStd: readonly number[];
  readonly rawSlopes: readonly number[];
}

/**
 * Solves standardized weighted Ridge regression with exact domain monotonicity sign bounds
 * (`signConstraints[j] === 1` => `betaStd[j] >= 0`; `signConstraints[j] === -1` => `betaStd[j] <= 0`)
 * via sparse `X^T W X - wSum * mu * mu^T` assembly and cyclic coordinate descent on the convex QP.
 */
export function fitSignConstrainedWeightedRidge(
  xs: readonly (readonly number[])[],
  ys: readonly number[],
  ws: readonly number[],
  lambda: number | readonly number[],
  signConstraints?: readonly SignConstraint[],
): FittedRidgeModel {
  const n = xs.length;
  const p = xs[0]?.length ?? 0;
  let wSum = 0;
  let yWeighted = 0;
  for (let i = 0; i < n; i++) {
    wSum += ws[i]!;
    yWeighted += ws[i]! * ys[i]!;
  }
  const safeWSum = Math.max(1e-9, wSum);
  const yMean = yWeighted / safeWSum;

  const means = Array.from<number>({ length: p }).fill(0);
  const varAcc = Array.from<number>({ length: p }).fill(0);
  for (let i = 0; i < n; i++) {
    const w = ws[i]!;
    const row = xs[i]!;
    for (let j = 0; j < p; j++) {
      const cellVal = row[j]!;
      if (cellVal !== 0) means[j]! += w * cellVal;
    }
  }
  for (let j = 0; j < p; j++) means[j]! /= safeWSum;

  for (let i = 0; i < n; i++) {
    const w = ws[i]!;
    const row = xs[i]!;
    for (let j = 0; j < p; j++) {
      const d = row[j]! - means[j]!;
      varAcc[j]! += w * d * d;
    }
  }
  const sds = varAcc.map((vSum) => {
    const sd = Math.sqrt(Math.max(0, vSum) / safeWSum);
    return sd > 1e-6 ? sd : 1;
  });

  const rawXtx = Array.from({ length: p }, () => new Float64Array(p));
  const rawXtyc = new Float64Array(p);
  const nzIdx = new Int32Array(p);

  for (let i = 0; i < n; i++) {
    const w = ws[i]!;
    const yc = ys[i]! - yMean;
    const row = xs[i]!;
    let nnz = 0;
    for (let j = 0; j < p; j++) {
      if (row[j] !== 0) {
        nzIdx[nnz] = j;
        nnz++;
      }
    }
    for (let a = 0; a < nnz; a++) {
      const j = nzIdx[a]!;
      const wxj = w * row[j]!;
      rawXtyc[j]! += wxj * yc;
      const rRow = rawXtx[j]!;
      for (let b = a; b < nnz; b++) {
        const k = nzIdx[b]!;
        rRow[k]! += wxj * row[k]!;
      }
    }
  }

  const qMat = Array.from({ length: p }, () => new Float64Array(p));
  const cVec = new Float64Array(p);
  for (let j = 0; j < p; j++) {
    const sj = sds[j]!;
    const mj = means[j]!;
    cVec[j] = rawXtyc[j]! / sj;
    const rRow = rawXtx[j]!;
    for (let k = j; k < p; k++) {
      const cov = (rRow[k]! - wSum * mj * means[k]!) / (sj * sds[k]!);
      qMat[j]![k] = cov;
      qMat[k]![j] = cov;
    }
    const lamJ = typeof lambda === 'number' ? lambda : (lambda[j] ?? 100);
    qMat[j]![j]! += lamJ;
  }

  // Exact convex box-constrained QP solver via cyclic coordinate descent (`Q * beta = c` subject to sign bounds)
  const beta = new Float64Array(p);
  const qBeta = new Float64Array(p);
  const maxSweeps = 90;

  for (let sweep = 0; sweep < maxSweeps; sweep++) {
    let maxDiff = 0;
    for (let j = 0; j < p; j++) {
      const qjj = Math.max(1e-10, qMat[j]![j]!);
      const oldBj = beta[j]!;
      const gradWithoutSelf = qBeta[j]! - qjj * oldBj;
      let nextBj = (cVec[j]! - gradWithoutSelf) / qjj;
      const sign = signConstraints?.[j] ?? 0;
      if (sign === 1 && nextBj < 0) nextBj = 0;
      else if (sign === -1 && nextBj > 0) nextBj = 0;

      const delta = nextBj - oldBj;
      if (Math.abs(delta) > 0) {
        beta[j] = nextBj;
        const absD = Math.abs(delta);
        if (absD > maxDiff) maxDiff = absD;
        const colRow = qMat[j]!;
        for (let k = 0; k < p; k++) {
          qBeta[k]! += colRow[k]! * delta;
        }
      }
    }
    if (maxDiff < 1e-9) break;
  }

  const betaStd = Array.from(beta);
  const rawSlopes = betaStd.map((b, j) => b / sds[j]!);

  // Quantize to 4 decimals while preserving exact sign bounds
  const cleanBetaStd = betaStd.map((b, j) => {
    const r = round4(b);
    const sign = signConstraints?.[j] ?? 0;
    if (sign === 1 && r < 0) return 0;
    if (sign === -1 && r > 0) return 0;
    return Object.is(r, -0) ? 0 : r;
  });

  return {
    intercept: round4(yMean),
    means: means.map(round4),
    sds: sds.map((s) => Math.max(1e-4, round4(s))),
    betaStd: cleanBetaStd,
    rawSlopes,
  };
}

function serializeRidge(model: FittedRidgeModel): SerializedRidgeWeights {
  return {
    intercept: model.intercept,
    means: [...model.means],
    sds: [...model.sds],
    betaStd: [...model.betaStd],
  };
}

function weightedQuantile(
  values: readonly number[],
  weights: readonly number[],
  tau: number,
): number {
  if (values.length === 0) return 0;
  const pairs = values
    .map((val, idx) => ({ val, w: Math.max(1e-6, weights[idx] ?? 1) }))
    .toSorted((a, b) => a.val - b.val);
  const totalW = pairs.reduce((acc, p) => acc + p.w, 0);
  const target = clamp01(tau) * totalW;
  let cum = 0;
  for (const p of pairs) {
    cum += p.w;
    if (cum >= target) return p.val;
  }
  return pairs[pairs.length - 1]!.val;
}

function fitQuantileIrlsRidge(
  xs: readonly (readonly number[])[],
  ys: readonly number[],
  ws: readonly number[],
  tau: number,
  lambda = 32.0,
  nIter = 8,
): SerializedRidgeWeights {
  let model = serializeRidge(fitSignConstrainedWeightedRidge(xs, ys, ws, lambda));
  const n = xs.length;
  const irlsWeights = Array.from<number>({ length: n }).fill(1);

  for (let iter = 0; iter < nIter; iter++) {
    for (let i = 0; i < n; i++) {
      const r = ys[i]! - predictRidgeChecked(model, xs[i]!);
      const asym = r >= 0 ? tau : 1 - tau;
      irlsWeights[i] = ws[i]! * (asym / Math.max(0.08, Math.abs(r)));
    }
    model = serializeRidge(fitSignConstrainedWeightedRidge(xs, ys, irlsWeights, lambda));
  }

  const residualsNoIntercept = ys.map(
    (y, i) => y - (predictRidgeChecked(model, xs[i]!) - model.intercept),
  );
  const alignedIntercept = round4(weightedQuantile(residualsNoIntercept, ws, tau));
  return {
    ...model,
    intercept: alignedIntercept,
  };
}

function makeMulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

type TempTreeNode =
  | { readonly kind: 'leaf'; readonly value: number }
  | {
      readonly kind: 'split';
      readonly featureIdx: number;
      readonly threshold: number;
      readonly left: TempTreeNode;
      readonly right: TempTreeNode;
    };

function precomputeHistogramBins(
  xs: readonly (readonly number[])[],
  maxBins = 28,
): {
  readonly binMatrix: Uint8Array;
  readonly thresholdsByCol: readonly Float64Array[];
  readonly nCols: number;
} {
  const n = xs.length;
  const p = xs[0]?.length ?? 0;
  const thresholdsByCol: Float64Array[] = [];
  const binMatrix = new Uint8Array(n * p);
  const colBuf = new Float64Array(n);

  for (let j = 0; j < p; j++) {
    for (let i = 0; i < n; i++) colBuf[i] = xs[i]![j]!;
    colBuf.sort();
    const rawThresh: number[] = [];
    for (let b = 1; b < maxBins; b++) {
      const idx = Math.floor((b * n) / maxBins);
      // Round thresholds to 4 decimals before binning so runtime quantized trees match training splits 100%
      const val = round4(colBuf[Math.min(n - 1, idx)]!);
      if (rawThresh.length === 0 || val - rawThresh[rawThresh.length - 1]! > 1e-7) {
        if (val < colBuf[n - 1]! - 1e-7) rawThresh.push(val);
      }
    }
    const tArr = Float64Array.from(rawThresh);
    thresholdsByCol.push(tArr);
    const tLen = tArr.length;
    for (let i = 0; i < n; i++) {
      const cellVal = xs[i]![j]!;
      let lo = 0;
      let hi = tLen;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (cellVal <= tArr[mid]!) hi = mid;
        else lo = mid + 1;
      }
      binMatrix[i * p + j] = lo;
    }
  }

  return { binMatrix, thresholdsByCol, nCols: p };
}

function buildHistogramTree(params: {
  readonly binMatrix: Uint8Array;
  readonly nCols: number;
  readonly thresholdsByCol: readonly Float64Array[];
  readonly grads: Float64Array;
  readonly rawDiffs?: Float64Array;
  readonly quantileTau?: number;
  readonly weights: Float64Array;
  readonly indices: Int32Array;
  readonly candidateFeatures: readonly number[];
  readonly depth: number;
  readonly maxDepth: number;
  readonly minSamplesLeaf: number;
  readonly l2LeafReg: number;
}): TempTreeNode {
  const {
    binMatrix,
    nCols,
    thresholdsByCol,
    grads,
    weights,
    indices,
    depth,
    maxDepth,
    minSamplesLeaf,
    l2LeafReg,
  } = params;
  const count = indices.length;
  let totalW = 0;
  let totalWG = 0;
  for (let i = 0; i < count; i++) {
    const idx = indices[i]!;
    const w = weights[idx]!;
    totalW += w;
    totalWG += w * grads[idx]!;
  }

  const computeLeaf = (): number => {
    if (params.quantileTau !== undefined && params.rawDiffs !== undefined) {
      const vals: number[] = [];
      const ws: number[] = [];
      for (let i = 0; i < count; i++) {
        const idx = indices[i]!;
        vals.push(params.rawDiffs[idx]!);
        ws.push(weights[idx]!);
      }
      const shrink = totalW / (totalW + l2LeafReg);
      return round4(shrink * weightedQuantile(vals, ws, params.quantileTau));
    }
    return round4(totalWG / (totalW + l2LeafReg));
  };

  if (depth >= maxDepth || count < 2 * minSamplesLeaf) {
    return { kind: 'leaf', value: computeLeaf() };
  }

  const parentGain = (totalWG * totalWG) / (totalW + l2LeafReg);
  let bestGain = 0;
  let bestFeat = -1;
  let bestBin = -1;
  let bestThresh = 0;

  const binW = new Float64Array(32);
  const binWG = new Float64Array(32);
  const binCnt = new Int32Array(32);

  for (const fIdx of params.candidateFeatures) {
    const threshs = thresholdsByCol[fIdx]!;
    const nBins = threshs.length + 1;
    if (nBins <= 1) continue;
    binW.fill(0, 0, nBins);
    binWG.fill(0, 0, nBins);
    binCnt.fill(0, 0, nBins);

    for (let i = 0; i < count; i++) {
      const rowIdx = indices[i]!;
      const b = binMatrix[rowIdx * nCols + fIdx]!;
      const w = weights[rowIdx]!;
      binW[b]! += w;
      binWG[b]! += w * grads[rowIdx]!;
      binCnt[b]! += 1;
    }

    let leftW = 0;
    let leftWG = 0;
    let leftCnt = 0;
    for (let b = 0; b < nBins - 1; b++) {
      leftW += binW[b]!;
      leftWG += binWG[b]!;
      leftCnt += binCnt[b]!;
      const rightCnt = count - leftCnt;
      if (leftCnt < minSamplesLeaf || rightCnt < minSamplesLeaf) continue;
      const rightW = totalW - leftW;
      const rightWG = totalWG - leftWG;
      const gain =
        (leftWG * leftWG) / (leftW + l2LeafReg) +
        (rightWG * rightWG) / (rightW + l2LeafReg) -
        parentGain;
      if (gain > bestGain + 1e-6) {
        bestGain = gain;
        bestFeat = fIdx;
        bestBin = b;
        bestThresh = threshs[b]!;
      }
    }
  }

  if (bestFeat < 0) {
    return { kind: 'leaf', value: computeLeaf() };
  }

  let leftCount = 0;
  for (let i = 0; i < count; i++) {
    const rowIdx = indices[i]!;
    if (binMatrix[rowIdx * nCols + bestFeat]! <= bestBin) leftCount++;
  }
  if (leftCount < minSamplesLeaf || count - leftCount < minSamplesLeaf) {
    return { kind: 'leaf', value: computeLeaf() };
  }

  const leftIdx = new Int32Array(leftCount);
  const rightIdx = new Int32Array(count - leftCount);
  let lp = 0;
  let rp = 0;
  for (let i = 0; i < count; i++) {
    const rowIdx = indices[i]!;
    if (binMatrix[rowIdx * nCols + bestFeat]! <= bestBin) leftIdx[lp++] = rowIdx;
    else rightIdx[rp++] = rowIdx;
  }

  return {
    kind: 'split',
    featureIdx: bestFeat,
    threshold: bestThresh,
    left: buildHistogramTree({ ...params, indices: leftIdx, depth: depth + 1 }),
    right: buildHistogramTree({ ...params, indices: rightIdx, depth: depth + 1 }),
  };
}

function evalTempTree(node: TempTreeNode, x: readonly number[]): number {
  if (node.kind === 'leaf') return node.value;
  return x[node.featureIdx]! <= node.threshold
    ? evalTempTree(node.left, x)
    : evalTempTree(node.right, x);
}

function compileFlatPreorderEnsemble(params: {
  readonly learningRate: number;
  readonly bags: ReadonlyArray<{
    readonly baseValue: number;
    readonly trees: readonly TempTreeNode[];
  }>;
}): FlatGbdtEnsemble {
  const baseValues: number[] = [];
  const bagTreeOffsets: number[] = [0];
  const treeRoots: number[] = [];
  const nodeFeature: number[] = [];
  const nodeRight: number[] = [];
  const nodeVal: number[] = [];

  const emitNode = (node: TempTreeNode): number => {
    const myIdx = nodeFeature.length;
    if (node.kind === 'leaf') {
      nodeFeature.push(-1);
      nodeRight.push(0);
      nodeVal.push(round4(node.value));
      return myIdx;
    }
    nodeFeature.push(node.featureIdx);
    nodeRight.push(0); // placeholder patched once left subtree is emitted
    nodeVal.push(round4(node.threshold));
    emitNode(node.left); // guaranteed to sit at myIdx + 1!
    const rIdx = emitNode(node.right);
    nodeRight[myIdx] = rIdx;
    return myIdx;
  };

  for (const bag of params.bags) {
    baseValues.push(round4(bag.baseValue));
    for (const tree of bag.trees) {
      treeRoots.push(emitNode(tree));
    }
    bagTreeOffsets.push(treeRoots.length);
  }

  return {
    learningRate: round4(params.learningRate),
    baseValues,
    bagTreeOffsets,
    treeRoots,
    nodeFeature,
    nodeRight,
    nodeVal,
  };
}

function fitFlatHistogramGbdtEnsemble(params: {
  readonly xs: readonly (readonly number[])[];
  readonly ys: readonly number[];
  readonly ws: readonly number[];
  readonly nBags: number;
  readonly baseSeed: number;
  readonly quantileTau?: number;
  readonly nTrees?: number;
  readonly maxDepth?: number;
  readonly learningRate?: number;
}): FlatGbdtEnsemble {
  const { xs, ys, ws, nBags, baseSeed, quantileTau } = params;
  const n = xs.length;
  const p = xs[0]?.length ?? 0;
  const { binMatrix, thresholdsByCol, nCols } = precomputeHistogramBins(xs, 28);
  const bagRng = makeMulberry32(baseSeed);
  const allFeatIdx = Array.from({ length: p }, (_, j) => j);

  const lr = round4(params.learningRate ?? (quantileTau !== undefined ? 0.075 : 0.06));
  const nTrees = params.nTrees ?? (quantileTau !== undefined ? 36 : 80);
  const maxDepth = params.maxDepth ?? (quantileTau !== undefined ? 3 : 4);
  const minSamplesLeaf = quantileTau !== undefined ? 14 : 16;
  const l2LeafReg = quantileTau !== undefined ? 4.0 : 6.0;

  const bags: Array<{ readonly baseValue: number; readonly trees: readonly TempTreeNode[] }> = [];

  for (let b = 0; b < nBags; b++) {
    const bagWeights = new Float64Array(n);
    let wSum = 0;
    let wySum = 0;
    for (let i = 0; i < n; i++) {
      const u = Math.max(1e-6, bagRng());
      const bw = ws[i]! * -Math.log(u);
      bagWeights[i] = bw;
      wSum += bw;
      wySum += bw * ys[i]!;
    }

    const baseValue =
      quantileTau !== undefined
        ? round4(weightedQuantile(ys, Array.from(bagWeights), quantileTau))
        : round4(wySum / Math.max(1e-9, wSum));

    const rng = makeMulberry32((baseSeed + b * 7919) >>> 0);
    const preds = new Float64Array(n).fill(baseValue);
    const grads = new Float64Array(n);
    const rawDiffs = new Float64Array(n);
    const trees: TempTreeNode[] = [];

    for (let m = 0; m < nTrees; m++) {
      for (let i = 0; i < n; i++) {
        const d = ys[i]! - preds[i]!;
        rawDiffs[i] = d;
        if (quantileTau !== undefined) {
          const probBelow = 1 / (1 + Math.exp(clamp(d / 0.1, -18, 18)));
          grads[i] = quantileTau - probBelow;
        } else {
          grads[i] = d / Math.sqrt(1 + (d / 1.1) * (d / 1.1));
        }
      }
      const sampled: number[] = [];
      for (let i = 0; i < n; i++) {
        if (rng() <= 0.78) sampled.push(i);
      }
      const subArr =
        sampled.length >= 2 * minSamplesLeaf
          ? Int32Array.from(sampled)
          : Int32Array.from({ length: n }, (_, i) => i);
      const candFeats = allFeatIdx.filter(() => rng() <= 0.68);
      const featsToUse = candFeats.length >= 6 ? candFeats : allFeatIdx;

      const tree = buildHistogramTree({
        binMatrix,
        nCols,
        thresholdsByCol,
        grads,
        rawDiffs: quantileTau !== undefined ? rawDiffs : undefined,
        quantileTau,
        weights: bagWeights,
        indices: subArr,
        candidateFeatures: featsToUse,
        depth: 0,
        maxDepth,
        minSamplesLeaf,
        l2LeafReg,
      });
      trees.push(tree);
      for (let i = 0; i < n; i++) {
        preds[i]! += lr * evalTempTree(tree, xs[i]!);
      }
    }

    bags.push({ baseValue, trees });
  }

  return compileFlatPreorderEnsemble({ learningRate: lr, bags });
}

function fitResidualQuantileHead(params: {
  readonly xt: readonly (readonly number[])[];
  readonly residualYs: readonly number[];
  readonly ws: readonly number[];
  readonly tau: number;
  readonly nQuantileBags: number;
  readonly seed: number;
}): SerializedResidualQuantileHead {
  return {
    irlsRidge: fitQuantileIrlsRidge(params.xt, params.residualYs, params.ws, params.tau, 32.0, 8),
    gbdtEnsemble: fitFlatHistogramGbdtEnsemble({
      xs: params.xt,
      ys: params.residualYs,
      ws: params.ws,
      nBags: params.nQuantileBags,
      baseSeed: params.seed,
      quantileTau: params.tau,
    }),
  };
}

// ============================================================================
// LOFO Creator Halo + Stratified Franchise K-Fold Audit
// ============================================================================

function buildLofoCreatorHalo3Computer(
  pool: readonly BggTransferPoolRecordV3[],
  trainIndices: readonly number[],
): (rowIndex: number) => readonly [number, number, number] {
  let wTot = 0;
  let wyTot = 0;
  for (const i of trainIndices) {
    wTot += pool[i]!.sampleWeight;
    wyTot += pool[i]!.sampleWeight * pool[i]!.actualBggRating;
  }
  const grandMean = wyTot / Math.max(1e-9, wTot);

  interface EntityAcc {
    w: number;
    wy: number;
    readonly byFranchise: Map<string, { w: number; wy: number }>;
  }

  const buildTable = (
    getter: (r: BggTransferPoolRecordV3) => readonly string[],
    maxPerGame: number,
  ): Map<string, EntityAcc> => {
    const map = new Map<string, EntityAcc>();
    for (const i of trainIndices) {
      const r = pool[i]!;
      const ents = getter(r).slice(0, maxPerGame);
      if (ents.length === 0) continue;
      const w = r.sampleWeight;
      const res = r.actualBggRating - grandMean;
      for (const e of ents) {
        let acc = map.get(e);
        if (!acc) {
          acc = { w: 0, wy: 0, byFranchise: new Map() };
          map.set(e, acc);
        }
        acc.w += w;
        acc.wy += w * res;
        const bf = acc.byFranchise.get(r.franchiseKey) ?? { w: 0, wy: 0 };
        bf.w += w;
        bf.wy += w * res;
        acc.byFranchise.set(r.franchiseKey, bf);
      }
    }
    return map;
  };

  const desMap = buildTable((r) => r.designers, 3);
  const pubMap = buildTable((r) => r.publishers, 2);
  const artMap = buildTable((r) => r.artists, 3);

  // Zero-centered Empirical Bayes shrinkage (`0` for debut/unknown creators — zero uncredited flag!)
  const lookup = (
    map: Map<string, EntityAcc>,
    ents: readonly string[],
    fk: string,
    maxN: number,
    kappa: number,
  ): number => {
    const sub = ents.slice(0, maxN);
    if (sub.length === 0) return 0;
    let bestAbs = 0;
    let sum = 0;
    let known = false;
    for (const e of sub) {
      const acc = map.get(e);
      if (!acc) continue;
      const own = acc.byFranchise.get(fk);
      const w = acc.w - (own?.w ?? 0);
      const wy = acc.wy - (own?.wy ?? 0);
      if (w >= 1.0) {
        known = true;
        const eb = wy / (w + kappa);
        sum += eb;
        if (Math.abs(eb) > Math.abs(bestAbs)) bestAbs = eb;
      }
    }
    return known ? round4(0.65 * bestAbs + 0.35 * (sum / sub.length)) : 0;
  };

  return (rowIndex: number) => {
    const r = pool[rowIndex]!;
    return [
      lookup(desMap, r.designers, r.franchiseKey, 3, 6.0),
      lookup(pubMap, r.publishers, r.franchiseKey, 2, 8.0),
      lookup(artMap, r.artists, r.franchiseKey, 3, 8.0),
    ];
  };
}

export interface CqrCvBenchmarkMetrics {
  readonly modelId: string;
  readonly description: string;
  readonly nGames: number;
  readonly pearsonR: number;
  readonly spearmanRho: number;
  readonly rSquared: number;
  readonly mae: number;
  readonly rmse: number;
  readonly predMin: number;
  readonly predMax: number;
  readonly topTail765Bias: number;
  readonly pairwiseAccuracyPct: number;
}

export interface CqrCoverageSliceMetrics {
  readonly sliceId: string;
  readonly nGames: number;
  readonly target80CoveragePct: number;
  readonly mean80WidthPts: number;
  readonly target90CoveragePct: number;
  readonly mean90WidthPts: number;
}

export interface CqrV3TrainingReport {
  readonly generatedAt: string;
  readonly corpusSize: number;
  readonly transferCatalogSize: number;
  readonly distinctFranchises: number;
  readonly standaloneCompetitiveCount: number;
  readonly selectedTagsCount: number;
  readonly clusteredRepeatUsers: number;
  readonly targetGamesWithComments: number;
  readonly residualGbdtWeight: number;
  readonly cqrPad80Pts: number;
  readonly cqrPad90Pts: number;
  readonly groupedCvBenchmarks: readonly CqrCvBenchmarkMetrics[];
  readonly postLaunchReviewResidualOracle?: CqrCvBenchmarkMetrics;
  readonly conformalCoverageAudit: readonly CqrCoverageSliceMetrics[];
}

function pearsonCorrelation(xs: readonly number[], ys: readonly number[]): number {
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
  const den = Math.sqrt(dx2 * dy2);
  return den > 0 ? num / den : 0;
}

function rankVector(xs: readonly number[]): number[] {
  const indexed = xs.map((val, idx) => ({ val, idx })).toSorted((a, b) => a.val - b.val);
  const ranks = Array.from<number>({ length: xs.length }).fill(0);
  let i = 0;
  while (i < indexed.length) {
    let j = i;
    while (j + 1 < indexed.length && indexed[j + 1]!.val === indexed[i]!.val) j++;
    const avgRank = 0.5 * (i + j) + 1;
    for (let k = i; k <= j; k++) ranks[indexed[k]!.idx] = avgRank;
    i = j + 1;
  }
  return ranks;
}

export function computeSpearmanRho(xs: readonly number[], ys: readonly number[]): number {
  return pearsonCorrelation(rankVector(xs), rankVector(ys));
}

function summarizePredictions(
  modelId: string,
  description: string,
  preds: readonly number[],
  actuals: readonly number[],
): CqrCvBenchmarkMetrics {
  const n = actuals.length;
  const meanAct = actuals.reduce((a, b) => a + b, 0) / Math.max(1, n);
  let ssRes = 0;
  let ssTot = 0;
  let absSum = 0;
  let topN = 0;
  let topBias = 0;

  for (let i = 0; i < n; i++) {
    const err = preds[i]! - actuals[i]!;
    ssRes += err * err;
    ssTot += (actuals[i]! - meanAct) * (actuals[i]! - meanAct);
    absSum += Math.abs(err);
    if (actuals[i]! >= 7.65) {
      topN++;
      topBias += err;
    }
  }

  let pairTotal = 0;
  let pairCorrect = 0;
  for (let i = 0; i < n; i++) {
    for (let j = i + 1; j < n; j += 3) {
      const dy = actuals[i]! - actuals[j]!;
      if (Math.abs(dy) < 0.25) continue;
      pairTotal++;
      const dp = preds[i]! - preds[j]!;
      if (dy * dp > 0) pairCorrect++;
      else if (dp === 0) pairCorrect += 0.5;
    }
  }

  return {
    modelId,
    description,
    nGames: n,
    pearsonR: round4(pearsonCorrelation(preds, actuals)),
    spearmanRho: round4(computeSpearmanRho(preds, actuals)),
    rSquared: round4(ssTot > 0 ? 1 - ssRes / ssTot : 0),
    mae: round4(absSum / Math.max(1, n)),
    rmse: round4(Math.sqrt(ssRes / Math.max(1, n))),
    predMin: round4(Math.min(...preds)),
    predMax: round4(Math.max(...preds)),
    topTail765Bias: round4(topBias / Math.max(1, topN)),
    pairwiseAccuracyPct: round4(pairTotal > 0 ? (100 * pairCorrect) / pairTotal : 50),
  };
}

export function trainAndAuditBggCqrV3(params: {
  readonly transferPool: readonly BggTransferPoolRecordV3[];
  readonly combinedAnalysis: CombinedReviewAndBipartiteAnalysis;
  readonly kFolds?: number;
  readonly nBags?: number;
  readonly nQuantileBags?: number;
  readonly generatedAt?: string;
}): {
  readonly model: SerializedBggCqrModelV3;
  readonly report: CqrV3TrainingReport;
  readonly outOfFoldPredsById: ReadonlyMap<number, number>;
} {
  const pool = params.transferPool;
  const kFolds = params.kFolds ?? 10;
  const nBags = params.nBags ?? 12;
  const nQuantileBags = params.nQuantileBags ?? 4;
  const generatedAt = params.generatedAt ?? new Date().toISOString();

  const targetPoolIndices: number[] = [];
  for (let i = 0; i < pool.length; i++) {
    if (pool[i]!.isTargetEnvelope) targetPoolIndices.push(i);
  }
  const corpus = targetPoolIndices.map((i) => pool[i]!);
  const n = corpus.length;
  if (n < 24) {
    throw new Error(`Target calibration corpus too small (${String(n)} games; need >= 24).`);
  }

  // Select ex-ante taxonomy tags across transfer pool, guaranteeing Labyrinth Life's active tags are present
  const poolTagFreq = new Map<string, number>();
  const targetTagFreq = new Map<string, number>();
  for (let i = 0; i < pool.length; i++) {
    const isT = pool[i]!.isTargetEnvelope;
    for (const tg of pool[i]!.exAnteTags) {
      poolTagFreq.set(tg, (poolTagFreq.get(tg) ?? 0) + 1);
      if (isT) targetTagFreq.set(tg, (targetTagFreq.get(tg) ?? 0) + 1);
    }
  }
  const mandatoryTags = [...LABYRINTH_LIFE_CORE_RELEVANT_TAGS].filter(
    (tg) => (poolTagFreq.get(tg) ?? 0) >= 3,
  );
  const frequentTags = [...poolTagFreq.entries()]
    .filter(
      ([tg, pFreq]) =>
        !LABYRINTH_LIFE_CORE_RELEVANT_TAGS.has(tg) &&
        ((targetTagFreq.get(tg) ?? 0) >= 8 || pFreq >= 28),
    )
    .toSorted(
      (a, b) =>
        (targetTagFreq.get(b[0]) ?? 0) - (targetTagFreq.get(a[0]) ?? 0) ||
        b[1] - a[1] ||
        a[0].localeCompare(b[0]),
    )
    .slice(0, Math.max(0, 140 - mandatoryTags.length))
    .map(([tg]) => tg);
  const selectedTags = [...mandatoryTags, ...frequentTags].toSorted((a, b) => a.localeCompare(b));

  const fullFeatureSpecs = buildFullRidgeFeatureSpecs(selectedTags);
  const featureNames = fullFeatureSpecs.map((s) => s.name);
  const signConstraints = fullFeatureSpecs.map((s) => s.signConstraint);
  const featureSpecHash = computeFeatureSpecHash(fullFeatureSpecs);

  // Franchise-grouped snake fold assignment across entire transfer pool (zero franchise leakage)
  const byFranchise = new Map<string, number[]>();
  for (let i = 0; i < pool.length; i++) {
    const fk = pool[i]!.franchiseKey;
    const arr = byFranchise.get(fk) ?? [];
    arr.push(i);
    byFranchise.set(fk, arr);
  }
  const targetGroups = [...byFranchise.entries()]
    .filter(([, idxs]) => idxs.some((i) => pool[i]!.isTargetEnvelope))
    .map(([fk, idxs]) => {
      const tIdxs = idxs.filter((i) => pool[i]!.isTargetEnvelope);
      const meanY = tIdxs.reduce((s, i) => s + pool[i]!.actualBggRating, 0) / tIdxs.length;
      return { fk, idxs, meanY };
    })
    .toSorted((a, b) => a.meanY - b.meanY || a.fk.localeCompare(b.fk));
  const auxGroups = [...byFranchise.entries()]
    .filter(([, idxs]) => !idxs.some((i) => pool[i]!.isTargetEnvelope))
    .map(([fk, idxs]) => ({
      fk,
      idxs,
      meanY: idxs.reduce((s, i) => s + pool[i]!.actualBggRating, 0) / idxs.length,
    }))
    .toSorted((a, b) => a.meanY - b.meanY || a.fk.localeCompare(b.fk));

  const poolFoldOf = Array.from<number>({ length: pool.length }).fill(0);
  const assignSnake = (groups: typeof targetGroups): void => {
    for (let g = 0; g < groups.length; g++) {
      const blk = Math.floor(g / kFolds);
      const off = g % kFolds;
      const f = blk % 2 === 0 ? off : kFolds - 1 - off;
      for (const idx of groups[g]!.idxs) poolFoldOf[idx] = f;
    }
  };
  assignSnake(targetGroups);
  assignSnake(auxGroups);

  const foldOf = targetPoolIndices.map((pi) => poolFoldOf[pi]!);
  const actuals = corpus.map((r) => r.actualBggRating);
  const weights = corpus.map((r) => r.sampleWeight);

  const tagsVecPool = pool.map((r) => selectedTags.map((t) => (r.exAnteTags.has(t) ? 1 : 0)));
  const empArrivalMap = params.combinedAnalysis.empiricalArrivalSharesByGameId;
  const defaultUniformArrival = [0.14, 0.2, 0.19, 0.25, 0.12, 0.1];

  const oofNull = Array.from<number>({ length: n }).fill(0);
  const oofSignRidgeNoHalo = Array.from<number>({ length: n }).fill(0);
  const oofSignRidgeWithHalo = Array.from<number>({ length: n }).fill(0);
  const oofResidGbdt = Array.from<number>({ length: n }).fill(0);
  const oofXtTarget: number[][] = Array.from({ length: n }, () => []);

  const auxTransferWeight = 0.72;
  const denseLen = CQR_V3_DENSE_FEATURE_SPECS.length;
  // Group-adaptive L2 penalties: lighter shrinkage (55) on 76 dense structural features, strong shrinkage (240) on 140 sparse binary tags
  const ridgeLambdas = fullFeatureSpecs.map((s) => (s.name.startsWith('tag:') ? 240.0 : 55.0));

  for (let fold = 0; fold < kFolds; fold++) {
    const trPool: number[] = [];
    for (let i = 0; i < pool.length; i++) {
      if (poolFoldOf[i] !== fold) trPool.push(i);
    }
    const teTargetLocal: number[] = [];
    const trTargetLocal: number[] = [];
    for (let tPos = 0; tPos < n; tPos++) {
      if (foldOf[tPos] === fold) teTargetLocal.push(tPos);
      else trTargetLocal.push(tPos);
    }

    const trTY = trTargetLocal.map((i) => actuals[i]!);
    const trTW = trTargetLocal.map((i) => weights[i]!);
    const meanTrain =
      trTY.reduce((acc, y, idx) => acc + y * trTW[idx]!, 0) /
      Math.max(
        1e-9,
        trTW.reduce((a, b) => a + b, 0),
      );

    const haloFn = buildLofoCreatorHalo3Computer(pool, trPool);
    const buildDense76 = (pi: number, withHalo: boolean): number[] => {
      const r = pool[pi]!;
      return assembleDense76Vector(
        {
          design: r.design,
          selection: r.selection,
          seatCurve18: r.seatCurve18,
          graphAndTime6: r.graphAndTime6,
          creatorHalo3: withHalo ? haloFn(pi) : [0, 0, 0],
        },
        r.yearPublished,
        r.minAge,
      );
    };

    const trDense76Halo: number[][] = [];
    const trXNoHalo: number[][] = [];
    const trXWithHalo: number[][] = [];
    const trYPool: number[] = [];
    const trWPool: number[] = [];

    for (const pi of trPool) {
      const dNo = buildDense76(pi, false);
      const dHa = buildDense76(pi, true);
      trDense76Halo.push(dHa);
      trXNoHalo.push([...dNo, ...tagsVecPool[pi]!]);
      trXWithHalo.push([...dHa, ...tagsVecPool[pi]!]);
      trYPool.push(pool[pi]!.actualBggRating);
      trWPool.push(pool[pi]!.sampleWeight * (pool[pi]!.isTargetEnvelope ? 1.0 : auxTransferWeight));
    }

    const arrTrIndices: number[] = [];
    for (let k = 0; k < trPool.length; k++) {
      if (empArrivalMap.has(pool[trPool[k]!]!.id)) arrTrIndices.push(k);
    }
    const arrivalHeads: SerializedRidgeWeights[] =
      arrTrIndices.length >= 20
        ? Array.from({ length: 6 }, (_, c) =>
            serializeRidge(
              fitSignConstrainedWeightedRidge(
                arrTrIndices.map((k) => trDense76Halo[k]!),
                arrTrIndices.map((k) => empArrivalMap.get(pool[trPool[k]!]!.id)![c]!),
                arrTrIndices.map((k) => trWPool[k]!),
                40.0,
              ),
            ),
          )
        : Array.from({ length: 6 }, (_, c) => ({
            intercept: defaultUniformArrival[c]!,
            means: Array.from<number>({ length: denseLen }).fill(0),
            sds: Array.from<number>({ length: denseLen }).fill(1),
            betaStd: Array.from<number>({ length: denseLen }).fill(0),
          }));

    const mRidgeNoHalo = serializeRidge(
      fitSignConstrainedWeightedRidge(trXNoHalo, trYPool, trWPool, ridgeLambdas, signConstraints),
    );
    const mRidgeHalo = serializeRidge(
      fitSignConstrainedWeightedRidge(trXWithHalo, trYPool, trWPool, ridgeLambdas, signConstraints),
    );

    const trResiduals: number[] = [];
    const trXt: number[][] = [];
    for (let k = 0; k < trPool.length; k++) {
      const rPred = predictRidgeChecked(mRidgeHalo, trXWithHalo[k]!);
      const arr6 = predictVoterArrivalShares6(arrivalHeads, trDense76Halo[k]!);
      trResiduals.push(trYPool[k]! - rPred);
      trXt.push([rPred, ...trDense76Halo[k]!, ...arr6]);
    }

    const residGbdt = fitFlatHistogramGbdtEnsemble({
      xs: trXt,
      ys: trResiduals,
      ws: trWPool,
      nBags,
      baseSeed: 0x9100_0000 + fold * 997,
    });

    for (const tPos of teTargetLocal) {
      const pi = targetPoolIndices[tPos]!;
      oofNull[tPos] = meanTrain;
      const dNo = buildDense76(pi, false);
      const dHa = buildDense76(pi, true);
      oofSignRidgeNoHalo[tPos] = predictRidgeChecked(mRidgeNoHalo, [...dNo, ...tagsVecPool[pi]!]);
      const rPred = predictRidgeChecked(mRidgeHalo, [...dHa, ...tagsVecPool[pi]!]);
      oofSignRidgeWithHalo[tPos] = rPred;
      const arr6 = predictVoterArrivalShares6(arrivalHeads, dHa);
      const xt = [rPred, ...dHa, ...arr6];
      oofXtTarget[tPos] = xt;
      oofResidGbdt[tPos] = predictFlatGbdtEnsemble(residGbdt, xt).mean;
    }
  }

  // Nested out-of-fold residual GBDT weight in [0, 1.35] so 1.0 never clips artificially
  const oofStacked = Array.from<number>({ length: n }).fill(0);
  const foldGammas: number[] = [];
  for (let fold = 0; fold < kFolds; fold++) {
    let bestGamma = 0.85;
    let bestMse = Number.POSITIVE_INFINITY;
    for (let step = 0; step <= 27; step++) {
      const candGamma = step * 0.05;
      let mse = 0;
      let cnt = 0;
      for (let i = 0; i < n; i++) {
        if (foldOf[i] === fold) continue;
        const p = oofSignRidgeWithHalo[i]! + candGamma * oofResidGbdt[i]!;
        const d = p - actuals[i]!;
        mse += weights[i]! * d * d;
        cnt += weights[i]!;
      }
      const sc = mse / Math.max(1e-9, cnt);
      if (sc < bestMse) {
        bestMse = sc;
        bestGamma = candGamma;
      }
    }
    foldGammas.push(bestGamma);
    for (let i = 0; i < n; i++) {
      if (foldOf[i] === fold) {
        oofStacked[i] = oofSignRidgeWithHalo[i]! + bestGamma * oofResidGbdt[i]!;
      }
    }
  }
  const residualGbdtWeight = round4(
    foldGammas.reduce((a, b) => a + b, 0) / Math.max(1, foldGammas.length),
  );

  // Fit strictly out-of-fold residual-centered quantile heads on `r_i = y_i - oofStacked_i`
  const oofStackedResiduals = actuals.map((y, i) => y - oofStacked[i]!);
  const oofR05 = Array.from<number>({ length: n }).fill(0);
  const oofR10 = Array.from<number>({ length: n }).fill(0);
  const oofR50 = Array.from<number>({ length: n }).fill(0);
  const oofR90 = Array.from<number>({ length: n }).fill(0);
  const oofR95 = Array.from<number>({ length: n }).fill(0);

  for (let fold = 0; fold < kFolds; fold++) {
    const trIdx: number[] = [];
    const teIdx: number[] = [];
    for (let i = 0; i < n; i++) {
      if (foldOf[i] === fold) teIdx.push(i);
      else trIdx.push(i);
    }
    const trXt = trIdx.map((i) => oofXtTarget[i]!);
    const trRes = trIdx.map((i) => oofStackedResiduals[i]!);
    const trW = trIdx.map((i) => weights[i]!);

    const q05 = fitResidualQuantileHead({
      xt: trXt,
      residualYs: trRes,
      ws: trW,
      tau: 0.05,
      nQuantileBags,
      seed: 0x2010_0000 + fold * 1009,
    });
    const q10 = fitResidualQuantileHead({
      xt: trXt,
      residualYs: trRes,
      ws: trW,
      tau: 0.1,
      nQuantileBags,
      seed: 0x3010_0000 + fold * 1013,
    });
    const q50 = fitResidualQuantileHead({
      xt: trXt,
      residualYs: trRes,
      ws: trW,
      tau: 0.5,
      nQuantileBags,
      seed: 0x3500_0000 + fold * 1017,
    });
    const q90 = fitResidualQuantileHead({
      xt: trXt,
      residualYs: trRes,
      ws: trW,
      tau: 0.9,
      nQuantileBags,
      seed: 0x4010_0000 + fold * 1019,
    });
    const q95 = fitResidualQuantileHead({
      xt: trXt,
      residualYs: trRes,
      ws: trW,
      tau: 0.95,
      nQuantileBags,
      seed: 0x5010_0000 + fold * 1021,
    });

    for (const ti of teIdx) {
      const xt = oofXtTarget[ti]!;
      const r50 = clamp(predictResidualQuantileHead(q50, xt), -0.35, 0.35);
      const r10 = Math.min(predictResidualQuantileHead(q10, xt), r50 - 0.08);
      const r90 = Math.max(predictResidualQuantileHead(q90, xt), r50 + 0.08);
      const r05 = Math.min(predictResidualQuantileHead(q05, xt), r10 - 0.04);
      const r95 = Math.max(predictResidualQuantileHead(q95, xt), r90 + 0.04);
      oofR50[ti] = r50;
      oofR10[ti] = r10;
      oofR90[ti] = r90;
      oofR05[ti] = r05;
      oofR95[ti] = r95;
    }
  }

  const oofQ10 = oofStacked.map((mu, i) => mu + oofR10[i]!);
  const oofQ90 = oofStacked.map((mu, i) => mu + oofR90[i]!);
  const oofQ05 = oofStacked.map((mu, i) => mu + oofR05[i]!);
  const oofQ95 = oofStacked.map((mu, i) => mu + oofR95[i]!);

  const oofLo80 = Array.from<number>({ length: n }).fill(0);
  const oofHi80 = Array.from<number>({ length: n }).fill(0);
  const oofLo90 = Array.from<number>({ length: n }).fill(0);
  const oofHi90 = Array.from<number>({ length: n }).fill(0);

  for (let fold = 0; fold < kFolds; fold++) {
    const scores80: number[] = [];
    const scores90: number[] = [];
    for (let i = 0; i < n; i++) {
      if (foldOf[i] === fold) continue;
      const y = actuals[i]!;
      scores80.push(Math.max(oofQ10[i]! - y, y - oofQ90[i]!));
      scores90.push(Math.max(oofQ05[i]! - y, y - oofQ95[i]!));
    }
    scores80.sort((a, b) => a - b);
    scores90.sort((a, b) => a - b);
    const pad80 =
      scores80[
        Math.min(scores80.length - 1, Math.max(0, Math.ceil((scores80.length + 1) * 0.8) - 1))
      ]!;
    const pad90 =
      scores90[
        Math.min(scores90.length - 1, Math.max(0, Math.ceil((scores90.length + 1) * 0.9) - 1))
      ]!;
    for (let i = 0; i < n; i++) {
      if (foldOf[i] !== fold) continue;
      oofLo80[i] = oofQ10[i]! - pad80;
      oofHi80[i] = oofQ90[i]! + pad80;
      oofLo90[i] = oofQ05[i]! - pad90;
      oofHi90[i] = oofQ95[i]! + pad90;
    }
  }

  const allScores80 = actuals
    .map((y, i) => Math.max(oofQ10[i]! - y, y - oofQ90[i]!))
    .toSorted((a, b) => a - b);
  const allScores90 = actuals
    .map((y, i) => Math.max(oofQ05[i]! - y, y - oofQ95[i]!))
    .toSorted((a, b) => a - b);
  const cqrPad80Pts = round4(
    allScores80[Math.min(n - 1, Math.max(0, Math.ceil((n + 1) * 0.8) - 1))] ?? 0,
  );
  const cqrPad90Pts = round4(
    allScores90[Math.min(n - 1, Math.max(0, Math.ceil((n + 1) * 0.9) - 1))] ?? 0,
  );

  // Post-launch review oracle fitted properly on RESIDUALS (`y - oofStacked`) with empirical mean imputation (not 0!)
  let postLaunchReviewResidualOracle: CqrCvBenchmarkMetrics | undefined;
  const aspectRatesMap = params.combinedAnalysis.empiricalAspectRatesByGameId;
  if (aspectRatesMap.size >= Math.floor(0.5 * n)) {
    const globalRates = params.combinedAnalysis.coefficients.map((c) => c.empiricalRate);
    const aspectVecs = corpus.map((r) => aspectRatesMap.get(r.id) ?? globalRates);
    const oofPostLaunch = Array.from<number>({ length: n }).fill(0);
    for (let fold = 0; fold < kFolds; fold++) {
      const trI = corpus.map((_, i) => i).filter((i) => foldOf[i] !== fold);
      const mRev = serializeRidge(
        fitSignConstrainedWeightedRidge(
          trI.map((i) => aspectVecs[i]!),
          trI.map((i) => oofStackedResiduals[i]!),
          trI.map((i) => weights[i]!),
          18.0,
          [-1, -1, -1, -1, -1, 1, 1, 1],
        ),
      );
      for (let i = 0; i < n; i++) {
        if (foldOf[i] === fold) {
          oofPostLaunch[i] = oofStacked[i]! + predictRidgeChecked(mRev, aspectVecs[i]!);
        }
      }
    }
    postLaunchReviewResidualOracle = summarizePredictions(
      'Oracle_PostLaunch_Residual_1078_Reviews',
      'Post-launch diagnostic ceiling adding sign-constrained 1,078-game empirical text review aspect rates onto OOF CQR v3 residuals',
      oofPostLaunch,
      actuals,
    );
  }

  const evalCoverage = (sliceId: string, mask: readonly number[]): CqrCoverageSliceMetrics => {
    let hit80 = 0;
    let hit90 = 0;
    let w80 = 0;
    let w90 = 0;
    for (const i of mask) {
      const y = actuals[i]!;
      if (y >= oofLo80[i]! && y <= oofHi80[i]!) hit80++;
      if (y >= oofLo90[i]! && y <= oofHi90[i]!) hit90++;
      w80 += oofHi80[i]! - oofLo80[i]!;
      w90 += oofHi90[i]! - oofLo90[i]!;
    }
    const d = Math.max(1, mask.length);
    return {
      sliceId,
      nGames: mask.length,
      target80CoveragePct: round4((100 * hit80) / d),
      mean80WidthPts: round4(w80 / d),
      target90CoveragePct: round4((100 * hit90) / d),
      mean90WidthPts: round4(w90 / d),
    };
  };

  const allIdx = Array.from({ length: n }, (_, i) => i);
  const standaloneCompIdx = allIdx.filter(
    (i) =>
      corpus[i]!.selection.isPureCoop === 0 &&
      corpus[i]!.selection.isSequelOrCollector === 0 &&
      corpus[i]!.selection.isCollectibleOrLcg === 0 &&
      corpus[i]!.selection.isMetaSystemUmbrella === 0,
  );
  const conformalCoverageAudit: CqrCoverageSliceMetrics[] = [
    evalCoverage('All_Calibration_Games', allIdx),
    evalCoverage('Standalone_Competitive_Only', standaloneCompIdx),
    evalCoverage(
      'Outcome_Selected_Y_7.50_Plus',
      allIdx.filter((i) => actuals[i]! >= 7.5),
    ),
    evalCoverage(
      'Outcome_Selected_Y_Below_6.50',
      allIdx.filter((i) => actuals[i]! < 6.5),
    ),
  ];

  // Fit final full-pool CQR v3 models (still strictly LOFO on creator halos!)
  const allPoolIdx = Array.from({ length: pool.length }, (_, i) => i);
  const fullHaloFn = buildLofoCreatorHalo3Computer(pool, allPoolIdx);
  const fullDense76Pool: number[][] = [];
  const fullXPool: number[][] = [];
  const fullYPool: number[] = [];
  const fullWPool: number[] = [];

  for (let pi = 0; pi < pool.length; pi++) {
    const r = pool[pi]!;
    const d76 = assembleDense76Vector(
      {
        design: r.design,
        selection: r.selection,
        seatCurve18: r.seatCurve18,
        graphAndTime6: r.graphAndTime6,
        creatorHalo3: fullHaloFn(pi),
      },
      r.yearPublished,
      r.minAge,
    );
    fullDense76Pool.push(d76);
    fullXPool.push([...d76, ...tagsVecPool[pi]!]);
    fullYPool.push(r.actualBggRating);
    fullWPool.push(r.sampleWeight * (r.isTargetEnvelope ? 1.0 : auxTransferWeight));
  }

  const fullArrIdx = allPoolIdx.filter((pi) => empArrivalMap.has(pool[pi]!.id));
  const voterArrivalHeads: SerializedRidgeWeights[] =
    fullArrIdx.length >= 20
      ? Array.from({ length: 6 }, (_, c) =>
          serializeRidge(
            fitSignConstrainedWeightedRidge(
              fullArrIdx.map((pi) => fullDense76Pool[pi]!),
              fullArrIdx.map((pi) => empArrivalMap.get(pool[pi]!.id)![c]!),
              fullArrIdx.map((pi) => fullWPool[pi]!),
              40.0,
            ),
          ),
        )
      : Array.from({ length: 6 }, (_, c) => ({
          intercept: defaultUniformArrival[c]!,
          means: Array.from<number>({ length: denseLen }).fill(0),
          sds: Array.from<number>({ length: denseLen }).fill(1),
          betaStd: Array.from<number>({ length: denseLen }).fill(0),
        }));

  const fullMultRidge = serializeRidge(
    fitSignConstrainedWeightedRidge(fullXPool, fullYPool, fullWPool, ridgeLambdas, signConstraints),
  );

  const fullResiduals: number[] = [];
  const fullXtPool: number[][] = [];
  for (let pi = 0; pi < pool.length; pi++) {
    const rPred = predictRidgeChecked(fullMultRidge, fullXPool[pi]!);
    const arr6 = predictVoterArrivalShares6(voterArrivalHeads, fullDense76Pool[pi]!);
    fullResiduals.push(fullYPool[pi]! - rPred);
    fullXtPool.push([rPred, ...fullDense76Pool[pi]!, ...arr6]);
  }

  const fullResidualGbdt = fitFlatHistogramGbdtEnsemble({
    xs: fullXtPool,
    ys: fullResiduals,
    ws: fullWPool,
    nBags,
    baseSeed: 0x5eed_cafe,
  });

  const residualQ05Head = fitResidualQuantileHead({
    xt: oofXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.05,
    nQuantileBags,
    seed: 0x6105_cafe,
  });
  const residualQ10Head = fitResidualQuantileHead({
    xt: oofXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.1,
    nQuantileBags,
    seed: 0x6110_cafe,
  });
  const residualQ50Head = fitResidualQuantileHead({
    xt: oofXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.5,
    nQuantileBags,
    seed: 0x6150_cafe,
  });
  const residualQ90Head = fitResidualQuantileHead({
    xt: oofXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.9,
    nQuantileBags,
    seed: 0x6190_cafe,
  });
  const residualQ95Head = fitResidualQuantileHead({
    xt: oofXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.95,
    nQuantileBags,
    seed: 0x6195_cafe,
  });

  const fullStddevRidge = serializeRidge(
    fitSignConstrainedWeightedRidge(
      oofXtTarget,
      corpus.map((r) => r.actualVoterStddev),
      weights,
      30.0,
    ),
  );
  const fullChurnRidge = serializeRidge(
    fitSignConstrainedWeightedRidge(
      oofXtTarget,
      corpus.map((r) => r.actualChurnRate),
      weights,
      35.0,
    ),
  );

  const groupedCvBenchmarks: CqrCvBenchmarkMetrics[] = [
    summarizePredictions('M0_Null_GrandMean', 'Fold training grand mean', oofNull, actuals),
    summarizePredictions(
      'M1_CQR_v3_SignConstrained_Ridge_NoHalo',
      `Sign-constrained Ridge across ${String(pool.length)} games + de-confounded 18-dim seat curve + ${String(selectedTags.length)} ex-ante tags (no creator halo)`,
      oofSignRidgeNoHalo,
      actuals,
    ),
    summarizePredictions(
      'M2_CQR_v3_SignConstrained_Ridge_With_LOFO_Halo',
      'M1 + zero-centered LOFO Designer/Publisher/Artist EB halo & early-honeymoon scarcity control',
      oofSignRidgeWithHalo,
      actuals,
    ),
    summarizePredictions(
      'M3_CQR_v3_Full_FlatResidualGBDT_Stack',
      `Production CQR v3: Sign-constrained Ridge + ${residualGbdtWeight.toFixed(2)} * ${String(nBags)}-bag Flat Preorder Residual GBDT + 5-knot residual CQR`,
      oofStacked,
      actuals,
    ),
  ];

  const prodBench = groupedCvBenchmarks[groupedCvBenchmarks.length - 1]!;
  const allCov = conformalCoverageAudit[0]!;

  const candidateModel: SerializedBggCqrModelV3 = {
    version: 3,
    generatedAt,
    featureSpecHash,
    featureNames,
    corpusSize: n,
    transferCatalogSize: pool.length,
    standaloneCompetitiveCount: standaloneCompIdx.length,
    cvPearsonR: prodBench.pearsonR,
    cvSpearmanRho: prodBench.spearmanRho,
    cvRSquared: prodBench.rSquared,
    cvMae: prodBench.mae,
    cvRmse: prodBench.rmse,
    oofCoverage80Pct: allCov.target80CoveragePct,
    oofCoverage90Pct: allCov.target90CoveragePct,
    residualGbdtWeight,
    cqrPad80Pts,
    cqrPad90Pts,
    selectedTags,
    voterArrivalHeads,
    withinGameReviewModel: params.combinedAnalysis.withinGameReviewModel,
    fullMultRidge,
    fullResidualGbdt,
    residualQ05Head,
    residualQ10Head,
    residualQ50Head,
    residualQ90Head,
    residualQ95Head,
    fullStddevRidge,
    fullChurnRidge,
  };

  // Self-verify contract & monotonicity sign constraints before returning!
  const validated = parseAndValidateCqrModelV3(candidateModel);
  if (!validated.ok) {
    throw new Error(`Trained CQR v3 model failed self-validation: ${validated.error}`);
  }

  const outOfFoldPredsById = new Map<number, number>();
  for (let i = 0; i < n; i++) {
    outOfFoldPredsById.set(corpus[i]!.id, round4(oofStacked[i]!));
  }

  return {
    model: validated.value,
    report: {
      generatedAt,
      corpusSize: n,
      transferCatalogSize: pool.length,
      distinctFranchises: targetGroups.length,
      standaloneCompetitiveCount: standaloneCompIdx.length,
      selectedTagsCount: selectedTags.length,
      clusteredRepeatUsers: params.combinedAnalysis.clusteredRepeatUsers,
      targetGamesWithComments: params.combinedAnalysis.targetGamesWithComments,
      residualGbdtWeight,
      cqrPad80Pts,
      cqrPad90Pts,
      groupedCvBenchmarks,
      ...(postLaunchReviewResidualOracle ? { postLaunchReviewResidualOracle } : {}),
      conformalCoverageAudit,
    },
    outOfFoldPredsById,
  };
}
