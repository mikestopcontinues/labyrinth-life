import {
  normalizeRaterSlug,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
} from './humanRoleRaterSchemas';

export * from './humanRoleRaterDeck';
export * from './humanRoleRaterSchemas';
export * from './humanRoleRaterStats';

export function emptyHumanRoleRatingsStore(
  nowIso = new Date().toISOString(),
): HumanRoleRatingsStore {
  return {
    version: 1,
    updatedAt: nowIso,
    ratings: [],
  };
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
