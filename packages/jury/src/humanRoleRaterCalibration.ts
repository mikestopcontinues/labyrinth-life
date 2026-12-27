import type { PowerName } from '@labyrinth-life/engine';
import * as v from 'valibot';
import {
  classifyRoleSyntacticFrame,
  extractRoleLinguisticFeatures,
  normalizeRoleOntology,
  ROLE_ONTOLOGIES,
  ROLE_REGISTERS,
  ROLE_SYNTACTIC_FRAMES,
  ROLE_WORLD_LAYERS,
  type RoleComedicDevice,
  type RoleComedicRegister,
  type RoleHumanDomain,
  type RoleOntology,
  type RoleSyntacticFrame,
  type RoleWorldLayer,
} from './deckRoleOptimizer';

const round2 = (x: number): number => Math.round(x * 100) / 100;
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const mean = (xs: readonly number[]): number =>
  xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length;

export const CALIBRATION_STRATA = [
  'shared_scale_anchor',
  'd_optimal_tone_world_frame',
  'high_disagreement_blind_spot',
  'contested_bottom15_contender',
] as const;
export type CalibrationStratum = (typeof CALIBRATION_STRATA)[number];

export interface CalibrationPoolRole {
  readonly roleKey: string; // `${cardId}::${flatName}`
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly flatName: string;
  readonly printName: string;
  readonly isCanonicalOriginal: boolean;
  readonly isWorkingBaselineActive: boolean;
  readonly stratum: CalibrationStratum;
  readonly isSharedAnchor: boolean;
  readonly ontology: RoleOntology;
  readonly worldLayer: RoleWorldLayer;
  readonly register: RoleComedicRegister;
  readonly humanDomain: RoleHumanDomain;
  readonly comedicDevice: RoleComedicDevice;
  readonly syntacticFrame: RoleSyntacticFrame;
  readonly wordCount: number;
  readonly isPunPlaceCliche: boolean;
  readonly modelComposite100: number;
  readonly plackettLuceLogWorth: number;
  readonly criticSpreadSd10: number;
}

export interface CalibrationPoolDocument {
  readonly poolId: string;
  readonly generatedAt: string;
  readonly defaultSessionSize: number;
  readonly sharedAnchorCount: number;
  readonly totalPoolSize: number;
  readonly roles: readonly CalibrationPoolRole[];
}

export const HumanRoleRatingEntrySchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  raterSlug: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  flatName: v.string(),
  rating1To5: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(5)),
  responseMs: v.optional(v.pipe(v.number(), v.minValue(0))),
  ratedAt: v.string(),
});
export type HumanRoleRatingEntry = v.InferOutput<typeof HumanRoleRatingEntrySchema>;

export const HumanRoleRatingsStoreSchema = v.object({
  version: v.literal(1),
  updatedAt: v.string(),
  ratings: v.array(HumanRoleRatingEntrySchema),
});
export type HumanRoleRatingsStore = v.InferOutput<typeof HumanRoleRatingsStoreSchema>;

export function normalizeRaterSlug(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

/**
 * Upserts a human `1–5` rating for `(raterSlug, roleKey)` immutably (revising in place if the same
 * person backspaces and changes their rating on a card).
 */
export function upsertHumanRoleRating(
  store: HumanRoleRatingsStore,
  input: {
    readonly raterName: string;
    readonly roleKey: string;
    readonly cardId: string;
    readonly flatName: string;
    readonly rating1To5: number;
    readonly responseMs?: number;
    readonly nowIso?: string;
  },
): HumanRoleRatingsStore {
  const cleanName = input.raterName.trim();
  const slug = normalizeRaterSlug(cleanName);
  if (!slug) {
    throw new Error('Rater name cannot be empty.');
  }
  const rating = Math.round(input.rating1To5);
  if (rating < 1 || rating > 5) {
    throw new Error(`Rating must be an integer 1..5, received ${String(input.rating1To5)}.`);
  }
  const nowIso = input.nowIso ?? new Date().toISOString();
  const nextEntry: HumanRoleRatingEntry = {
    raterName: cleanName,
    raterSlug: slug,
    roleKey: input.roleKey,
    cardId: input.cardId,
    flatName: input.flatName,
    rating1To5: rating,
    ...(input.responseMs !== undefined ? { responseMs: Math.round(input.responseMs) } : {}),
    ratedAt: nowIso,
  };

  const existingIdx = store.ratings.findIndex(
    (r) => r.raterSlug === slug && r.roleKey === input.roleKey,
  );
  const nextRatings =
    existingIdx >= 0
      ? store.ratings.map((r, idx) => (idx === existingIdx ? nextEntry : r))
      : [...store.ratings, nextEntry];

  return {
    version: 1,
    updatedAt: nowIso,
    ratings: nextRatings,
  };
}

/**
 * Removes a rater's rating on a specific `roleKey` (for Undo / Backspace to unrated).
 */
export function removeHumanRoleRating(
  store: HumanRoleRatingsStore,
  raterName: string,
  roleKey: string,
  nowIso = new Date().toISOString(),
): HumanRoleRatingsStore {
  const slug = normalizeRaterSlug(raterName);
  return {
    version: 1,
    updatedAt: nowIso,
    ratings: store.ratings.filter((r) => !(r.raterSlug === slug && r.roleKey === roleKey)),
  };
}

function hashString32(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/**
 * Selects a balanced, zero-repeat continuous session deck (defaulting to all remaining unrated
 * roles in the 120-role pool so raters flow straight through 1..120 unless they leave the page):
 * 1. Places any unrated shared scale-calibration anchors in the opening window so even partial
 *    sessions (if a user leaves the page early) are scale-calibrated.
 * 2. Fills remaining slots prioritizing least-exposed items and stratum/tone/syntactic balance.
 * 3. Sequences all roles so adjacent cards never share the same `cardId` or repeat the exact same
 *    `register` 3x in a row.
 */
export function selectSessionDeckForRater(params: {
  readonly pool: readonly CalibrationPoolRole[];
  readonly store: HumanRoleRatingsStore;
  readonly raterName: string;
  readonly batchSize?: number;
}): {
  readonly raterSlug: string;
  readonly alreadyRatedByThisRaterCount: number;
  readonly remainingUnratedInPoolCount: number;
  readonly sessionRoles: readonly CalibrationPoolRole[];
} {
  const slug = normalizeRaterSlug(params.raterName || 'guest');
  const batchSize = params.batchSize ?? params.pool.length;

  const ratedByMe = new Set<string>();
  const globalExposure = new Map<string, number>();
  for (const r of params.store.ratings) {
    globalExposure.set(r.roleKey, (globalExposure.get(r.roleKey) ?? 0) + 1);
    if (r.raterSlug === slug) {
      ratedByMe.add(r.roleKey);
    }
  }

  const unratedPool = params.pool.filter((p) => !ratedByMe.has(p.roleKey));
  if (unratedPool.length === 0) {
    return {
      raterSlug: slug,
      alreadyRatedByThisRaterCount: ratedByMe.size,
      remainingUnratedInPoolCount: 0,
      sessionRoles: [],
    };
  }

  const rng = mulberry32(hashString32(`${slug}::round_${String(ratedByMe.size)}`));
  const jitter = new Map<string, number>();
  for (const p of unratedPool) jitter.set(p.roleKey, rng());

  const chosen: CalibrationPoolRole[] = [];
  const chosenKeys = new Set<string>();
  const cardCounts = new Map<string, number>();
  const regCounts = new Map<string, number>();
  const frameCounts = new Map<string, number>();
  const stratumCounts = new Map<string, number>();

  const addRole = (r: CalibrationPoolRole) => {
    chosen.push(r);
    chosenKeys.add(r.roleKey);
    cardCounts.set(r.cardId, (cardCounts.get(r.cardId) ?? 0) + 1);
    regCounts.set(r.register, (regCounts.get(r.register) ?? 0) + 1);
    frameCounts.set(r.syntacticFrame, (frameCounts.get(r.syntacticFrame) ?? 0) + 1);
    stratumCounts.set(r.stratum, (stratumCounts.get(r.stratum) ?? 0) + 1);
  };

  // Step 1: Always include any unrated shared anchors first (up to min(8, batchSize))
  const unratedAnchors = unratedPool
    .filter((p) => p.isSharedAnchor)
    .toSorted((a, b) => (jitter.get(a.roleKey) ?? 0) - (jitter.get(b.roleKey) ?? 0));
  for (const anc of unratedAnchors.slice(0, Math.min(8, batchSize))) {
    addRole(anc);
  }

  // Step 2: Greedy minimum-exposure + D-optimal stratified fill
  while (chosen.length < batchSize && chosen.length < unratedPool.length) {
    let best: CalibrationPoolRole | null = null;
    let bestScore = -1e9;
    for (const cand of unratedPool) {
      if (chosenKeys.has(cand.roleKey)) continue;
      const exp = globalExposure.get(cand.roleKey) ?? 0;
      const cDup = cardCounts.get(cand.cardId) ?? 0;
      const rCnt = regCounts.get(cand.register) ?? 0;
      const fCnt = frameCounts.get(cand.syntacticFrame) ?? 0;
      const sCnt = stratumCounts.get(cand.stratum) ?? 0;

      // Prioritize roles with 0 or few human ratings so multiple raters cover the whole 120-role pool fast,
      // while keeping partial overlap (1->2 raters) and strong within-session tone/frame balance!
      const score =
        -2.4 * exp -
        4.5 * cDup -
        0.55 * rCnt -
        0.35 * fCnt -
        0.4 * sCnt +
        0.85 * (jitter.get(cand.roleKey) ?? 0);
      if (score > bestScore) {
        bestScore = score;
        best = cand;
      }
    }
    if (!best) break;
    addRole(best);
  }

  // Step 3: Anti-clumping sequence ordering (spread shared anchors across the opening third so partial sessions stay calibrated, and prevent same cardId or 3 identical tones in a row)
  const sequenceKey = (c: CalibrationPoolRole): number =>
    (jitter.get(c.roleKey) ?? 0) * (c.isSharedAnchor ? 0.34 : 1);
  const remaining = [...chosen].toSorted((a, b) => sequenceKey(a) - sequenceKey(b));
  const sequenced: CalibrationPoolRole[] = [];
  while (remaining.length > 0) {
    const prev1 = sequenced[sequenced.length - 1];
    const prev2 = sequenced[sequenced.length - 2];
    let pickIdx = remaining.findIndex(
      (c) =>
        c.cardId !== prev1?.cardId &&
        !(c.register === prev1?.register && c.register === prev2?.register),
    );
    if (pickIdx < 0) {
      pickIdx = remaining.findIndex((c) => c.cardId !== prev1?.cardId);
    }
    if (pickIdx < 0) pickIdx = 0;
    sequenced.push(remaining.splice(pickIdx, 1)[0]!);
  }

  return {
    raterSlug: slug,
    alreadyRatedByThisRaterCount: ratedByMe.size,
    remainingUnratedInPoolCount: unratedPool.length,
    sessionRoles: sequenced,
  };
}

export interface RaterProfileSummary {
  readonly raterSlug: string;
  readonly raterName: string;
  readonly ratingsCount: number;
  readonly meanRating1To5: number;
  readonly sdRating1To5: number;
  readonly anchorOffsetVsGroup: number;
  readonly modelPairwiseAgreementPct: number;
  readonly favoriteTone: RoleComedicRegister | null;
  readonly lastRatedAt: string;
}

export interface CategoryPpiShift {
  readonly category: string;
  readonly humanSampleCount: number;
  readonly meanNormalizedHuman1To5: number;
  readonly meanModelImplied1To5: number;
  readonly ppiResidualHumanMinusModel: number;
  readonly halfWidth95: number;
}

export interface ConsensusMatrixItem {
  readonly roleKey: string;
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly flatName: string;
  readonly isCanonicalOriginal: boolean;
  readonly register: RoleComedicRegister;
  readonly raterScores: Readonly<Record<string, number>>;
  readonly humanMean1To5: number;
  readonly blend6040Score1To5: number;
  readonly modelComposite100: number;
}

export interface DeconfoundedCraftSummary {
  readonly canonicalCount: number;
  readonly syntheticCount: number;
  readonly authorRaterSlug: string | null;
  readonly coldReaderSlug: string | null;
  readonly authorCanonicalMean1To5: number | null;
  readonly authorSyntheticMean1To5: number | null;
  readonly coldReaderCanonicalMean1To5: number | null;
  readonly coldReaderSyntheticMean1To5: number | null;
  readonly coldReaderCraftGapStars: number | null;
  readonly creatorFamiliarityGapStars: number | null;
  readonly canonicalModelMean100: number;
  readonly syntheticModelMean100: number;
  readonly modelSelfPreferencePts: number;
}

export interface HumanPpiCalibrationSummary {
  readonly totalRatingsCount: number;
  readonly distinctRatersCount: number;
  readonly distinctRolesRatedCount: number;
  readonly sharedAnchorInterRaterCorrelation: number | null;
  readonly mutualOverlapCount: number;
  readonly mutualOverlapInterRaterCorrelation: number | null;
  readonly mutualOverlapWithinAiPairwisePct: number | null;
  readonly overallHumanModelPairwiseConcordancePct: number | null;
  readonly raters: readonly RaterProfileSummary[];
  readonly ppiByRegister: readonly CategoryPpiShift[];
  readonly ppiByOntology: readonly CategoryPpiShift[];
  readonly ppiByWorldLayer: readonly CategoryPpiShift[];
  readonly ppiBySyntacticFrame: readonly CategoryPpiShift[];
  readonly humanLovedSleepers: ReadonlyArray<{
    readonly roleKey: string;
    readonly cardId: string;
    readonly powers: readonly [PowerName, PowerName];
    readonly flatName: string;
    readonly humanMean1To5: number;
    readonly modelComposite100: number;
    readonly raterCount: number;
  }>;
  readonly modelOverratedFalsePositives: ReadonlyArray<{
    readonly roleKey: string;
    readonly cardId: string;
    readonly powers: readonly [PowerName, PowerName];
    readonly flatName: string;
    readonly humanMean1To5: number;
    readonly modelComposite100: number;
    readonly raterCount: number;
  }>;
  readonly deconfoundedCraftVsFamiliarity: DeconfoundedCraftSummary | null;
  readonly consensusClassics: readonly ConsensusMatrixItem[];
  readonly consensusAiBreakthroughs: readonly ConsensusMatrixItem[];
  readonly unanimousAiSlop: readonly ConsensusMatrixItem[];
  readonly coldReaderBlindSpots: readonly ConsensusMatrixItem[];
  readonly coldReaderSleepers: readonly ConsensusMatrixItem[];
}

/**
 * Maps `modelComposite100` (`[0, 100]`) onto the equivalent `1..5` human liking scale (`[1.2, 4.8]`)
 * so `PPI++` residuals `Delta = y_human_aligned - y_hat_LLM` are directly interpretable in `1–5` star units.
 */
export function mapModelComposite100To1To5(composite100: number): number {
  return round4(clamp(1.15 + 3.7 * clamp((composite100 - 25) / 68, 0, 1), 1.0, 5.0));
}

/**
 * Computes multi-rater anchor-aligned scale calibration + Prediction-Powered Inference (`PPI++`,
 * Angelopoulos et al., 2023) bias rectifiers across Comedy Tone, Who You Play, World & Setting,
 * and Syntactic Frame, plus top human-loved sleepers and LLM false positives.
 */
export function computeHumanPpiCalibrationSummary(params: {
  readonly pool: readonly CalibrationPoolRole[];
  readonly store: HumanRoleRatingsStore;
}): HumanPpiCalibrationSummary {
  const poolByKey = new Map(params.pool.map((p) => [p.roleKey, p]));
  const validRatings = params.store.ratings.filter((r) => poolByKey.has(r.roleKey));

  if (validRatings.length === 0) {
    return {
      totalRatingsCount: 0,
      distinctRatersCount: 0,
      distinctRolesRatedCount: 0,
      sharedAnchorInterRaterCorrelation: null,
      mutualOverlapCount: 0,
      mutualOverlapInterRaterCorrelation: null,
      mutualOverlapWithinAiPairwisePct: null,
      overallHumanModelPairwiseConcordancePct: null,
      raters: [],
      ppiByRegister: [],
      ppiByOntology: [],
      ppiByWorldLayer: [],
      ppiBySyntacticFrame: [],
      humanLovedSleepers: [],
      modelOverratedFalsePositives: [],
      deconfoundedCraftVsFamiliarity: null,
      consensusClassics: [],
      consensusAiBreakthroughs: [],
      unanimousAiSlop: [],
      coldReaderBlindSpots: [],
      coldReaderSleepers: [],
    };
  }

  // Group ratings by raterSlug and by roleKey
  const byRater = new Map<string, HumanRoleRatingEntry[]>();
  const rawByRoleAndRater = new Map<string, Map<string, number>>();
  for (const r of validRatings) {
    const arr = byRater.get(r.raterSlug) ?? [];
    arr.push(r);
    byRater.set(r.raterSlug, arr);

    const roleMap = rawByRoleAndRater.get(r.roleKey) ?? new Map<string, number>();
    roleMap.set(r.raterSlug, r.rating1To5);
    rawByRoleAndRater.set(r.roleKey, roleMap);
  }

  // Mutually rated roles (rated by >= 2 distinct raters)
  const mutualRoleKeys = [...rawByRoleAndRater.entries()]
    .filter(([, m]) => m.size >= 2)
    .map(([rk]) => rk);

  // Adaptive scale-alignment reference set:
  // - When raters share >= 16 mutually rated items (e.g. full 120-card passes), align leniency across ALL mutually rated items
  //   so an 8-card anchor sample never biases global offsets!
  // - When raters only did short BIBD subsets (< 16 mutual items), align on the shared scale anchors.
  const useFullMutualAlignment = mutualRoleKeys.length >= 16;
  const alignmentGroupMean = new Map<string, number>();
  for (const [rk, m] of rawByRoleAndRater.entries()) {
    const item = poolByKey.get(rk);
    if (!item) continue;
    if (useFullMutualAlignment ? m.size >= 2 : item.isSharedAnchor) {
      alignmentGroupMean.set(rk, mean([...m.values()]));
    }
  }

  // Empirical-Bayes shrunk rater intercept offset (`shrink = n_ref / (n_ref + 3)`)
  const raterOffset = new Map<string, number>();
  for (const [slug, list] of byRater.entries()) {
    const diffs: number[] = [];
    for (const r of list) {
      const gm = alignmentGroupMean.get(r.roleKey);
      if (gm !== undefined) diffs.push(r.rating1To5 - gm);
    }
    const shrink = diffs.length / (diffs.length + 3);
    raterOffset.set(slug, diffs.length > 0 ? round4(shrink * mean(diffs)) : 0);
  }

  // Build rater profiles
  const raters: RaterProfileSummary[] = [...byRater.entries()]
    .map(([slug, list]) => {
      const latest = list.toSorted((a, b) => b.ratedAt.localeCompare(a.ratedAt))[0]!;
      const vals = list.map((x) => x.rating1To5);
      const m = mean(vals);
      const sd =
        vals.length > 1
          ? Math.sqrt(vals.reduce((acc, val) => acc + (val - m) ** 2, 0) / (vals.length - 1))
          : 0;

      // Pairwise concordance between this rater's 1..5 ratings and modelComposite100 on non-tied pairs
      let pwWin = 0;
      let pwTot = 0;
      for (let i = 0; i < list.length; i++) {
        for (let j = i + 1; j < list.length; j++) {
          const ri = list[i]!;
          const rj = list[j]!;
          if (ri.rating1To5 === rj.rating1To5) continue;
          const mi = poolByKey.get(ri.roleKey)!.modelComposite100;
          const mj = poolByKey.get(rj.roleKey)!.modelComposite100;
          if (mi === mj) continue;
          pwTot++;
          if ((ri.rating1To5 - rj.rating1To5) * (mi - mj) > 0) pwWin++;
        }
      }

      const byTone = new Map<RoleComedicRegister, number[]>();
      for (const r of list) {
        const reg = poolByKey.get(r.roleKey)!.register;
        const arr = byTone.get(reg) ?? [];
        arr.push(r.rating1To5);
        byTone.set(reg, arr);
      }
      const favTone =
        [...byTone.entries()]
          .filter(([, xs]) => xs.length >= 2)
          .toSorted((a, b) => mean(b[1]) - mean(a[1]))[0]?.[0] ?? null;

      return {
        raterSlug: slug,
        raterName: latest.raterName,
        ratingsCount: list.length,
        meanRating1To5: round2(m),
        sdRating1To5: round2(sd),
        anchorOffsetVsGroup: round2(raterOffset.get(slug) ?? 0),
        modelPairwiseAgreementPct: pwTot > 0 ? round2((pwWin / pwTot) * 100) : 50,
        favoriteTone: favTone,
        lastRatedAt: latest.ratedAt,
      };
    })
    .toSorted(
      (a, b) => b.ratingsCount - a.ratingsCount || b.lastRatedAt.localeCompare(a.lastRatedAt),
    );

  // Inter-rater correlations: (a) 8 shared anchors, and (b) all mutually rated items + within-AI pairwise concordance
  const pearsonCorr = (xs: readonly number[], ys: readonly number[]): number | null => {
    if (xs.length < 4 || xs.length !== ys.length) return null;
    const mx = mean(xs);
    const my = mean(ys);
    let num = 0;
    let dx = 0;
    let dy = 0;
    for (let i = 0; i < xs.length; i++) {
      const u = xs[i]! - mx;
      const w = ys[i]! - my;
      num += u * w;
      dx += u * u;
      dy += w * w;
    }
    return dx > 1e-6 && dy > 1e-6 ? round4(num / Math.sqrt(dx * dy)) : null;
  };

  let sharedAnchorCorr: number | null = null;
  let mutualOverlapCorr: number | null = null;
  let mutualWithinAiPairwisePct: number | null = null;
  if (byRater.size >= 2) {
    const ancX: number[] = [];
    const ancY: number[] = [];
    const mutX: number[] = [];
    const mutY: number[] = [];
    const aiX: number[] = [];
    const aiY: number[] = [];
    const slugs = [...byRater.keys()];
    for (let a = 0; a < slugs.length; a++) {
      for (let b = a + 1; b < slugs.length; b++) {
        const sA = slugs[a]!;
        const sB = slugs[b]!;
        const mapA = new Map(byRater.get(sA)!.map((r) => [r.roleKey, r.rating1To5]));
        const mapB = new Map(byRater.get(sB)!.map((r) => [r.roleKey, r.rating1To5]));
        for (const [rk, va] of mapA.entries()) {
          const vb = mapB.get(rk);
          if (vb === undefined) continue;
          const item = poolByKey.get(rk);
          if (!item) continue;
          const adjA = va - (raterOffset.get(sA) ?? 0);
          const adjB = vb - (raterOffset.get(sB) ?? 0);
          mutX.push(adjA);
          mutY.push(adjB);
          if (item.isSharedAnchor) {
            ancX.push(adjA);
            ancY.push(adjB);
          }
          if (!item.isCanonicalOriginal) {
            aiX.push(va);
            aiY.push(vb);
          }
        }
      }
    }
    sharedAnchorCorr = pearsonCorr(ancX, ancY);
    mutualOverlapCorr = pearsonCorr(mutX, mutY);
    if (aiX.length >= 6) {
      let aiOk = 0;
      let aiTot = 0;
      for (let i = 0; i < aiX.length; i++) {
        for (let j = i + 1; j < aiX.length; j++) {
          const dA = aiX[i]! - aiX[j]!;
          const dB = aiY[i]! - aiY[j]!;
          if (dA === 0 || dB === 0) continue;
          aiTot++;
          if (dA * dB > 0) aiOk++;
        }
      }
      if (aiTot > 0) mutualWithinAiPairwisePct = round2((100 * aiOk) / aiTot);
    }
  }

  // Aggregate aligned human ratings per roleKey
  const alignedByRole = new Map<string, number[]>();
  for (const r of validRatings) {
    const aligned = clamp(r.rating1To5 - (raterOffset.get(r.raterSlug) ?? 0), 1, 5);
    const arr = alignedByRole.get(r.roleKey) ?? [];
    arr.push(aligned);
    alignedByRole.set(r.roleKey, arr);
  }

  // Overall human-vs-model pairwise concordance on rated roles
  const ratedEntries = [...alignedByRole.entries()].map(([rk, xs]) => ({
    role: poolByKey.get(rk)!,
    humanMean: mean(xs),
    n: xs.length,
  }));
  let gWin = 0;
  let gTot = 0;
  for (let i = 0; i < ratedEntries.length; i++) {
    for (let j = i + 1; j < ratedEntries.length; j++) {
      const a = ratedEntries[i]!;
      const b = ratedEntries[j]!;
      if (Math.abs(a.humanMean - b.humanMean) < 0.25) continue;
      if (a.role.modelComposite100 === b.role.modelComposite100) continue;
      gTot++;
      if ((a.humanMean - b.humanMean) * (a.role.modelComposite100 - b.role.modelComposite100) > 0) {
        gWin++;
      }
    }
  }

  const buildCategoryPpi = <K extends string>(
    keys: readonly K[],
    pickKey: (p: CalibrationPoolRole) => K,
  ): CategoryPpiShift[] =>
    keys
      .map((cat) => {
        const obs: Array<{ h: number; m: number; diff: number }> = [];
        for (const r of validRatings) {
          const item = poolByKey.get(r.roleKey)!;
          if (pickKey(item) !== cat) continue;
          const h = clamp(r.rating1To5 - (raterOffset.get(r.raterSlug) ?? 0), 1, 5);
          const m = mapModelComposite100To1To5(item.modelComposite100);
          obs.push({ h, m, diff: h - m });
        }
        if (obs.length === 0) {
          return {
            category: cat,
            humanSampleCount: 0,
            meanNormalizedHuman1To5: 0,
            meanModelImplied1To5: 0,
            ppiResidualHumanMinusModel: 0,
            halfWidth95: 0,
          };
        }
        const mDiff = mean(obs.map((o) => o.diff));
        const sdDiff =
          obs.length > 1
            ? Math.sqrt(obs.reduce((acc, o) => acc + (o.diff - mDiff) ** 2, 0) / (obs.length - 1))
            : 0.75;
        // Empirical-Bayes shrunk PPI++ residual (`n / (n + 2)` prevents wild 1-sample swings)
        const shrunkDiff = (obs.length / (obs.length + 2)) * mDiff;
        const hw95 = 1.96 * (sdDiff / Math.sqrt(obs.length));
        return {
          category: cat,
          humanSampleCount: obs.length,
          meanNormalizedHuman1To5: round2(mean(obs.map((o) => o.h))),
          meanModelImplied1To5: round2(mean(obs.map((o) => o.m))),
          ppiResidualHumanMinusModel: round2(shrunkDiff),
          halfWidth95: round2(hw95),
        };
      })
      .filter((x) => x.humanSampleCount > 0)
      .toSorted((a, b) => b.ppiResidualHumanMinusModel - a.ppiResidualHumanMinusModel);

  const sleepers = ratedEntries
    .filter(
      (e) =>
        e.humanMean >= 3.9 &&
        e.humanMean - mapModelComposite100To1To5(e.role.modelComposite100) >= 0.55,
    )
    .toSorted(
      (a, b) =>
        b.humanMean -
        mapModelComposite100To1To5(b.role.modelComposite100) -
        (a.humanMean - mapModelComposite100To1To5(a.role.modelComposite100)),
    )
    .slice(0, 8)
    .map((e) => ({
      roleKey: e.role.roleKey,
      cardId: e.role.cardId,
      powers: e.role.powers,
      flatName: e.role.flatName,
      humanMean1To5: round2(e.humanMean),
      modelComposite100: e.role.modelComposite100,
      raterCount: e.n,
    }));

  const falsePositives = ratedEntries
    .filter(
      (e) =>
        e.humanMean <= 2.6 &&
        mapModelComposite100To1To5(e.role.modelComposite100) - e.humanMean >= 0.65,
    )
    .toSorted(
      (a, b) =>
        mapModelComposite100To1To5(b.role.modelComposite100) -
        b.humanMean -
        (mapModelComposite100To1To5(a.role.modelComposite100) - a.humanMean),
    )
    .slice(0, 8)
    .map((e) => ({
      roleKey: e.role.roleKey,
      cardId: e.role.cardId,
      powers: e.role.powers,
      flatName: e.role.flatName,
      humanMean1To5: round2(e.humanMean),
      modelComposite100: e.role.modelComposite100,
      raterCount: e.n,
    }));

  // De-confounded Craft vs. Creator Familiarity + Consensus Matrix (when >= 2 raters share mutual items)
  const canonPool = params.pool.filter((p) => p.isCanonicalOriginal);
  const synthPool = params.pool.filter((p) => !p.isCanonicalOriginal);
  const canonModelMean = round2(mean(canonPool.map((p) => p.modelComposite100)));
  const synthModelMean = round2(mean(synthPool.map((p) => p.modelComposite100)));

  const authorSlug = byRater.has('mike') ? 'mike' : raters[0]!.raterSlug;
  const coldSlug = raters.find((r) => r.raterSlug !== authorSlug)?.raterSlug ?? null;

  const meanForRaterSubset = (slug: string | null, isCanon: boolean): number | null => {
    if (!slug) return null;
    const list = byRater
      .get(slug)!
      .filter((r) => poolByKey.get(r.roleKey)!.isCanonicalOriginal === isCanon);
    return list.length > 0 ? round2(mean(list.map((r) => r.rating1To5))) : null;
  };

  const authCanon = meanForRaterSubset(authorSlug, true);
  const authSynth = meanForRaterSubset(authorSlug, false);
  const coldCanon = meanForRaterSubset(coldSlug, true);
  const coldSynth = meanForRaterSubset(coldSlug, false);
  const coldCraftGap =
    coldCanon !== null && coldSynth !== null ? round2(coldCanon - coldSynth) : null;
  const authGap = authCanon !== null && authSynth !== null ? round2(authCanon - authSynth) : null;
  const creatorFamGap =
    authGap !== null && coldCraftGap !== null ? round2(authGap - coldCraftGap) : null;

  const deconfoundedCraftVsFamiliarity: DeconfoundedCraftSummary = {
    canonicalCount: canonPool.length,
    syntheticCount: synthPool.length,
    authorRaterSlug: authorSlug,
    coldReaderSlug: coldSlug,
    authorCanonicalMean1To5: authCanon,
    authorSyntheticMean1To5: authSynth,
    coldReaderCanonicalMean1To5: coldCanon,
    coldReaderSyntheticMean1To5: coldSynth,
    coldReaderCraftGapStars: coldCraftGap,
    creatorFamiliarityGapStars: creatorFamGap,
    canonicalModelMean100: canonModelMean,
    syntheticModelMean100: synthModelMean,
    modelSelfPreferencePts: round2(synthModelMean - canonModelMean),
  };

  const mutualMatrixItems: ConsensusMatrixItem[] = mutualRoleKeys.map((rk) => {
    const role = poolByKey.get(rk)!;
    const rMap = rawByRoleAndRater.get(rk)!;
    const scoresObj: Record<string, number> = {};
    for (const [s, ratingVal] of rMap.entries()) scoresObj[s] = ratingVal;
    const vals = [...rMap.values()];
    const aScore = rMap.get(authorSlug);
    const cScore = coldSlug !== null ? rMap.get(coldSlug) : undefined;
    const blend6040 =
      aScore !== undefined && cScore !== undefined
        ? round2(0.6 * aScore + 0.4 * cScore)
        : round2(mean(vals));
    return {
      roleKey: rk,
      cardId: role.cardId,
      powers: role.powers,
      flatName: role.flatName,
      isCanonicalOriginal: role.isCanonicalOriginal,
      register: role.register,
      raterScores: scoresObj,
      humanMean1To5: round2(mean(vals)),
      blend6040Score1To5: blend6040,
      modelComposite100: role.modelComposite100,
    };
  });

  const consensusClassics = mutualMatrixItems
    .filter((x) => x.isCanonicalOriginal && x.humanMean1To5 >= 4.0)
    .toSorted(
      (a, b) => b.humanMean1To5 - a.humanMean1To5 || b.blend6040Score1To5 - a.blend6040Score1To5,
    )
    .slice(0, 12);

  const consensusAiBreakthroughs = mutualMatrixItems
    .filter(
      (x) =>
        !x.isCanonicalOriginal &&
        x.humanMean1To5 >= 3.5 &&
        Object.values(x.raterScores).every((ratingVal) => ratingVal >= 3),
    )
    .toSorted(
      (a, b) => b.humanMean1To5 - a.humanMean1To5 || b.blend6040Score1To5 - a.blend6040Score1To5,
    )
    .slice(0, 10);

  const unanimousAiSlop = mutualMatrixItems
    .filter(
      (x) =>
        !x.isCanonicalOriginal &&
        Object.values(x.raterScores).every((ratingVal) => ratingVal === 1),
    )
    .toSorted((a, b) => b.modelComposite100 - a.modelComposite100)
    .slice(0, 12);

  const coldReaderBlindSpots =
    coldSlug !== null
      ? mutualMatrixItems
          .filter((x) => {
            const aVal = x.raterScores[authorSlug];
            const cVal = x.raterScores[coldSlug];
            return (
              x.isCanonicalOriginal &&
              aVal !== undefined &&
              cVal !== undefined &&
              aVal >= 3 &&
              cVal <= 2
            );
          })
          .toSorted(
            (a, b) =>
              a.raterScores[coldSlug]! - b.raterScores[coldSlug]! ||
              b.raterScores[authorSlug]! - a.raterScores[authorSlug]!,
          )
          .slice(0, 12)
      : [];

  const coldReaderSleepers =
    coldSlug !== null
      ? mutualMatrixItems
          .filter((x) => {
            const aVal = x.raterScores[authorSlug];
            const cVal = x.raterScores[coldSlug];
            return aVal !== undefined && cVal !== undefined && cVal >= 4 && aVal <= 2;
          })
          .toSorted(
            (a, b) =>
              b.raterScores[coldSlug]! -
              b.raterScores[authorSlug]! -
              (a.raterScores[coldSlug]! - a.raterScores[authorSlug]!),
          )
          .slice(0, 10)
      : [];

  return {
    totalRatingsCount: validRatings.length,
    distinctRatersCount: byRater.size,
    distinctRolesRatedCount: alignedByRole.size,
    sharedAnchorInterRaterCorrelation: sharedAnchorCorr,
    mutualOverlapCount: mutualRoleKeys.length,
    mutualOverlapInterRaterCorrelation: mutualOverlapCorr,
    mutualOverlapWithinAiPairwisePct: mutualWithinAiPairwisePct,
    overallHumanModelPairwiseConcordancePct: gTot > 0 ? round2((gWin / gTot) * 100) : null,
    raters,
    ppiByRegister: buildCategoryPpi(ROLE_REGISTERS, (p) => p.register),
    ppiByOntology: buildCategoryPpi(ROLE_ONTOLOGIES, (p) => p.ontology),
    ppiByWorldLayer: buildCategoryPpi(ROLE_WORLD_LAYERS, (p) => p.worldLayer),
    ppiBySyntacticFrame: buildCategoryPpi(ROLE_SYNTACTIC_FRAMES, (p) => p.syntacticFrame),
    humanLovedSleepers: sleepers,
    modelOverratedFalsePositives: falsePositives,
    deconfoundedCraftVsFamiliarity,
    consensusClassics,
    consensusAiBreakthroughs,
    unanimousAiSlop,
    coldReaderBlindSpots,
    coldReaderSleepers,
  };
}

/**
 * Pure D-optimal + High-Disagreement 120-role Calibration Pool Builder.
 * Selects:
 * - 8 Shared Scale Anchors (shown to every rater to calibrate strict vs. generous scales),
 * - 56 D-Optimal Stratified Roles spanning all 7 Comedy Tones x 3 World Layers x 3 Ontologies x 7 Syntactic Frames,
 * - 56 High-Leverage Contenders (active Bottom-15 slots + highest inter-critic disagreement & double-entendre candidates).
 */
export function buildStratifiedHumanCalibrationPool(
  candidates: ReadonlyArray<{
    readonly cardId: string;
    readonly powers: readonly [PowerName, PowerName];
    readonly flatName: string;
    readonly printName: string;
    readonly isCanonicalOriginal: boolean;
    readonly isWorkingBaselineActive: boolean;
    readonly isBottom15Slot: boolean;
    readonly ontology?: string;
    readonly worldLayer?: RoleWorldLayer;
    readonly register?: RoleComedicRegister;
    readonly humanDomain?: RoleHumanDomain;
    readonly comedicDevice?: RoleComedicDevice;
    readonly inhabitableAgency10?: number;
    readonly modelComposite100: number;
    readonly plackettLuceLogWorth?: number;
    readonly raw10?: {
      readonly grok: number;
      readonly fable: number;
      readonly astra: number;
      readonly carbon: number;
      readonly decision2: number;
    };
  }>,
  targetTotalSize = 120,
): CalibrationPoolDocument {
  const seenKey = new Set<string>();
  const normalizedAll: Array<
    Omit<CalibrationPoolRole, 'stratum' | 'isSharedAnchor'> & { readonly isBottom15Slot: boolean }
  > = [];

  for (const c of candidates) {
    const fn = c.flatName.replace(/\s+/g, ' ').trim().toLowerCase();
    const rk = `${c.cardId}::${fn}`;
    if (seenKey.has(rk)) continue;
    seenKey.add(rk);
    const ling = extractRoleLinguisticFeatures(fn);
    const rawVals = c.raw10
      ? [c.raw10.grok, c.raw10.fable, c.raw10.astra, c.raw10.carbon]
      : [7, 7, 7, 7];
    const mRaw = mean(rawVals);
    const sdRaw = Math.sqrt(
      rawVals.reduce((acc, val) => acc + (val - mRaw) ** 2, 0) / rawVals.length,
    );

    normalizedAll.push({
      roleKey: rk,
      cardId: c.cardId,
      powers: c.powers,
      flatName: fn,
      printName: c.printName,
      isCanonicalOriginal: c.isCanonicalOriginal,
      isWorkingBaselineActive: c.isWorkingBaselineActive,
      isBottom15Slot: c.isBottom15Slot,
      ontology: normalizeRoleOntology(c.ontology, c.inhabitableAgency10 ?? 8.8),
      worldLayer: c.worldLayer ?? 'universal_human_mosaic',
      register: c.register ?? 'highbrow_intellectual_wit',
      humanDomain: c.humanDomain ?? 'academia_letters',
      comedicDevice: c.comedicDevice ?? 'self_detonating_oxymoron',
      syntacticFrame: classifyRoleSyntacticFrame(fn),
      wordCount: ling.wordCount,
      isPunPlaceCliche: ling.isPunPlaceCliche,
      modelComposite100: round2(c.modelComposite100),
      plackettLuceLogWorth: round4(c.plackettLuceLogWorth ?? 0),
      criticSpreadSd10: round4(sdRaw),
    });
  }

  const picked = new Map<string, CalibrationPoolRole>();
  const add = (
    item: (typeof normalizedAll)[number],
    stratum: CalibrationStratum,
    isSharedAnchor: boolean,
  ) => {
    if (picked.has(item.roleKey)) return false;
    const { isBottom15Slot: _b, ...rest } = item;
    picked.set(item.roleKey, { ...rest, stratum, isSharedAnchor });
    return true;
  };

  // 1. Pick 8 Shared Scale Anchors spanning the full 1..5 dynamic range & key orthogonal niches
  const anchorPredicates: Array<(x: (typeof normalizedAll)[number]) => boolean> = [
    // Classic high-craft pop-mythic Oddity
    (x) => x.ontology === 'mythic_creature_or_oddity' && x.modelComposite100 >= 84,
    // Sly & mischievous compact badge
    (x) =>
      x.register === 'sly_and_mischievous' &&
      x.syntacticFrame === 'compact_archetype_np' &&
      x.modelComposite100 >= 75,
    // Cheeky / edgy boundary role
    (x) => x.register === 'transgressive_adult_boundary' && x.modelComposite100 >= 76,
    // Dry & deadpan understatement
    (x) =>
      x.register === 'deadpan_meta_restraint' &&
      x.modelComposite100 >= 65 &&
      x.modelComposite100 <= 85,
    // Diegetic Labyrinth lore institution
    (x) =>
      x.worldLayer === 'diegetic_labyrinth_lore' &&
      !x.isPunPlaceCliche &&
      x.modelComposite100 >= 80,
    // Warm / aspirational human mosaic
    (x) => x.register === 'aspirational_human_warmth' && x.modelComposite100 >= 76,
    // Participial explanation test anchor (tests Premise-Explanation Bias directly with humans!)
    (x) => x.syntacticFrame === 'participial_or_relative_clause' && x.modelComposite100 >= 70,
    // Low-craft weak literal placeholder negative scale anchor (anchors `1–2` on the 1–5 scale!)
    (x) => x.isCanonicalOriginal && x.modelComposite100 <= 32,
  ];

  for (const pred of anchorPredicates) {
    const usedCards = new Set([...picked.values()].map((p) => p.cardId));
    const hit =
      normalizedAll.find((x) => !picked.has(x.roleKey) && !usedCards.has(x.cardId) && pred(x)) ??
      normalizedAll.find((x) => !picked.has(x.roleKey) && pred(x));
    if (hit) add(hit, 'shared_scale_anchor', true);
  }

  // 2. Contested Bottom-15 Slots (current active role vs top challenger on weakest slots!)
  const bottom15Quota = Math.min(34, Math.floor((targetTotalSize - picked.size) * 0.35));
  const b15Items = normalizedAll
    .filter((x) => x.isBottom15Slot && !picked.has(x.roleKey))
    .toSorted((a, b) => b.modelComposite100 - a.modelComposite100);
  const b15PerCard = new Map<string, number>();
  for (const item of b15Items) {
    if (picked.size >= 8 + bottom15Quota) break;
    const cnt = b15PerCard.get(item.cardId) ?? 0;
    if (cnt >= 2) continue;
    if (add(item, 'contested_bottom15_contender', false)) {
      b15PerCard.set(item.cardId, cnt + 1);
    }
  }

  // 3. High Inter-Critic Disagreement & LLM Blind-Spot Probe (`criticSpreadSd10` highest!)
  const disagreeQuota = Math.min(36, Math.floor((targetTotalSize - picked.size) * 0.45));
  const targetAfterDisagree = picked.size + disagreeQuota;
  const highDisagree = normalizedAll
    .filter((x) => !picked.has(x.roleKey))
    .toSorted((a, b) => b.criticSpreadSd10 - a.criticSpreadSd10);
  const disCardCnt = new Map<string, number>();
  for (const item of highDisagree) {
    if (picked.size >= targetAfterDisagree) break;
    const cnt = disCardCnt.get(item.cardId) ?? 0;
    if (cnt >= 1) continue;
    if (add(item, 'high_disagreement_blind_spot', false)) {
      disCardCnt.set(item.cardId, cnt + 1);
    }
  }

  // 4. D-Optimal Space-Filling Greedy Pass across (Register x WorldLayer x Ontology x SyntacticFrame x ScoreDecile)
  const regTally = new Map<string, number>();
  const wlTally = new Map<string, number>();
  const ontTally = new Map<string, number>();
  const synTally = new Map<string, number>();
  const cardTally = new Map<string, number>();
  for (const p of picked.values()) {
    regTally.set(p.register, (regTally.get(p.register) ?? 0) + 1);
    wlTally.set(p.worldLayer, (wlTally.get(p.worldLayer) ?? 0) + 1);
    ontTally.set(p.ontology, (ontTally.get(p.ontology) ?? 0) + 1);
    synTally.set(p.syntacticFrame, (synTally.get(p.syntacticFrame) ?? 0) + 1);
    cardTally.set(p.cardId, (cardTally.get(p.cardId) ?? 0) + 1);
  }

  while (picked.size < targetTotalSize) {
    let best: (typeof normalizedAll)[number] | null = null;
    let bestVal = -1e9;
    for (const cand of normalizedAll) {
      if (picked.has(cand.roleKey)) continue;
      const val =
        -1.6 * (regTally.get(cand.register) ?? 0) -
        1.1 * (wlTally.get(cand.worldLayer) ?? 0) -
        1.3 * (ontTally.get(cand.ontology) ?? 0) -
        1.2 * (synTally.get(cand.syntacticFrame) ?? 0) -
        2.5 * (cardTally.get(cand.cardId) ?? 0) +
        (cand.isPunPlaceCliche ? 0.5 : 0) + // ensure a few pun-place items are tested by humans too!
        0.3 * cand.criticSpreadSd10;
      if (val > bestVal) {
        bestVal = val;
        best = cand;
      }
    }
    if (!best) break;
    if (add(best, 'd_optimal_tone_world_frame', false)) {
      regTally.set(best.register, (regTally.get(best.register) ?? 0) + 1);
      wlTally.set(best.worldLayer, (wlTally.get(best.worldLayer) ?? 0) + 1);
      ontTally.set(best.ontology, (ontTally.get(best.ontology) ?? 0) + 1);
      synTally.set(best.syntacticFrame, (synTally.get(best.syntacticFrame) ?? 0) + 1);
      cardTally.set(best.cardId, (cardTally.get(best.cardId) ?? 0) + 1);
    }
  }

  const finalRoles = [...picked.values()];
  return {
    poolId: 'human-role-calibration-pool-v1-bibd-120',
    generatedAt: new Date().toISOString(),
    defaultSessionSize: finalRoles.length,
    sharedAnchorCount: finalRoles.filter((r) => r.isSharedAnchor).length,
    totalPoolSize: finalRoles.length,
    roles: finalRoles,
  };
}
