import type { HumanRoleRatingsStore } from './humanRoleRaterSchemas';

export * from './humanRoleRaterDeck';
export * from './humanRoleRaterSchemas';

export function emptyHumanRoleRatingsStore(
  nowIso = new Date().toISOString(),
): HumanRoleRatingsStore {
  return {
    version: 1,
    updatedAt: nowIso,
    ratings: [],
  };
}
