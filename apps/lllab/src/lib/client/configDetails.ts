import { createEffect, createSignal, untrack } from 'solid-js';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';
import { fetchConfigDetails } from '~/lib/client/api';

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
  readonly isNotFound: (key: string | null | undefined) => boolean;
  readonly errorFor: (key: string | null | undefined) => string | null;
  readonly lastError: () => string | null;
  readonly clearError: () => void;
}

/**
 * Reactive cache of per-config drilldown details (`cells`, `cohorts`, `poll`, `frictions`).
 * Seeds synchronously from preloaded `initialDetails`, lazily fetches missing keys via RPC,
 * guards writes against stale `(epoch, version)` responses, tracks `not-found`/`error` keys
 * per version so missing keys never refetch infinitely, and surfaces RPC errors cleanly.
 */
export function useConfigDetails(
  getInitial: () => Readonly<Record<string, JointConfigDetail>>,
  getWantedKeys: () => readonly (string | null | undefined)[],
  getEpoch?: () => DatasetEpoch | null | undefined,
  getVersion?: () => string | null | undefined,
): ConfigDetailsLookup {
  const [extra, setExtra] = createSignal<Record<string, CachedDetailEntry>>({});
  const [settledFailures, setSettledFailures] = createSignal<Record<string, SettledFailureEntry>>(
    {},
  );
  const [lastError, setLastError] = createSignal<string | null>(null);
  const inFlight = new Set<string>();

  const lookupFn = (key: string | null | undefined): JointConfigDetail | null => {
    if (!key) return null;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const cached = extra()[cacheKey(ep, key)];
    const initial = getInitial()[key];
    // Prefer fresh SSR/query initialDetails when the cached RPC copy is from an older dataset version.
    if (cached && (!initial || cached.version === curVer)) {
      return cached.detail;
    }
    return initial ?? cached?.detail ?? null;
  };

  const isNotFound = (key: string | null | undefined): boolean => {
    if (!key) return false;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const entry = settledFailures()[cacheKey(ep, key)];
    return Boolean(entry && entry.version === curVer && entry.kind === 'not-found');
  };

  const errorFor = (key: string | null | undefined): string | null => {
    if (!key) return null;
    const ep = getEpoch?.() ?? undefined;
    const curVer = getVersion?.() ?? '';
    const entry = settledFailures()[cacheKey(ep, key)];
    return entry && entry.version === curVer && entry.kind === 'error' ? entry.message : null;
  };

  const clearError = () => {
    setLastError(null);
  };

  createEffect(
    () => {
      const ep = getEpoch?.() ?? undefined;
      const curVer = getVersion?.() ?? '';
      const initial = getInitial();
      const loaded = extra();
      const failures = settledFailures();
      const missing: string[] = [];
      let hasWantedError = false;
      for (const k of getWantedKeys()) {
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
      return { ep, curVer, missing, hasWantedError };
    },
    ({ ep, curVer, missing, hasWantedError }) => {
      if (typeof window === 'undefined') return;
      if (missing.length === 0) {
        if (!hasWantedError) setLastError(null);
        return;
      }
      for (const k of missing) inFlight.add(`${cacheKey(ep, k)}@${curVer}`);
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

          if (foundKeys.length > 0) {
            setExtra((prev) => {
              const next = { ...prev };
              for (const k of foundKeys) {
                next[cacheKey(ep, k)] = { version: curVer, detail: fetched[k]! };
              }
              return next;
            });
          }

          let nextFailuresSnapshot = untrack(settledFailures);
          if (missingKeys.length > 0 || foundKeys.length > 0) {
            setSettledFailures((prev) => {
              let changed = false;
              const next = { ...prev };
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
              nextFailuresSnapshot = changed ? next : prev;
              return nextFailuresSnapshot;
            });
          }

          // Preserve `lastError` if another currently wanted key is still failed for this version.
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
            setLastError(null);
          } else if (untrack(lastError) !== null) {
            setLastError(remainingError);
          }
        })
        .catch((err: unknown) => {
          const latestEpoch = untrack(() => getEpoch?.() ?? undefined);
          const latestVer = untrack(() => getVersion?.() ?? '');
          if (latestEpoch !== ep || latestVer !== curVer) return;
          const message = err instanceof Error ? err.message : 'Failed to load config details.';
          setLastError(message);
          setSettledFailures((prev) => {
            const next = { ...prev };
            for (const k of missing) {
              next[cacheKey(ep, k)] = { kind: 'error', version: curVer, message };
            }
            return next;
          });
        })
        .finally(() => {
          for (const k of missing) inFlight.delete(`${cacheKey(ep, k)}@${curVer}`);
        });
    },
  );

  return Object.assign(lookupFn, { isNotFound, errorFor, lastError, clearError });
}
