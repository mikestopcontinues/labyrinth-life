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

export type HumanRoleRatingError =
  | { readonly kind: 'empty-rater-name'; readonly message: string }
  | { readonly kind: 'invalid-rating'; readonly rating: number; readonly message: string };

export type UpsertHumanRoleRatingResult =
  | { readonly ok: true; readonly value: HumanRoleRatingsStore }
  | { readonly ok: false; readonly error: HumanRoleRatingError };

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
): UpsertHumanRoleRatingResult {
  const cleanName = input.raterName.trim();
  const slug = normalizeRaterSlug(cleanName);
  if (!slug) {
    return {
      ok: false,
      error: {
        kind: 'empty-rater-name',
        message: 'Rater name cannot be empty.',
      },
    };
  }
  const rating = Math.round(input.rating1To5);
  if (!Number.isFinite(input.rating1To5) || rating < 1 || rating > 5) {
    return {
      ok: false,
      error: {
        kind: 'invalid-rating',
        rating: input.rating1To5,
        message: `Rating must be an integer 1..5, received ${String(input.rating1To5)}.`,
      },
    };
  }
  const nowIso = input.nowIso ?? new Date().toISOString();
  const cleanResponseMs =
    input.responseMs !== undefined && Number.isFinite(input.responseMs)
      ? Math.max(0, Math.round(input.responseMs))
      : undefined;
  const nextEntry: HumanRoleRatingEntry = {
    raterName: cleanName,
    raterSlug: slug,
    roleKey: input.roleKey,
    cardId: input.cardId,
    flatName: input.flatName,
    rating1To5: rating,
    ...(cleanResponseMs !== undefined ? { responseMs: cleanResponseMs } : {}),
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
    ok: true,
    value: {
      version: 1,
      updatedAt: nowIso,
      ratings: nextRatings,
    },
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
