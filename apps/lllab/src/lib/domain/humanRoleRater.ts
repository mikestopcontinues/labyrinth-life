import * as v from 'valibot';
import { humanCategory } from './roleHealth';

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

export const RATER_ONTOLOGIES = [
  'human_vocational_aspirational',
  'human_relational_persona',
  'mythic_creature_or_oddity',
] as const;

export const RATER_WORLD_LAYERS = [
  'universal_human_mosaic',
  'diegetic_labyrinth_lore',
  'life_navigation_metaphor',
] as const;

export const RATER_REGISTERS = [
  'highbrow_intellectual_wit',
  'wry_institutional_civic_satire',
  'transgressive_adult_boundary',
  'sly_and_mischievous',
  'deadpan_meta_restraint',
  'aspirational_human_warmth',
  'absurdist_mythic_play',
] as const;

export const RATER_SYNTACTIC_FRAMES = [
  'compact_archetype_np',
  'genitive_of_title',
  'named_character_vignette',
  'parenthetical_or_appositive_twist',
  'participial_or_relative_clause',
  'possessive_genitive_title',
  'prepositional_trait_portrait',
] as const;

export const RATING_SCALE_OPTIONS = [
  { value: 1, keycap: '1', label: 'Dislike', shortLabel: 'Dislike' },
  { value: 2, keycap: '2', label: 'Meh', shortLabel: 'Meh' },
  { value: 3, keycap: '3', label: 'Solid', shortLabel: 'Solid' },
  { value: 4, keycap: '4', label: 'Really like', shortLabel: 'Like' },
  { value: 5, keycap: '5', label: 'Love / classic', shortLabel: 'Love' },
] as const;

export const SYNTACTIC_FRAME_LABELS: Readonly<Record<string, string>> = {
  compact_archetype_np: 'Short title ("the maze pope")',
  genitive_of_title: '"… of …" title',
  named_character_vignette: 'Named character ("Minotaur Jackson")',
  parenthetical_or_appositive_twist: 'Comma / parenthetical twist',
  participial_or_relative_clause: 'Action / "who…" clause',
  possessive_genitive_title: 'Possessive title ("someone’s …")',
  prepositional_trait_portrait: 'Trait portrait ("with / in / on …")',
};

export function humanSyntacticFrame(slug: string): string {
  return SYNTACTIC_FRAME_LABELS[slug] ?? slug.replaceAll('_', ' ');
}

export function humanRaterCategory(slug: string): string {
  return SYNTACTIC_FRAME_LABELS[slug] ?? humanCategory(slug);
}

export const CalibrationPoolRoleSchema = v.object({
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  printName: v.string(),
  isCanonicalOriginal: v.boolean(),
  isWorkingBaselineActive: v.boolean(),
  stratum: v.picklist(CALIBRATION_STRATA),
  isSharedAnchor: v.boolean(),
  ontology: v.string(),
  worldLayer: v.string(),
  register: v.string(),
  humanDomain: v.string(),
  comedicDevice: v.string(),
  syntacticFrame: v.string(),
  wordCount: v.number(),
  isPunPlaceCliche: v.boolean(),
  modelComposite100: v.number(),
  plackettLuceLogWorth: v.optional(v.number(), 0),
  criticSpreadSd10: v.optional(v.number(), 0),
});
export type CalibrationPoolRole = v.InferOutput<typeof CalibrationPoolRoleSchema>;

export const CalibrationPoolDocumentSchema = v.object({
  poolId: v.string(),
  generatedAt: v.string(),
  defaultSessionSize: v.number(),
  sharedAnchorCount: v.number(),
  totalPoolSize: v.number(),
  roles: v.array(CalibrationPoolRoleSchema),
});
export type CalibrationPoolDocument = v.InferOutput<typeof CalibrationPoolDocumentSchema>;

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

export const UpsertHumanRoleRatingInputSchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  flatName: v.string(),
  rating1To5: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(5)),
  responseMs: v.optional(v.pipe(v.number(), v.minValue(0))),
});
export type UpsertHumanRoleRatingInput = v.InferOutput<typeof UpsertHumanRoleRatingInputSchema>;

export const RemoveHumanRoleRatingInputSchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
});
export type RemoveHumanRoleRatingInput = v.InferOutput<typeof RemoveHumanRoleRatingInputSchema>;

export function emptyHumanRoleRatingsStore(
  nowIso = new Date().toISOString(),
): HumanRoleRatingsStore {
  return {
    version: 1,
    updatedAt: nowIso,
    ratings: [],
  };
}

export function normalizeRaterSlug(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

/**
 * Upserts a human `1–5` rating for `(raterSlug, roleKey)` immutably (revising in place if the same
 * person steps back and changes their rating on a card).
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
 * Removes a rater's rating on a specific `roleKey`.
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
 * Selects a balanced, zero-repeat session deck (defaulting to all remaining unrated roles in the
 * pool so raters flow continuously through all 120 roles unless they leave the page):
 * 1. Includes any of the 8 shared scale-calibration anchors this rater hasn't rated yet.
 * 2. Fills remaining slots greedily minimizing existing human exposure count across the pool
 *    while maximizing stratum/register/syntactic-frame spread and avoiding duplicate `cardId`s.
 * 3. Sequences the stream so all unrated shared anchors land interleaved across the front third
 *    (guaranteeing scale calibration even if someone leaves early), while preventing adjacent
 *    duplicate `cardId`s or 3 identical `register` tones in a row.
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
  const slug = normalizeRaterSlug(params.raterName || 'guest') || 'guest';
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

  // Step 3: Anti-clumping sequence ordering with unrated shared anchors interleaved across the
  // front third of the stream so even partial sessions still cover the 8 scale anchors.
  const anchorsRemaining = chosen
    .filter((c) => c.isSharedAnchor)
    .toSorted((a, b) => (jitter.get(a.roleKey) ?? 0) - (jitter.get(b.roleKey) ?? 0));
  const nonAnchorsRemaining = chosen
    .filter((c) => !c.isSharedAnchor)
    .toSorted((a, b) => (jitter.get(a.roleKey) ?? 0) - (jitter.get(b.roleKey) ?? 0));

  const totalCount = chosen.length;
  const anchorCount = anchorsRemaining.length;
  const frontThirdLimit = Math.min(totalCount, Math.max(anchorCount, Math.ceil(totalCount / 3)));
  const anchorTargetSlots = new Set<number>();
  if (anchorCount > 0) {
    for (let k = 0; k < anchorCount; k++) {
      let slot = Math.floor(((k + 0.5) * frontThirdLimit) / anchorCount);
      while (anchorTargetSlots.has(slot) && slot + 1 < frontThirdLimit) slot++;
      while (anchorTargetSlots.has(slot) && slot > 0) slot--;
      anchorTargetSlots.add(slot);
    }
  }

  const pickBestFrom = (
    bucket: CalibrationPoolRole[],
    prev1: CalibrationPoolRole | undefined,
    prev2: CalibrationPoolRole | undefined,
  ): CalibrationPoolRole | null => {
    if (bucket.length === 0) return null;
    let pickIdx = bucket.findIndex(
      (c) =>
        c.cardId !== prev1?.cardId &&
        !(c.register === prev1?.register && c.register === prev2?.register),
    );
    if (pickIdx < 0) {
      pickIdx = bucket.findIndex((c) => c.cardId !== prev1?.cardId);
    }
    if (pickIdx < 0) pickIdx = 0;
    return bucket.splice(pickIdx, 1)[0] ?? null;
  };

  const sequenced: CalibrationPoolRole[] = [];
  for (let pos = 0; pos < totalCount; pos++) {
    const prev1 = sequenced[sequenced.length - 1];
    const prev2 = sequenced[sequenced.length - 2];
    const preferAnchor =
      anchorsRemaining.length > 0 &&
      (anchorTargetSlots.has(pos) || nonAnchorsRemaining.length === 0);
    const picked = preferAnchor
      ? (pickBestFrom(anchorsRemaining, prev1, prev2) ??
        pickBestFrom(nonAnchorsRemaining, prev1, prev2))
      : (pickBestFrom(nonAnchorsRemaining, prev1, prev2) ??
        pickBestFrom(anchorsRemaining, prev1, prev2));
    if (picked) sequenced.push(picked);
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
  readonly favoriteTone: string | null;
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

export interface RoleDisagreementItem {
  readonly roleKey: string;
  readonly cardId: string;
  readonly powers: readonly [string, string];
  readonly flatName: string;
  readonly humanMean1To5: number;
  readonly modelComposite100: number;
  readonly raterCount: number;
}

export interface HumanPpiCalibrationSummary {
  readonly totalRatingsCount: number;
  readonly distinctRatersCount: number;
  readonly distinctRolesRatedCount: number;
  readonly sharedAnchorInterRaterCorrelation: number | null;
  readonly overallHumanModelPairwiseConcordancePct: number | null;
  readonly raters: readonly RaterProfileSummary[];
  readonly ppiByRegister: readonly CategoryPpiShift[];
  readonly ppiByOntology: readonly CategoryPpiShift[];
  readonly ppiByWorldLayer: readonly CategoryPpiShift[];
  readonly ppiBySyntacticFrame: readonly CategoryPpiShift[];
  readonly humanLovedSleepers: readonly RoleDisagreementItem[];
  readonly modelOverratedFalsePositives: readonly RoleDisagreementItem[];
}

/**
 * Maps `modelComposite100` (`[0, 100]`) onto the equivalent `1..5` human liking scale (`[1.15, 4.85]`)
 * so `PPI++` residuals `Delta = y_human_aligned - y_hat_LLM` are directly interpretable in `1–5` units.
 */
export function mapModelComposite100To1To5(composite100: number): number {
  return round4(clamp(1.15 + 3.7 * clamp((composite100 - 25) / 68, 0, 1), 1.0, 5.0));
}

/**
 * Computes multi-rater anchor-aligned scale calibration + Prediction-Powered Inference (`PPI++`)
 * bias rectifiers across Comedy Tone, Who You Play, World & Setting, and Syntactic Shape,
 * plus top human-loved sleepers and model-overrated false positives.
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
      overallHumanModelPairwiseConcordancePct: null,
      raters: [],
      ppiByRegister: [],
      ppiByOntology: [],
      ppiByWorldLayer: [],
      ppiBySyntacticFrame: [],
      humanLovedSleepers: [],
      modelOverratedFalsePositives: [],
    };
  }

  const byRater = new Map<string, HumanRoleRatingEntry[]>();
  for (const r of validRatings) {
    const arr = byRater.get(r.raterSlug) ?? [];
    arr.push(r);
    byRater.set(r.raterSlug, arr);
  }

  const anchorRatingsByKey = new Map<string, number[]>();
  for (const r of validRatings) {
    const item = poolByKey.get(r.roleKey);
    if (!item?.isSharedAnchor) continue;
    const arr = anchorRatingsByKey.get(r.roleKey) ?? [];
    arr.push(r.rating1To5);
    anchorRatingsByKey.set(r.roleKey, arr);
  }
  const anchorGroupMean = new Map<string, number>(
    [...anchorRatingsByKey.entries()].map(([k, xs]) => [k, mean(xs)]),
  );

  // Empirical-Bayes shrunk rater intercept offset (`shrink = n_anc / (n_anc + 3)`)
  const raterOffset = new Map<string, number>();
  for (const [slug, list] of byRater.entries()) {
    const diffs: number[] = [];
    for (const r of list) {
      const gm = anchorGroupMean.get(r.roleKey);
      if (gm !== undefined) diffs.push(r.rating1To5 - gm);
    }
    const shrink = diffs.length / (diffs.length + 3);
    raterOffset.set(slug, diffs.length > 0 ? round4(shrink * mean(diffs)) : 0);
  }

  const raters: RaterProfileSummary[] = [...byRater.entries()]
    .map(([slug, list]) => {
      const latest = list.toSorted((a, b) => b.ratedAt.localeCompare(a.ratedAt))[0]!;
      const vals = list.map((x) => x.rating1To5);
      const m = mean(vals);
      const sd =
        vals.length > 1
          ? Math.sqrt(vals.reduce((acc, val) => acc + (val - m) ** 2, 0) / (vals.length - 1))
          : 0;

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

      const byTone = new Map<string, number[]>();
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

  // Inter-rater correlation on shared anchors (when >= 2 raters share >= 4 anchor pairs)
  let sharedAnchorCorr: number | null = null;
  if (byRater.size >= 2) {
    const pairsX: number[] = [];
    const pairsY: number[] = [];
    const slugs = [...byRater.keys()];
    for (let a = 0; a < slugs.length; a++) {
      for (let b = a + 1; b < slugs.length; b++) {
        const mapA = new Map(byRater.get(slugs[a]!)!.map((r) => [r.roleKey, r.rating1To5]));
        const mapB = new Map(byRater.get(slugs[b]!)!.map((r) => [r.roleKey, r.rating1To5]));
        for (const [rk, va] of mapA.entries()) {
          if (!poolByKey.get(rk)?.isSharedAnchor) continue;
          const vb = mapB.get(rk);
          if (vb !== undefined) {
            pairsX.push(va - (raterOffset.get(slugs[a]!) ?? 0));
            pairsY.push(vb - (raterOffset.get(slugs[b]!) ?? 0));
          }
        }
      }
    }
    if (pairsX.length >= 4) {
      const mx = mean(pairsX);
      const my = mean(pairsY);
      let num = 0;
      let dx = 0;
      let dy = 0;
      for (let i = 0; i < pairsX.length; i++) {
        const u = pairsX[i]! - mx;
        const w = pairsY[i]! - my;
        num += u * w;
        dx += u * u;
        dy += w * w;
      }
      if (dx > 1e-6 && dy > 1e-6) {
        sharedAnchorCorr = round4(num / Math.sqrt(dx * dy));
      }
    }
  }

  const alignedByRole = new Map<string, number[]>();
  for (const r of validRatings) {
    const aligned = clamp(r.rating1To5 - (raterOffset.get(r.raterSlug) ?? 0), 1, 5);
    const arr = alignedByRole.get(r.roleKey) ?? [];
    arr.push(aligned);
    alignedByRole.set(r.roleKey, arr);
  }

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

  const buildCategoryPpi = (
    keys: readonly string[],
    pickKey: (p: CalibrationPoolRole) => string,
  ): CategoryPpiShift[] => {
    const allKeys = [...new Set([...keys, ...params.pool.map(pickKey)])];
    return allKeys
      .map((cat) => {
        const obs: { h: number; m: number; diff: number }[] = [];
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
  };

  const sleepers: RoleDisagreementItem[] = ratedEntries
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

  const falsePositives: RoleDisagreementItem[] = ratedEntries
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

  return {
    totalRatingsCount: validRatings.length,
    distinctRatersCount: byRater.size,
    distinctRolesRatedCount: alignedByRole.size,
    sharedAnchorInterRaterCorrelation: sharedAnchorCorr,
    overallHumanModelPairwiseConcordancePct: gTot > 0 ? round2((gWin / gTot) * 100) : null,
    raters,
    ppiByRegister: buildCategoryPpi(RATER_REGISTERS, (p) => p.register),
    ppiByOntology: buildCategoryPpi(RATER_ONTOLOGIES, (p) => p.ontology),
    ppiByWorldLayer: buildCategoryPpi(RATER_WORLD_LAYERS, (p) => p.worldLayer),
    ppiBySyntacticFrame: buildCategoryPpi(RATER_SYNTACTIC_FRAMES, (p) => p.syntacticFrame),
    humanLovedSleepers: sleepers,
    modelOverratedFalsePositives: falsePositives,
  };
}
