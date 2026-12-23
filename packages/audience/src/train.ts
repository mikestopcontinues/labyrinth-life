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
import type { ComparableGameRow, CqrCorpusSummary } from './study';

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

export interface UserRatingTriple {
  readonly uIdx: number;
  readonly gameId: number;
  readonly r: number;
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

const EXEC_ASPECT_SIGNS: Readonly<Record<ExecAspectKey, SignConstraint>> = {
  ap_downtime: -1,
  chaos_random: -1,
  rule_clutter: -1,
  flat_toothless: -1,
  take_that_mean: -1,
  visual_praise: 1,
  agency_combo: 1,
  good_chaos_fun: 1,
};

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
  readonly userRatingTriples: readonly UserRatingTriple[];
  readonly targetGamesWithComments: number;
  readonly clusteredRepeatUsers: number;
}

export type CombinedReviewAnalysisResult =
  | { readonly ok: true; readonly value: CombinedReviewAndBipartiteAnalysis }
  | { readonly ok: false; readonly error: string };

/**
 * Computes bipartite 6-cohort user arrival shares strictly over a given pool subset
 * (e.g., `trPool` inside a CV fold so zero validation-fold ratings or outcomes leak).
 */
export function computeBipartiteArrivalSharesForSubset(
  userRatingTriples: readonly UserRatingTriple[],
  poolSubset: readonly BggTransferPoolRecordV3[],
): {
  readonly empiricalArrivalSharesByGameId: ReadonlyMap<number, readonly number[]>;
  readonly clusteredRepeatUsers: number;
} {
  const subsetById = new Map<number, BggTransferPoolRecordV3>(poolSubset.map((g) => [g.id, g]));
  const gameTasteAxes = new Map<
    number,
    readonly [number, number, number, number, number, number]
  >();
  for (const g of poolSubset) {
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

  const byUser = new Map<number, Array<{ readonly g: number; readonly r: number }>>();
  for (const tr of userRatingTriples) {
    if (!subsetById.has(tr.gameId)) continue;
    let list = byUser.get(tr.uIdx);
    if (!list) {
      list = [];
      byUser.set(tr.uIdx, list);
    }
    list.push({ g: tr.gameId, r: tr.r });
  }

  const perGameCohortCounts = new Map<number, [number, number, number, number, number, number]>();
  const globalCohortCounts = [0, 0, 0, 0, 0, 0];
  let clusteredRepeatUsers = 0;

  for (const ratings of byUser.values()) {
    if (ratings.length < 4) continue;
    clusteredRepeatUsers++;
    let sumDelta = 0;
    for (const item of ratings) {
      sumDelta += item.r - subsetById.get(item.g)!.actualBggRating;
    }
    const userMeanDelta = sumDelta / ratings.length;

    const scores = [0, 0, 0, 0, 0, 0];
    for (const item of ratings) {
      const twoWayDelta = item.r - subsetById.get(item.g)!.actualBggRating - userMeanDelta;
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

  return { empiricalArrivalSharesByGameId, clusteredRepeatUsers };
}

/**
 * Fits the within-game fixed-effects OLS absorbing game fixed effects via exact Frisch-Waugh-Lovell
 * centering of BOTH ratings (`r_gi - r_bar_g`) and aspect indicators (`X_gij - X_bar_gj`) within each
 * game's comment sample, with Liang-Zeger game-clustered sandwich standard errors.
 * Rejects empty/insufficient comment streams instead of emitting synthetic fallback statistics.
 */
export function fitCombinedReviewAndBipartiteArrival(params: {
  readonly reviewRows: Iterable<RawBggReviewRow>;
  readonly transferPool: readonly BggTransferPoolRecordV3[];
  readonly minSubstantiveComments?: number;
}): CombinedReviewAnalysisResult {
  const poolById = new Map<number, BggTransferPoolRecordV3>(
    params.transferPool.map((g) => [g.id, g]),
  );
  const minComments = params.minSubstantiveComments ?? 25;

  const seenGameUser = new Set<string>();
  const userIndexByName = new Map<string, number>();
  const userRatingTriples: UserRatingTriple[] = [];
  const commentsByGame = new Map<number, Array<{ readonly r: number; readonly mask: number }>>();
  const mentions = Array.from<number>({ length: EXEC_ASPECT_ORDER.length }).fill(0);
  const perGameAspectCnt = new Map<number, number[]>();
  let totalRatingsDemeaned = 0;
  let totalSubstantiveComments = 0;

  for (const row of params.reviewRows) {
    const uKey = row.u.trim().toLowerCase();
    if (uKey.length > 0) {
      const gu = `${String(row.g)}:${uKey}`;
      if (seenGameUser.has(gu)) continue;
      seenGameUser.add(gu);

      if (poolById.has(row.g)) {
        let uIdx = userIndexByName.get(uKey);
        if (uIdx === undefined) {
          uIdx = userIndexByName.size;
          userIndexByName.set(uKey, uIdx);
        }
        userRatingTriples.push({ uIdx, gameId: row.g, r: row.r });
      }
    }

    totalRatingsDemeaned++;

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
      let gList = commentsByGame.get(row.g);
      if (!gList) {
        gList = [];
        commentsByGame.set(row.g, gList);
      }
      gList.push({ r: row.r, mask });
      totalSubstantiveComments++;
    }
  }

  if (totalSubstantiveComments < minComments) {
    return {
      ok: false,
      error: `Insufficient substantive BGG review comments (${String(totalSubstantiveComments)} < required ${String(minComments)})`,
    };
  }

  // Exact Frisch-Waugh-Lovell within-game centering of BOTH outcomes and aspect indicators (`k = 8`, no global intercept)
  const k = EXEC_ASPECT_ORDER.length;
  const xtx = Array.from({ length: k }, () => Array.from<number>({ length: k }).fill(0));
  const xty = Array.from<number>({ length: k }).fill(0);

  interface CenteredGameBlock {
    readonly rows: ReadonlyArray<{ readonly yTilde: number; readonly xTilde: readonly number[] }>;
  }
  const centeredGames: CenteredGameBlock[] = [];

  for (const gRows of commentsByGame.values()) {
    const ng = gRows.length;
    if (ng < 2) continue;
    let rSum = 0;
    const xMeans = Array.from<number>({ length: k }).fill(0);
    for (const rec of gRows) {
      rSum += rec.r;
      for (let j = 0; j < k; j++) {
        if ((rec.mask & (1 << j)) !== 0) xMeans[j]! += 1;
      }
    }
    const rMean = rSum / ng;
    for (let j = 0; j < k; j++) xMeans[j]! /= ng;

    const blockRows: Array<{ readonly yTilde: number; readonly xTilde: readonly number[] }> = [];
    for (const rec of gRows) {
      const yTilde = rec.r - rMean;
      const xTilde = Array.from(
        { length: k },
        (_, j) => ((rec.mask & (1 << j)) !== 0 ? 1 : 0) - xMeans[j]!,
      );
      blockRows.push({ yTilde, xTilde });
      for (let j = 0; j < k; j++) {
        const xj = xTilde[j]!;
        if (xj === 0) continue;
        xty[j]! += xj * yTilde;
        for (let m = 0; m < k; m++) {
          xtx[j]![m]! += xj * xTilde[m]!;
        }
      }
    }
    centeredGames.push({ rows: blockRows });
  }

  if (centeredGames.length < 2) {
    return {
      ok: false,
      error: `Insufficient multi-comment games for within-game fixed-effects estimation (${String(centeredGames.length)} < 2)`,
    };
  }

  for (let j = 0; j < k; j++) xtx[j]![j]! += 1e-3;
  const inv = invertSymmetricMatrix(xtx);
  const rawBeta = inv.map((row) => row.reduce((acc, val, j) => acc + val * xty[j]!, 0));

  // Enforce domain sign projection on within-game review effects (`<= 0` on friction aspects, `>= 0` on praise)
  const beta = rawBeta.map((b, j) => {
    const sign = EXEC_ASPECT_SIGNS[EXEC_ASPECT_ORDER[j]!];
    if (sign === -1 && b > 0) return 0;
    if (sign === 1 && b < 0) return 0;
    return b;
  });

  // Liang-Zeger game-clustered sandwich covariance `V = (X'X)^-1 * (G/(G-1) * sum_g S_g S_g') * (X'X)^-1`
  const meat = Array.from({ length: k }, () => Array.from<number>({ length: k }).fill(0));
  for (const block of centeredGames) {
    const sg = Array.from<number>({ length: k }).fill(0);
    for (const row of block.rows) {
      let pred = 0;
      for (let j = 0; j < k; j++) pred += row.xTilde[j]! * beta[j]!;
      const err = row.yTilde - pred;
      for (let j = 0; j < k; j++) sg[j]! += row.xTilde[j]! * err;
    }
    for (let a = 0; a < k; a++) {
      for (let b = 0; b < k; b++) {
        meat[a]![b]! += sg[a]! * sg[b]!;
      }
    }
  }
  const gCount = centeredGames.length;
  const dfScale = gCount / Math.max(1, gCount - 1);

  const nComTotal = Math.max(1, totalSubstantiveComments);
  const globalAspectRates = EXEC_ASPECT_ORDER.map((_, j) => mentions[j]! / nComTotal);

  const coefficients: ReviewAspectCoefficient[] = EXEC_ASPECT_ORDER.map((aspect, j) => {
    const b = beta[j]!;
    let vDiag = 0;
    for (let a = 0; a < k; a++) {
      let mDot = 0;
      for (let c = 0; c < k; c++) {
        mDot += meat[a]![c]! * inv[c]![j]!;
      }
      vDiag += inv[j]![a]! * mDot;
    }
    const se = Math.sqrt(Math.max(1e-10, dfScale * vDiag));
    return {
      aspect,
      mentions: mentions[j]!,
      empiricalRate: round4(globalAspectRates[j]!),
      betaPts: round4(b),
      stdErr: round4(se),
      tStat: Math.abs(b) < 1e-12 ? 0 : round4(b / se),
    };
  });

  const empiricalAspectRatesByGameId = new Map<number, readonly number[]>();
  for (const [gid, gRows] of commentsByGame.entries()) {
    const nCom = gRows.length;
    const ac = perGameAspectCnt.get(gid);
    if (!ac || nCom < 3) continue;
    const kPrior = 20;
    empiricalAspectRatesByGameId.set(
      gid,
      ac.map((cnt, j) => round4((cnt + kPrior * globalAspectRates[j]!) / (nCom + kPrior))),
    );
  }

  const fullBipartite = computeBipartiteArrivalSharesForSubset(
    userRatingTriples,
    params.transferPool,
  );

  const betaOf = (key: ExecAspectKey): number => {
    const idx = EXEC_ASPECT_ORDER.indexOf(key);
    return round4(beta[idx] ?? 0);
  };
  const rateOf = (key: ExecAspectKey, fallback: number): number => {
    const idx = EXEC_ASPECT_ORDER.indexOf(key);
    const val = globalAspectRates[idx] ?? fallback;
    return round4(val > 0 ? val : fallback);
  };

  return {
    ok: true,
    value: {
      withinGameReviewModel: {
        totalRatingsDemeaned,
        totalSubstantiveComments,
        apDowntimeBeta: betaOf('ap_downtime'),
        chaosRandomBeta: betaOf('chaos_random'),
        ruleClutterBeta: betaOf('rule_clutter'),
        flatToothlessBeta: betaOf('flat_toothless'),
        takeThatMeanBeta: betaOf('take_that_mean'),
        visualPraiseBeta: betaOf('visual_praise'),
        agencyComboBeta: betaOf('agency_combo'),
        goodChaosFunBeta: betaOf('good_chaos_fun'),
        baselineApRate: round4(clamp(rateOf('ap_downtime', 0.015) * 4.5, 0.04, 0.14)),
        baselineChaosRate: round4(clamp(rateOf('chaos_random', 0.022) * 4.5, 0.06, 0.18)),
        baselineClutterRate: round4(clamp(rateOf('rule_clutter', 0.012) * 4.5, 0.04, 0.14)),
        baselineFlatRate: round4(clamp(rateOf('flat_toothless', 0.008) * 3.5, 0.02, 0.09)),
        baselineMeanTakeThatRate: round4(clamp(rateOf('take_that_mean', 0.028) * 5.0, 0.1, 0.24)),
      },
      coefficients,
      empiricalArrivalSharesByGameId: fullBipartite.empiricalArrivalSharesByGameId,
      empiricalAspectRatesByGameId,
      userRatingTriples,
      targetGamesWithComments: commentsByGame.size,
      clusteredRepeatUsers: fullBipartite.clusteredRepeatUsers,
    },
  };
}

// ============================================================================
// Sign-Constrained Sparse Weighted Ridge + Quantile IRLS + Monotone Flat GBDT
// ============================================================================

export interface FittedRidgeModel {
  readonly intercept: number;
  readonly means: readonly number[];
  readonly sds: readonly number[];
  readonly betaStd: readonly number[];
  readonly rawSlopes: readonly number[];
}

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

function conformalOrderStatistic(scores: readonly number[], coverageLevel: number): number {
  if (scores.length === 0) return 0;
  const sorted = [...scores].toSorted((a, b) => a - b);
  const rankIdx = Math.min(
    sorted.length - 1,
    Math.max(0, Math.ceil((sorted.length + 1) * clamp01(coverageLevel)) - 1),
  );
  return sorted[rankIdx]!;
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

function hashStringFnv1a(text: string): number {
  let h = 0x811c_9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x0100_0193) >>> 0;
  }
  return h >>> 0;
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
  readonly monotoneConstraints?: readonly SignConstraint[];
  readonly minBound: number;
  readonly maxBound: number;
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
    monotoneConstraints,
    minBound,
    maxBound,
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

  const clampLeaf = (rawVal: number): number => {
    const bounded = clamp(rawVal, minBound, maxBound);
    const r = round4(bounded);
    return clamp(Object.is(r, -0) ? 0 : r, minBound, maxBound);
  };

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
      return clampLeaf(shrink * weightedQuantile(vals, ws, params.quantileTau));
    }
    return clampLeaf(totalWG / (totalW + l2LeafReg));
  };

  if (depth >= maxDepth || count < 2 * minSamplesLeaf || maxBound - minBound < 1e-6) {
    return { kind: 'leaf', value: computeLeaf() };
  }

  const parentGain = (totalWG * totalWG) / (totalW + l2LeafReg);
  let bestGain = 0;
  let bestFeat = -1;
  let bestBin = -1;
  let bestThresh = 0;
  let bestLeftVal = 0;
  let bestRightVal = 0;

  const binW = new Float64Array(32);
  const binWG = new Float64Array(32);
  const binCnt = new Int32Array(32);

  for (const fIdx of params.candidateFeatures) {
    const threshs = thresholdsByCol[fIdx]!;
    const nBins = threshs.length + 1;
    if (nBins <= 1) continue;
    const mc = monotoneConstraints?.[fIdx] ?? 0;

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

      const candLeft = clampLeaf(leftWG / (leftW + l2LeafReg));
      const candRight = clampLeaf(rightWG / (rightW + l2LeafReg));
      if (mc === 1 && candLeft > candRight) continue;
      if (mc === -1 && candLeft < candRight) continue;

      const gain =
        (leftWG * leftWG) / (leftW + l2LeafReg) +
        (rightWG * rightWG) / (rightW + l2LeafReg) -
        parentGain;
      if (gain > bestGain + 1e-6) {
        bestGain = gain;
        bestFeat = fIdx;
        bestBin = b;
        bestThresh = threshs[b]!;
        bestLeftVal = candLeft;
        bestRightVal = candRight;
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

  const bestMc = monotoneConstraints?.[bestFeat] ?? 0;
  const mid = clampLeaf(0.5 * (bestLeftVal + bestRightVal));
  const leftMin = bestMc === -1 ? mid : minBound;
  const leftMax = bestMc === 1 ? mid : maxBound;
  const rightMin = bestMc === 1 ? mid : minBound;
  const rightMax = bestMc === -1 ? mid : maxBound;

  return {
    kind: 'split',
    featureIdx: bestFeat,
    threshold: bestThresh,
    left: buildHistogramTree({
      ...params,
      indices: leftIdx,
      minBound: leftMin,
      maxBound: leftMax,
      depth: depth + 1,
    }),
    right: buildHistogramTree({
      ...params,
      indices: rightIdx,
      minBound: rightMin,
      maxBound: rightMax,
      depth: depth + 1,
    }),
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
    nodeRight.push(0);
    nodeVal.push(round4(node.threshold));
    emitNode(node.left);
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
  readonly monotoneConstraints?: readonly SignConstraint[];
  readonly maxFeatureIdx?: number;
  readonly nTrees?: number;
  readonly maxDepth?: number;
  readonly learningRate?: number;
}): FlatGbdtEnsemble {
  const { xs, ys, ws, nBags, baseSeed, quantileTau } = params;
  const n = xs.length;
  const p = xs[0]?.length ?? 0;
  const allowedCols = Math.min(p, params.maxFeatureIdx ?? p);
  const { binMatrix, thresholdsByCol, nCols } = precomputeHistogramBins(xs, 28);
  const bagRng = makeMulberry32(baseSeed);
  const allFeatIdx = Array.from({ length: allowedCols }, (_, j) => j);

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
        monotoneConstraints: params.monotoneConstraints,
        minBound: -10.0,
        maxBound: 10.0,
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
// LOFO Creator Halo + Hermetically Zero-Leakage Franchise K-Fold Audit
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
  readonly conditioningBasis: string;
  readonly nGames: number;
  readonly target80CoveragePct: number;
  readonly lower10MissPct: number;
  readonly upper90MissPct: number;
  readonly mean80WidthPts: number;
  readonly target90CoveragePct: number;
  readonly lower05MissPct: number;
  readonly upper95MissPct: number;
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
  readonly cqrPadLo10Pts: number;
  readonly cqrPadHi90Pts: number;
  readonly cqrPadLo05Pts: number;
  readonly cqrPadHi95Pts: number;
  readonly corpusSummary: CqrCorpusSummary;
  readonly groupedCvBenchmarks: readonly CqrCvBenchmarkMetrics[];
  readonly postLaunchReviewResidualOracle?: CqrCvBenchmarkMetrics;
  readonly conformalCoverageAudit: readonly CqrCoverageSliceMetrics[];
}

export type CqrV3TrainingResult =
  | {
      readonly ok: true;
      readonly model: SerializedBggCqrModelV3;
      readonly report: CqrV3TrainingReport;
      readonly outOfFoldPredsById: ReadonlyMap<number, number>;
      readonly foldOfTargetIndex: readonly number[];
    }
  | { readonly ok: false; readonly error: string };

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

function selectTagsForPoolSubset(
  pool: readonly BggTransferPoolRecordV3[],
  indices: readonly number[],
): string[] {
  const poolTagFreq = new Map<string, number>();
  const targetTagFreq = new Map<string, number>();
  for (const idx of indices) {
    const rec = pool[idx]!;
    const isT = rec.isTargetEnvelope;
    for (const tg of rec.exAnteTags) {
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
  return [...mandatoryTags, ...frequentTags].toSorted((a, b) => a.localeCompare(b));
}

export function trainAndAuditBggCqrV3(params: {
  readonly transferPool: readonly BggTransferPoolRecordV3[];
  readonly combinedAnalysis: CombinedReviewAndBipartiteAnalysis;
  readonly totalCatalogRows?: number;
  readonly kFolds?: number;
  readonly nBags?: number;
  readonly nQuantileBags?: number;
  readonly generatedAt?: string;
}): CqrV3TrainingResult {
  const pool = params.transferPool;
  const kFolds = Math.max(3, params.kFolds ?? 10);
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
    return {
      ok: false,
      error: `Target calibration corpus too small (${String(n)} games; need >= 24).`,
    };
  }

  // 100% Y-free franchise-grouped snake fold assignment (stratified ONLY by ex-ante weight bucket & FNV-1a franchise hash)
  const byFranchise = new Map<string, number[]>();
  for (let i = 0; i < pool.length; i++) {
    const fk = pool[i]!.franchiseKey;
    const arr = byFranchise.get(fk) ?? [];
    arr.push(i);
    byFranchise.set(fk, arr);
  }
  const buildYFreeGroups = (wantTarget: boolean) =>
    [...byFranchise.entries()]
      .filter(([, idxs]) => idxs.some((i) => pool[i]!.isTargetEnvelope) === wantTarget)
      .map(([fk, idxs]) => {
        const sub = wantTarget ? idxs.filter((i) => pool[i]!.isTargetEnvelope) : idxs;
        const meanWeightBucket = Math.round(
          (sub.reduce((s, i) => s + pool[i]!.design.weight, 0) / sub.length) * 4,
        );
        return { fk, idxs, meanWeightBucket, fkHash: hashStringFnv1a(fk) };
      })
      .toSorted(
        (a, b) =>
          a.meanWeightBucket - b.meanWeightBucket ||
          a.fkHash - b.fkHash ||
          a.fk.localeCompare(b.fk),
      );

  const targetGroups = buildYFreeGroups(true);
  const auxGroups = buildYFreeGroups(false);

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

  const defaultUniformArrival = [0.14, 0.2, 0.19, 0.25, 0.12, 0.1];
  const auxTransferWeight = 0.72;
  const denseLen = CQR_V3_DENSE_FEATURE_SPECS.length;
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
  const residualMaxFeatureIdx = 1 + denseLen;
  const nInnerBags = Math.max(2, Math.min(4, Math.ceil(nBags / 3)));
  const nInnerQBags = Math.max(1, Math.min(2, nQuantileBags));

  const oofNull = Array.from<number>({ length: n }).fill(0);
  const oofSignRidgeNoHalo = Array.from<number>({ length: n }).fill(0);
  const oofSignRidgeWithHalo = Array.from<number>({ length: n }).fill(0);
  const oofStacked = Array.from<number>({ length: n }).fill(0);
  const oofLo80 = Array.from<number>({ length: n }).fill(0);
  const oofHi80 = Array.from<number>({ length: n }).fill(0);
  const oofLo90 = Array.from<number>({ length: n }).fill(0);
  const oofHi90 = Array.from<number>({ length: n }).fill(0);
  const foldGammas: number[] = [];

  const fitArrivalHeadsForSet = (
    subsetPoolIndices: readonly number[],
    dense76ByPos: readonly (readonly number[])[],
    wByPos: readonly number[],
    empArrival: ReadonlyMap<number, readonly number[]>,
  ): SerializedRidgeWeights[] => {
    const arrPos: number[] = [];
    for (let k = 0; k < subsetPoolIndices.length; k++) {
      if (empArrival.has(pool[subsetPoolIndices[k]!]!.id)) arrPos.push(k);
    }
    if (arrPos.length < 20) {
      return Array.from({ length: 6 }, (_, c) => ({
        intercept: defaultUniformArrival[c]!,
        means: Array.from<number>({ length: denseLen }).fill(0),
        sds: Array.from<number>({ length: denseLen }).fill(1),
        betaStd: Array.from<number>({ length: denseLen }).fill(0),
      }));
    }
    return Array.from({ length: 6 }, (_, c) =>
      serializeRidge(
        fitSignConstrainedWeightedRidge(
          arrPos.map((k) => dense76ByPos[k]!),
          arrPos.map((k) => empArrival.get(pool[subsetPoolIndices[k]!]!.id)![c]!),
          arrPos.map((k) => wByPos[k]!),
          40.0,
        ),
      ),
    );
  };

  // Hermetically sealed outer K-fold loop: outer test fold `fold` NEVER touches tag selection,
  // bipartite user clustering, gamma selection, quantile heads, or conformal padding!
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

    const foldSelectedTags = selectTagsForPoolSubset(pool, trPool);
    const foldSpecs = buildFullRidgeFeatureSpecs(foldSelectedTags);
    const foldSigns = foldSpecs.map((s) => s.signConstraint);
    const foldLambdas = foldSpecs.map((s) => (s.name.startsWith('tag:') ? 240.0 : 55.0));

    const foldBipartite = computeBipartiteArrivalSharesForSubset(
      params.combinedAnalysis.userRatingTriples,
      trPool.map((pi) => pool[pi]!),
    );
    const foldEmpArrival = foldBipartite.empiricalArrivalSharesByGameId;

    // 3-block franchise-grouped inner partition strictly inside `trPool`
    const nInnerBlocks = Math.min(3, kFolds - 1);
    const innerBlockOfOwnerFold = new Map<number, number>();
    let nonTestRank = 0;
    for (let f = 0; f < kFolds; f++) {
      if (f === fold) continue;
      innerBlockOfOwnerFold.set(f, nonTestRank % nInnerBlocks);
      nonTestRank++;
    }

    const nTrTarget = trTargetLocal.length;
    const innerRidgePred = Array.from<number>({ length: nTrTarget }).fill(0);
    const innerGbdtPred = Array.from<number>({ length: nTrTarget }).fill(0);
    const innerXtTarget: number[][] = Array.from({ length: nTrTarget }, () => []);
    const trTargetPosByPoolIdx = new Map<number, number>();
    for (let loc = 0; loc < nTrTarget; loc++) {
      trTargetPosByPoolIdx.set(targetPoolIndices[trTargetLocal[loc]!]!, loc);
    }

    for (let ib = 0; ib < nInnerBlocks; ib++) {
      const inTrPool: number[] = [];
      const inVaTargetPool: number[] = [];
      for (const pi of trPool) {
        const blk = innerBlockOfOwnerFold.get(poolFoldOf[pi]!) ?? 0;
        if (blk === ib) {
          if (trTargetPosByPoolIdx.has(pi)) inVaTargetPool.push(pi);
        } else {
          inTrPool.push(pi);
        }
      }

      const inHaloFn = buildLofoCreatorHalo3Computer(pool, inTrPool);
      const inBipartite = computeBipartiteArrivalSharesForSubset(
        params.combinedAnalysis.userRatingTriples,
        inTrPool.map((pi) => pool[pi]!),
      );
      const inDense76: number[][] = [];
      const inX: number[][] = [];
      const inY: number[] = [];
      const inW: number[] = [];
      for (const pi of inTrPool) {
        const r = pool[pi]!;
        const d76 = assembleDense76Vector(
          {
            design: r.design,
            selection: r.selection,
            seatCurve18: r.seatCurve18,
            graphAndTime6: r.graphAndTime6,
            creatorHalo3: inHaloFn(pi),
          },
          r.yearPublished,
          r.minAge,
        );
        const tVec = foldSelectedTags.map((t) => (r.exAnteTags.has(t) ? 1 : 0));
        inDense76.push(d76);
        inX.push([...d76, ...tVec]);
        inY.push(r.actualBggRating);
        inW.push(r.sampleWeight * (r.isTargetEnvelope ? 1.0 : auxTransferWeight));
      }

      const inArrHeads = fitArrivalHeadsForSet(
        inTrPool,
        inDense76,
        inW,
        inBipartite.empiricalArrivalSharesByGameId,
      );
      const inRidge = serializeRidge(
        fitSignConstrainedWeightedRidge(inX, inY, inW, foldLambdas, foldSigns),
      );
      const inRes: number[] = [];
      const inXt: number[][] = [];
      for (let k = 0; k < inTrPool.length; k++) {
        const rp = predictRidgeChecked(inRidge, inX[k]!);
        const a6 = predictVoterArrivalShares6(inArrHeads, inDense76[k]!);
        inRes.push(inY[k]! - rp);
        inXt.push([rp, ...inDense76[k]!, ...a6]);
      }
      const inGbdt = fitFlatHistogramGbdtEnsemble({
        xs: inXt,
        ys: inRes,
        ws: inW,
        nBags: nInnerBags,
        baseSeed: 0x7100_0000 + fold * 313 + ib * 41,
        monotoneConstraints: residualTreeMonotone,
        maxFeatureIdx: residualMaxFeatureIdx,
      });

      for (const pi of inVaTargetPool) {
        const loc = trTargetPosByPoolIdx.get(pi)!;
        const r = pool[pi]!;
        const d76 = assembleDense76Vector(
          {
            design: r.design,
            selection: r.selection,
            seatCurve18: r.seatCurve18,
            graphAndTime6: r.graphAndTime6,
            creatorHalo3: inHaloFn(pi),
          },
          r.yearPublished,
          r.minAge,
        );
        const tVec = foldSelectedTags.map((t) => (r.exAnteTags.has(t) ? 1 : 0));
        const rp = predictRidgeChecked(inRidge, [...d76, ...tVec]);
        const a6 = predictVoterArrivalShares6(inArrHeads, d76);
        const xt = [rp, ...d76, ...a6];
        innerRidgePred[loc] = rp;
        innerXtTarget[loc] = xt;
        innerGbdtPred[loc] = predictFlatGbdtEnsemble(inGbdt, xt).mean;
      }
    }

    // Select `bestGamma` strictly on `trTargetLocal` inner-OOF predictions
    let foldGamma = 0.85;
    let bestMse = Number.POSITIVE_INFINITY;
    for (let step = 0; step <= 27; step++) {
      const candGamma = step * 0.05;
      let mse = 0;
      let wCnt = 0;
      for (let loc = 0; loc < nTrTarget; loc++) {
        const tPos = trTargetLocal[loc]!;
        const d = innerRidgePred[loc]! + candGamma * innerGbdtPred[loc]! - actuals[tPos]!;
        mse += weights[tPos]! * d * d;
        wCnt += weights[tPos]!;
      }
      const sc = mse / Math.max(1e-9, wCnt);
      if (sc < bestMse) {
        bestMse = sc;
        foldGamma = candGamma;
      }
    }
    foldGammas.push(foldGamma);

    const innerStacked = innerRidgePred.map((rp, loc) => rp + foldGamma * innerGbdtPred[loc]!);
    const innerStackedRes = trTargetLocal.map((tPos, loc) => actuals[tPos]! - innerStacked[loc]!);
    const innerTrWeights = trTargetLocal.map((tPos) => weights[tPos]!);

    // 3-block inner cross-conformal calibration strictly inside `trTargetLocal`
    const innerQ05 = Array.from<number>({ length: nTrTarget }).fill(0);
    const innerQ10 = Array.from<number>({ length: nTrTarget }).fill(0);
    const innerQ90 = Array.from<number>({ length: nTrTarget }).fill(0);
    const innerQ95 = Array.from<number>({ length: nTrTarget }).fill(0);

    for (let ib = 0; ib < nInnerBlocks; ib++) {
      const qTrLoc: number[] = [];
      const qVaLoc: number[] = [];
      for (let loc = 0; loc < nTrTarget; loc++) {
        const blk = innerBlockOfOwnerFold.get(foldOf[trTargetLocal[loc]!]!) ?? 0;
        if (blk === ib) qVaLoc.push(loc);
        else qTrLoc.push(loc);
      }
      const qXt = qTrLoc.map((l) => innerXtTarget[l]!);
      const qYr = qTrLoc.map((l) => innerStackedRes[l]!);
      const qWr = qTrLoc.map((l) => innerTrWeights[l]!);
      const h05 = fitResidualQuantileHead({
        xt: qXt,
        residualYs: qYr,
        ws: qWr,
        tau: 0.05,
        nQuantileBags: nInnerQBags,
        seed: 0x2200_0000 + fold * 197 + ib * 17,
      });
      const h10 = fitResidualQuantileHead({
        xt: qXt,
        residualYs: qYr,
        ws: qWr,
        tau: 0.1,
        nQuantileBags: nInnerQBags,
        seed: 0x3200_0000 + fold * 199 + ib * 19,
      });
      const h50 = fitResidualQuantileHead({
        xt: qXt,
        residualYs: qYr,
        ws: qWr,
        tau: 0.5,
        nQuantileBags: nInnerQBags,
        seed: 0x3700_0000 + fold * 211 + ib * 23,
      });
      const h90 = fitResidualQuantileHead({
        xt: qXt,
        residualYs: qYr,
        ws: qWr,
        tau: 0.9,
        nQuantileBags: nInnerQBags,
        seed: 0x4200_0000 + fold * 223 + ib * 29,
      });
      const h95 = fitResidualQuantileHead({
        xt: qXt,
        residualYs: qYr,
        ws: qWr,
        tau: 0.95,
        nQuantileBags: nInnerQBags,
        seed: 0x5200_0000 + fold * 227 + ib * 31,
      });

      for (const loc of qVaLoc) {
        const xt = innerXtTarget[loc]!;
        const mu = innerStacked[loc]!;
        const r50 = clamp(predictResidualQuantileHead(h50, xt), -0.35, 0.35);
        const r10 = Math.min(predictResidualQuantileHead(h10, xt), r50 - 0.08);
        const r90 = Math.max(predictResidualQuantileHead(h90, xt), r50 + 0.08);
        const r05 = Math.min(predictResidualQuantileHead(h05, xt), r10 - 0.04);
        const r95 = Math.max(predictResidualQuantileHead(h95, xt), r90 + 0.04);
        innerQ10[loc] = mu + r10;
        innerQ90[loc] = mu + r90;
        innerQ05[loc] = mu + r05;
        innerQ95[loc] = mu + r95;
      }
    }

    const foldPadLo10 = conformalOrderStatistic(
      trTargetLocal.map((tPos, loc) => innerQ10[loc]! - actuals[tPos]!),
      0.9,
    );
    const foldPadHi90 = conformalOrderStatistic(
      trTargetLocal.map((tPos, loc) => actuals[tPos]! - innerQ90[loc]!),
      0.9,
    );
    const foldPadLo05 = conformalOrderStatistic(
      trTargetLocal.map((tPos, loc) => innerQ05[loc]! - actuals[tPos]!),
      0.95,
    );
    const foldPadHi95 = conformalOrderStatistic(
      trTargetLocal.map((tPos, loc) => actuals[tPos]! - innerQ95[loc]!),
      0.95,
    );

    // Fit full-outer-training-fold models (`trPool` & `trTargetLocal`) and evaluate outer test fold `fold` ONCE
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
      const tVec = foldSelectedTags.map((t) => (pool[pi]!.exAnteTags.has(t) ? 1 : 0));
      trDense76Halo.push(dHa);
      trXNoHalo.push([...dNo, ...tVec]);
      trXWithHalo.push([...dHa, ...tVec]);
      trYPool.push(pool[pi]!.actualBggRating);
      trWPool.push(pool[pi]!.sampleWeight * (pool[pi]!.isTargetEnvelope ? 1.0 : auxTransferWeight));
    }

    const arrivalHeads = fitArrivalHeadsForSet(trPool, trDense76Halo, trWPool, foldEmpArrival);
    const mRidgeNoHalo = serializeRidge(
      fitSignConstrainedWeightedRidge(trXNoHalo, trYPool, trWPool, foldLambdas, foldSigns),
    );
    const mRidgeHalo = serializeRidge(
      fitSignConstrainedWeightedRidge(trXWithHalo, trYPool, trWPool, foldLambdas, foldSigns),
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
      monotoneConstraints: residualTreeMonotone,
      maxFeatureIdx: residualMaxFeatureIdx,
    });

    const outerQ05 = fitResidualQuantileHead({
      xt: innerXtTarget,
      residualYs: innerStackedRes,
      ws: innerTrWeights,
      tau: 0.05,
      nQuantileBags,
      seed: 0x2010_0000 + fold * 1009,
    });
    const outerQ10 = fitResidualQuantileHead({
      xt: innerXtTarget,
      residualYs: innerStackedRes,
      ws: innerTrWeights,
      tau: 0.1,
      nQuantileBags,
      seed: 0x3010_0000 + fold * 1013,
    });
    const outerQ50 = fitResidualQuantileHead({
      xt: innerXtTarget,
      residualYs: innerStackedRes,
      ws: innerTrWeights,
      tau: 0.5,
      nQuantileBags,
      seed: 0x3500_0000 + fold * 1017,
    });
    const outerQ90 = fitResidualQuantileHead({
      xt: innerXtTarget,
      residualYs: innerStackedRes,
      ws: innerTrWeights,
      tau: 0.9,
      nQuantileBags,
      seed: 0x4010_0000 + fold * 1019,
    });
    const outerQ95 = fitResidualQuantileHead({
      xt: innerXtTarget,
      residualYs: innerStackedRes,
      ws: innerTrWeights,
      tau: 0.95,
      nQuantileBags,
      seed: 0x5010_0000 + fold * 1021,
    });

    for (const tPos of teTargetLocal) {
      const pi = targetPoolIndices[tPos]!;
      oofNull[tPos] = meanTrain;
      const dNo = buildDense76(pi, false);
      const dHa = buildDense76(pi, true);
      const tVec = foldSelectedTags.map((t) => (pool[pi]!.exAnteTags.has(t) ? 1 : 0));
      oofSignRidgeNoHalo[tPos] = predictRidgeChecked(mRidgeNoHalo, [...dNo, ...tVec]);
      const rPred = predictRidgeChecked(mRidgeHalo, [...dHa, ...tVec]);
      oofSignRidgeWithHalo[tPos] = rPred;
      const arr6 = predictVoterArrivalShares6(arrivalHeads, dHa);
      const xt = [rPred, ...dHa, ...arr6];
      const mu = rPred + foldGamma * predictFlatGbdtEnsemble(residGbdt, xt).mean;
      oofStacked[tPos] = mu;

      const r50 = clamp(predictResidualQuantileHead(outerQ50, xt), -0.35, 0.35);
      const r10 = Math.min(predictResidualQuantileHead(outerQ10, xt), r50 - 0.08);
      const r90 = Math.max(predictResidualQuantileHead(outerQ90, xt), r50 + 0.08);
      const r05 = Math.min(predictResidualQuantileHead(outerQ05, xt), r10 - 0.04);
      const r95 = Math.max(predictResidualQuantileHead(outerQ95, xt), r90 + 0.04);

      oofLo80[tPos] = mu + r10 - foldPadLo10;
      oofHi80[tPos] = mu + r90 + foldPadHi90;
      oofLo90[tPos] = mu + r05 - foldPadLo05;
      oofHi90[tPos] = mu + r95 + foldPadHi95;
    }
  }

  const residualGbdtWeight = round4(
    foldGammas.reduce((a, b) => a + b, 0) / Math.max(1, foldGammas.length),
  );
  const oofStackedResiduals = actuals.map((y, i) => y - oofStacked[i]!);

  // Post-launch review oracle (hermetically fit on outer training folds only)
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
      'Oracle_PostLaunch_Residual_Reviews',
      'Post-launch diagnostic ceiling adding sign-constrained empirical review aspect rates onto OOF CQR v3 residuals',
      oofPostLaunch,
      actuals,
    );
  }

  const evalCoverage = (
    sliceId: string,
    conditioningBasis: string,
    mask: readonly number[],
  ): CqrCoverageSliceMetrics => {
    let hit80 = 0;
    let lo10Miss = 0;
    let hi90Miss = 0;
    let hit90 = 0;
    let lo05Miss = 0;
    let hi95Miss = 0;
    let w80 = 0;
    let w90 = 0;
    for (const i of mask) {
      const y = actuals[i]!;
      if (y < oofLo80[i]!) lo10Miss++;
      else if (y > oofHi80[i]!) hi90Miss++;
      else hit80++;

      if (y < oofLo90[i]!) lo05Miss++;
      else if (y > oofHi90[i]!) hi95Miss++;
      else hit90++;

      w80 += oofHi80[i]! - oofLo80[i]!;
      w90 += oofHi90[i]! - oofLo90[i]!;
    }
    const d = Math.max(1, mask.length);
    return {
      sliceId,
      conditioningBasis,
      nGames: mask.length,
      target80CoveragePct: round4((100 * hit80) / d),
      lower10MissPct: round4((100 * lo10Miss) / d),
      upper90MissPct: round4((100 * hi90Miss) / d),
      mean80WidthPts: round4(w80 / d),
      target90CoveragePct: round4((100 * hit90) / d),
      lower05MissPct: round4((100 * lo05Miss) / d),
      upper95MissPct: round4((100 * hi95Miss) / d),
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
    evalCoverage(
      'All_Calibration_Games',
      'Catalog OOF ex-ante features (before ruleset execution-bridge inflation)',
      allIdx,
    ),
    evalCoverage(
      'Standalone_Competitive_Only',
      'Ex-ante standalone competitive filter (excluding co-op, sequel, LCG, meta-system)',
      standaloneCompIdx,
    ),
    evalCoverage(
      'Predicted_Top_Decile_ExAnte',
      'Ex-ante OOF predicted top 15% games (valid covariate conditioning)',
      allIdx.filter((i) => oofStacked[i]! >= weightedQuantile(oofStacked, weights, 0.85)),
    ),
    evalCoverage(
      'Outcome_Selected_Y_7.50_Plus',
      'Post-hoc outcome conditioning Y >= 7.50 (subject to positive-residual selection)',
      allIdx.filter((i) => actuals[i]! >= 7.5),
    ),
  ];

  // Fit final production CQR v3 model across full pool
  const allPoolIdx = Array.from({ length: pool.length }, (_, i) => i);
  const selectedTags = selectTagsForPoolSubset(pool, allPoolIdx);
  const fullFeatureSpecs = buildFullRidgeFeatureSpecs(selectedTags);
  const featureNames = fullFeatureSpecs.map((s) => s.name);
  const signConstraints = fullFeatureSpecs.map((s) => s.signConstraint);
  const featureSpecHash = computeFeatureSpecHash(fullFeatureSpecs);
  const ridgeLambdas = fullFeatureSpecs.map((s) => (s.name.startsWith('tag:') ? 240.0 : 55.0));
  const tagsVecPool = pool.map((r) => selectedTags.map((t) => (r.exAnteTags.has(t) ? 1 : 0)));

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

  const voterArrivalHeads = fitArrivalHeadsForSet(
    allPoolIdx,
    fullDense76Pool,
    fullWPool,
    params.combinedAnalysis.empiricalArrivalSharesByGameId,
  );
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
    monotoneConstraints: residualTreeMonotone,
    maxFeatureIdx: residualMaxFeatureIdx,
  });

  // Production quantile & auxiliary heads trained on production-space `fullXtTarget` + honest OOF residuals
  const prodXtTarget = targetPoolIndices.map((pi) => fullXtPool[pi]!);

  // Calibrate production per-tail signed conformal pads via K-fold cross-conformal on `(prodXtTarget, oofStackedResiduals)`
  const prodOofQ05 = Array.from<number>({ length: n }).fill(0);
  const prodOofQ10 = Array.from<number>({ length: n }).fill(0);
  const prodOofQ90 = Array.from<number>({ length: n }).fill(0);
  const prodOofQ95 = Array.from<number>({ length: n }).fill(0);
  for (let fold = 0; fold < kFolds; fold++) {
    const trI: number[] = [];
    const teI: number[] = [];
    for (let i = 0; i < n; i++) {
      if (foldOf[i] === fold) teI.push(i);
      else trI.push(i);
    }
    const qXt = trI.map((i) => prodXtTarget[i]!);
    const qYr = trI.map((i) => oofStackedResiduals[i]!);
    const qWr = trI.map((i) => weights[i]!);
    const h05 = fitResidualQuantileHead({
      xt: qXt,
      residualYs: qYr,
      ws: qWr,
      tau: 0.05,
      nQuantileBags: nInnerQBags,
      seed: 0x6205_0000 + fold * 131,
    });
    const h10 = fitResidualQuantileHead({
      xt: qXt,
      residualYs: qYr,
      ws: qWr,
      tau: 0.1,
      nQuantileBags: nInnerQBags,
      seed: 0x6210_0000 + fold * 137,
    });
    const h50 = fitResidualQuantileHead({
      xt: qXt,
      residualYs: qYr,
      ws: qWr,
      tau: 0.5,
      nQuantileBags: nInnerQBags,
      seed: 0x6250_0000 + fold * 139,
    });
    const h90 = fitResidualQuantileHead({
      xt: qXt,
      residualYs: qYr,
      ws: qWr,
      tau: 0.9,
      nQuantileBags: nInnerQBags,
      seed: 0x6290_0000 + fold * 149,
    });
    const h95 = fitResidualQuantileHead({
      xt: qXt,
      residualYs: qYr,
      ws: qWr,
      tau: 0.95,
      nQuantileBags: nInnerQBags,
      seed: 0x6295_0000 + fold * 151,
    });
    for (const ti of teI) {
      const xt = prodXtTarget[ti]!;
      const mu = oofStacked[ti]!;
      const r50 = clamp(predictResidualQuantileHead(h50, xt), -0.35, 0.35);
      const r10 = Math.min(predictResidualQuantileHead(h10, xt), r50 - 0.08);
      const r90 = Math.max(predictResidualQuantileHead(h90, xt), r50 + 0.08);
      const r05 = Math.min(predictResidualQuantileHead(h05, xt), r10 - 0.04);
      const r95 = Math.max(predictResidualQuantileHead(h95, xt), r90 + 0.04);
      prodOofQ10[ti] = mu + r10;
      prodOofQ90[ti] = mu + r90;
      prodOofQ05[ti] = mu + r05;
      prodOofQ95[ti] = mu + r95;
    }
  }

  const cqrPadLo10Pts = round4(
    conformalOrderStatistic(
      actuals.map((y, i) => prodOofQ10[i]! - y),
      0.9,
    ),
  );
  const cqrPadHi90Pts = round4(
    conformalOrderStatistic(
      actuals.map((y, i) => y - prodOofQ90[i]!),
      0.9,
    ),
  );
  const cqrPadLo05Pts = round4(
    conformalOrderStatistic(
      actuals.map((y, i) => prodOofQ05[i]! - y),
      0.95,
    ),
  );
  const cqrPadHi95Pts = round4(
    conformalOrderStatistic(
      actuals.map((y, i) => y - prodOofQ95[i]!),
      0.95,
    ),
  );
  const cqrPad80Pts = round4(0.5 * (cqrPadLo10Pts + cqrPadHi90Pts));
  const cqrPad90Pts = round4(0.5 * (cqrPadLo05Pts + cqrPadHi95Pts));

  const residualQ05Head = fitResidualQuantileHead({
    xt: prodXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.05,
    nQuantileBags,
    seed: 0x6105_cafe,
  });
  const residualQ10Head = fitResidualQuantileHead({
    xt: prodXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.1,
    nQuantileBags,
    seed: 0x6110_cafe,
  });
  const residualQ50Head = fitResidualQuantileHead({
    xt: prodXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.5,
    nQuantileBags,
    seed: 0x6150_cafe,
  });
  const residualQ90Head = fitResidualQuantileHead({
    xt: prodXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.9,
    nQuantileBags,
    seed: 0x6190_cafe,
  });
  const residualQ95Head = fitResidualQuantileHead({
    xt: prodXtTarget,
    residualYs: oofStackedResiduals,
    ws: weights,
    tau: 0.95,
    nQuantileBags,
    seed: 0x6195_cafe,
  });

  const fullStddevRidge = serializeRidge(
    fitSignConstrainedWeightedRidge(
      prodXtTarget,
      corpus.map((r) => r.actualVoterStddev),
      weights,
      30.0,
    ),
  );
  const fullChurnRidge = serializeRidge(
    fitSignConstrainedWeightedRidge(
      prodXtTarget,
      corpus.map((r) => r.actualChurnRate),
      weights,
      35.0,
    ),
  );

  const groupedCvBenchmarks: CqrCvBenchmarkMetrics[] = [
    summarizePredictions('M0_Null_GrandMean', 'Fold training grand mean', oofNull, actuals),
    summarizePredictions(
      'M1_CQR_v3_SignConstrained_Ridge_NoHalo',
      `Sign-constrained Ridge across ${String(pool.length)} games + de-confounded 18-dim seat curve + fold-isolated ex-ante tags (no creator halo)`,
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
      'M3_CQR_v3_Full_MonotoneGBDT_Stack',
      `Production CQR v3: Sign-constrained Ridge + ${residualGbdtWeight.toFixed(2)} * ${String(nBags)}-bag Monotone Flat Preorder GBDT + per-tail residual CQR`,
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
    cqrPadLo10Pts,
    cqrPadHi90Pts,
    cqrPadLo05Pts,
    cqrPadHi95Pts,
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

  const validated = parseAndValidateCqrModelV3(candidateModel);
  if (!validated.ok) {
    return {
      ok: false,
      error: `Trained CQR v3 model failed self-validation: ${validated.error}`,
    };
  }

  const outOfFoldPredsById = new Map<number, number>();
  for (let i = 0; i < n; i++) {
    outOfFoldPredsById.set(corpus[i]!.id, round4(oofStacked[i]!));
  }

  const standaloneInteractiveTop10: ComparableGameRow[] = standaloneCompIdx
    .map((i) => ({ rec: corpus[i]!, oof: oofStacked[i]! }))
    .filter(({ rec }) => rec.design.directConflictTeeth >= 0.35 && rec.usersRated >= 1200)
    .toSorted((a, b) => b.rec.actualBggRating - a.rec.actualBggRating)
    .slice(0, 10)
    .map(({ rec, oof }) => ({
      id: rec.id,
      name: rec.name,
      year: rec.yearPublished,
      weight: rec.design.weight,
      minutes: rec.design.playTimeMinutes,
      actualBgg: round4(rec.actualBggRating),
      voterStddev: round4(rec.actualVoterStddev),
      outOfFoldPredBgg: round4(oof),
    }));

  const sortedActuals = [...actuals].toSorted((a, b) => a - b);
  const pctActual = (q: number): number =>
    round4(sortedActuals[Math.min(n - 1, Math.max(0, Math.floor(q * (n - 1))))] ?? 0);

  const corpusSummary: CqrCorpusSummary = {
    totalCatalogRows: params.totalCatalogRows ?? pool.length,
    transferCatalogGames: pool.length,
    calibrationGamesSelected: n,
    targetGamesWithEmpiricalComments: params.combinedAnalysis.targetGamesWithComments,
    clusteredLongitudinalUsers: params.combinedAnalysis.clusteredRepeatUsers,
    standaloneCompetitiveGames: standaloneCompIdx.length,
    distinctFranchises: targetGroups.length,
    actualMedian: pctActual(0.5),
    actualP90: pctActual(0.9),
    actualP98: pctActual(0.98),
    standaloneInteractiveTop10,
  };

  return {
    ok: true,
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
      cqrPadLo10Pts,
      cqrPadHi90Pts,
      cqrPadLo05Pts,
      cqrPadHi95Pts,
      corpusSummary,
      groupedCvBenchmarks,
      ...(postLaunchReviewResidualOracle ? { postLaunchReviewResidualOracle } : {}),
      conformalCoverageAudit,
    },
    outOfFoldPredsById,
    foldOfTargetIndex: foldOf,
  };
}
