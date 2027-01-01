import { untrack } from 'svelte';

export interface QuerySpec<T> {
  /** Exact cache key (e.g. `lllab:rules:mp`). */
  readonly key: string;
  /** Group invalidation key matching `revalidateQueries([baseKey])` (e.g. `lllab:rules`). */
  readonly baseKey: string;
  readonly fetcher: () => Promise<T>;
  /** Typed slot accessor owned by `createQueryFamily`, eliminating unsafe casts. */
  readonly store: QueryFamilyStore<T>;
}

export interface QueryResult<T> {
  readonly data: T | undefined;
  readonly loading: boolean;
  readonly error: unknown;
  readonly updatedAt: number;
  refetch(): Promise<T>;
}

/**
 * Per-key reactive slot holding large immutable API payloads in `$state.raw`.
 * Updating or invalidating one query never wakes unrelated queries.
 */
class QuerySlot<T> {
  data = $state.raw<T | undefined>(undefined);
  error = $state.raw<unknown>(undefined);
  loading = $state(false);
  updatedAt = $state(0);
  version = $state(0);
  hasValue = false;
  fetchedVersion = -1;
  latestSeq = 0;
  inFlight: Promise<T> | null = null;
}

class QueryFamilyStore<T> {
  readonly #slots = new Map<string, QuerySlot<T>>();

  slot(key: string): QuerySlot<T> {
    let entry = this.#slots.get(key);
    if (!entry) {
      entry = new QuerySlot<T>();
      this.#slots.set(key, entry);
    }
    return entry;
  }

  invalidateAll(): void {
    for (const entry of this.#slots.values()) {
      entry.version += 1;
      entry.inFlight = null;
    }
  }

  clear(): void {
    this.#slots.clear();
  }
}

const familiesByBaseKey = new Map<string, Set<{ invalidateAll(): void; clear(): void }>>();

/**
 * Creates a soundly typed query family backed by per-key `$state.raw` slots.
 * Registers its base key for targeted `revalidateQueries([baseKey])` invalidation.
 */
export function createQueryFamily<T>(baseKey: string): QueryFamilyStore<T> {
  const store = new QueryFamilyStore<T>();
  let group = familiesByBaseKey.get(baseKey);
  if (!group) {
    group = new Set();
    familiesByBaseKey.set(baseKey, group);
  }
  group.add(store);
  return store;
}

function executeFetch<T>(
  slot: QuerySlot<T>,
  fetcher: () => Promise<T>,
  force: boolean,
): Promise<T> {
  if (!force && slot.inFlight) {
    return slot.inFlight;
  }
  if (!force && slot.hasValue && slot.fetchedVersion === slot.version && slot.data !== undefined) {
    return Promise.resolve(slot.data);
  }

  const targetVersion = slot.version;
  const seq = ++slot.latestSeq;
  slot.loading = true;
  slot.error = undefined;

  const promise = fetcher()
    .then((result) => {
      if (slot.latestSeq === seq && (slot.inFlight === promise || slot.version === targetVersion)) {
        slot.data = result;
        slot.hasValue = true;
        slot.error = undefined;
        slot.updatedAt = Date.now();
        slot.fetchedVersion = targetVersion;
      }
      return result;
    })
    .catch((err: unknown) => {
      if (slot.latestSeq === seq && (slot.inFlight === promise || slot.version === targetVersion)) {
        slot.error = err;
        slot.fetchedVersion = targetVersion;
      }
      throw err;
    })
    .finally(() => {
      if (slot.inFlight === promise) {
        slot.inFlight = null;
      }
      if (slot.latestSeq === seq) {
        slot.loading = false;
      }
    });

  slot.inFlight = promise;
  return promise;
}

/**
 * Deduplicated eager fetch into the shared Runes query cache.
 */
export function prefetchQuery<T>(spec: QuerySpec<T>): Promise<T> {
  const slot = spec.store.slot(spec.key);
  return executeFetch(slot, spec.fetcher, false);
}

/**
 * Invalidates all cached queries whose `baseKey` matches any entry in `keys`.
 * Bumping per-slot `version` triggers active `useQuery` subscribers for only those keys.
 */
export function revalidateQueries(keys: readonly string[]): void {
  if (keys.length === 0) return;
  for (const key of keys) {
    const group = familiesByBaseKey.get(key);
    if (!group) continue;
    for (const store of group) {
      store.invalidateAll();
    }
  }
}

/**
 * Clears all cached query slots (intended for isolated unit tests).
 */
export function resetQueryCache(): void {
  for (const group of familiesByBaseKey.values()) {
    for (const store of group) {
      store.clear();
    }
  }
}

/**
 * Reactive Runes query hook backed by per-key `$state.raw` slots.
 * Call during component initialization (or inside `$effect.root`).
 */
export function useQuery<T>(specGetter: () => QuerySpec<T> | null): QueryResult<T> {
  const active = $derived.by(() => {
    const spec = specGetter();
    if (!spec) return null;
    const slot = spec.store.slot(spec.key);
    return { spec, slot };
  });

  $effect(() => {
    const current = active;
    if (!current) return;
    const { spec, slot } = current;
    const ver = slot.version;
    untrack(() => {
      if (slot.hasValue && slot.fetchedVersion === ver) return;
      if (slot.inFlight) return;
      void executeFetch(slot, spec.fetcher, false).catch(() => {
        // Error state is stored reactively on `slot.error`.
      });
    });
  });

  return {
    get data() {
      return active?.slot.data;
    },
    get loading() {
      const current = active;
      if (!current) return false;
      return current.slot.loading || (!current.slot.hasValue && current.slot.error === undefined);
    },
    get error() {
      return active?.slot.error;
    },
    get updatedAt() {
      return active?.slot.updatedAt ?? 0;
    },
    refetch(): Promise<T> {
      const current = untrack(() => active);
      if (!current) {
        return Promise.reject(new Error('Cannot refetch an inactive query'));
      }
      current.slot.version += 1;
      return executeFetch(current.slot, current.spec.fetcher, true);
    },
  };
}
