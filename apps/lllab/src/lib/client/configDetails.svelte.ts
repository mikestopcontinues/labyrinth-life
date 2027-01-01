import { untrack } from 'svelte';
import { fetchConfigDetails } from '~/lib/client/api';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';

const cacheKey = (epoch: DatasetEpoch | undefined, key: string) => `${epoch ?? 'auto'}:${key}`;

interface CachedDetailEntry {
  readonly version: string;
  readonly detail: JointConfigDetail;
}

type SettledFailureEntry =
  | { readonly kind: 'not-found'; readonly version: string }
  | { readonly kind: 'error'; readonly version: string; readonly message: string };

export interface ConfigDetailsLookup {
  (key: string | null | undefined): JointConfigDetail | null;
  readonly isPending: (key: string | null | undefined) => boolean;
  readonly isNotFound: (key: string | null | undefined) => boolean;
  readonly errorFor: (key: string | null | undefined) => string | null;
  readonly lastError: string | null;
  readonly clearError: () => void;
}

/**
 * Svelte 5 Runes reactive cache of per-config drilldown details (`cells`, `cohorts`, `poll`,
 * `frictions`). Seeds from preloaded `initialDetails`, lazily fetches missing keys via RPC,
 * guards writes against stale `(epoch, version)` responses, and tracks failures per version so
 * missing keys never refetch infinitely.
 */
export function useConfigDetails(
  getInitial: () => Readonly<Record<string, JointConfigDetail>>,
  getWantedKeys: () => readonly (string | null | undefined)[],
  getEpoch?: () => DatasetEpoch | null | undefined,
  getVersion?: () => string | null | undefined,
): ConfigDetailsLookup {
  let extra = $state.raw<Record<string, CachedDetailEntry>>({});
  let settledFailures = $state.raw<Record<string, SettledFailureEntry>>({});
  let pendingKeys = $state.raw<ReadonlySet<string>>(new Set());
  let lastError = $state<string | null>(null);
  const inFlight = new Set<string>();

  const lookupFn = (key: string | null | undefined): JointConfigDetail | null => {
    if (!key) return null;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const cached = extra[cacheKey(ep, key)];
    const initial = getInitial()[key];
    if (cached && (!initial || cached.version === curVer)) {
      return cached.detail;
    }
    return initial ?? cached?.detail ?? null;
  };

  const isPending = (key: string | null | undefined): boolean => {
    if (!key) return false;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    return pendingKeys.has(`${cacheKey(ep, key)}@${curVer}`);
  };

  const isNotFound = (key: string | null | undefined): boolean => {
    if (!key) return false;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const entry = settledFailures[cacheKey(ep, key)];
    return Boolean(entry && entry.version === curVer && entry.kind === 'not-found');
  };

  const errorFor = (key: string | null | undefined): string | null => {
    if (!key) return null;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const entry = settledFailures[cacheKey(ep, key)];
    return entry && entry.version === curVer && entry.kind === 'error' ? entry.message : null;
  };

  const clearError = () => {
    lastError = null;
  };

  $effect(() => {
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const initial = getInitial();
    const wanted = getWantedKeys();
    const loaded = extra;
    const failures = settledFailures;

    const missing: string[] = [];
    let hasWantedError = false;
    for (const k of wanted) {
      if (!k) continue;
      const ck = cacheKey(ep, k);
      const failure = failures[ck];
      const hasFreshFailure = Boolean(failure && failure.version === curVer);
      if (hasFreshFailure && failure?.kind === 'error') {
        hasWantedError = true;
      }
      const flightKey = `${ck}@${curVer}`;
      if (inFlight.has(flightKey)) continue;
      const cached = loaded[ck];
      const hasFreshCached = Boolean(cached && cached.version === curVer);
      const hasInitial = Boolean(initial[k]);
      if (hasFreshCached || hasInitial || hasFreshFailure) continue;
      if (!missing.includes(k)) missing.push(k);
    }

    if (typeof window === 'undefined') return;
    if (missing.length === 0) {
      if (!hasWantedError) {
        untrack(() => {
          lastError = null;
        });
      }
      return;
    }

    const flightKeys = missing.map((k) => `${cacheKey(ep, k)}@${curVer}`);
    for (const fk of flightKeys) inFlight.add(fk);
    untrack(() => {
      const nextPending = new Set(pendingKeys);
      for (const fk of flightKeys) nextPending.add(fk);
      pendingKeys = nextPending;
    });

    void fetchConfigDetails(missing, ep ?? null)
      .then((fetched) => {
        const latestEpoch = untrack(() => getEpoch?.() ?? undefined);
        const latestVer = untrack(() => getVersion?.() ?? '');
        if (latestEpoch !== ep || latestVer !== curVer) return;

        const foundKeys: string[] = [];
        const missingKeys: string[] = [];
        for (const k of missing) {
          if (Object.hasOwn(fetched, k) && fetched[k] !== undefined) {
            foundKeys.push(k);
          } else {
            missingKeys.push(k);
          }
        }

        if (foundKeys.length > 0 || missingKeys.length > 0) {
          const prev = untrack(() => extra);
          let changed = false;
          const next = { ...prev };
          for (const k of foundKeys) {
            next[cacheKey(ep, k)] = { version: curVer, detail: fetched[k]! };
            changed = true;
          }
          for (const k of missingKeys) {
            const ck = cacheKey(ep, k);
            if (ck in next) {
              delete next[ck];
              changed = true;
            }
          }
          if (changed) extra = next;
        }

        let nextFailuresSnapshot = untrack(() => settledFailures);
        if (missingKeys.length > 0 || foundKeys.length > 0) {
          let changed = false;
          const next = { ...nextFailuresSnapshot };
          for (const k of foundKeys) {
            const ck = cacheKey(ep, k);
            if (ck in next) {
              delete next[ck];
              changed = true;
            }
          }
          for (const k of missingKeys) {
            next[cacheKey(ep, k)] = { kind: 'not-found', version: curVer };
            changed = true;
          }
          if (changed) {
            nextFailuresSnapshot = next;
            settledFailures = next;
          }
        }

        const currentWanted = untrack(() => getWantedKeys());
        let remainingError: string | null = null;
        for (const wk of currentWanted) {
          if (!wk) continue;
          const f = nextFailuresSnapshot[cacheKey(ep, wk)];
          if (f && f.version === curVer && f.kind === 'error') {
            remainingError = f.message;
            break;
          }
        }
        if (remainingError === null) {
          lastError = null;
        } else if (untrack(() => lastError) !== null) {
          lastError = remainingError;
        }
      })
      .catch((err: unknown) => {
        const latestEpoch = untrack(() => getEpoch?.() ?? undefined);
        const latestVer = untrack(() => getVersion?.() ?? '');
        if (latestEpoch !== ep || latestVer !== curVer) return;
        const message = err instanceof Error ? err.message : 'Failed to load config details.';
        lastError = message;
        const next = { ...untrack(() => settledFailures) };
        for (const k of missing) {
          next[cacheKey(ep, k)] = { kind: 'error', version: curVer, message };
        }
        settledFailures = next;
      })
      .finally(() => {
        for (const fk of flightKeys) inFlight.delete(fk);
        const nextPending = new Set(untrack(() => pendingKeys));
        for (const fk of flightKeys) nextPending.delete(fk);
        pendingKeys = nextPending;
      });
  });

  const initialLastError: string | null = null;
  const lookup: ConfigDetailsLookup = Object.assign(lookupFn, {
    isPending,
    isNotFound,
    errorFor,
    clearError,
    lastError: initialLastError,
  });
  Object.defineProperty(lookup, 'lastError', {
    get(): string | null {
      return lastError;
    },
    enumerable: true,
  });
  return lookup;
}
