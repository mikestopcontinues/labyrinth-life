import {
  normalizeRaterSlug,
  type CalibrationPoolRole,
  type HumanRoleRatingsStore,
} from './humanRoleRaterSchemas';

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

function pickBestFrom(
  bucket: CalibrationPoolRole[],
  prev1: CalibrationPoolRole | undefined,
  prev2: CalibrationPoolRole | undefined,
): CalibrationPoolRole | null {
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
