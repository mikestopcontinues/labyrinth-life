import { createEffect, createSignal } from 'solid-js';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';
import { fetchConfigDetails } from '~/lib/server/rpc';

const cacheKey = (epoch: DatasetEpoch | undefined, key: string) => `${epoch ?? 'auto'}:${key}`;

interface CachedDetailEntry {
  readonly version: string;
  readonly detail: JointConfigDetail;
}

/**
 * Reactive cache of per-config drilldown details (`cells`, `cohorts`, `poll`, `frictions`).
 * Seeds synchronously from SSR-preloaded `initialDetails`, lazily fetches missing keys via RPC,
 * and seamlessly re-fetches active keys in the background whenever `getVersion` advances
 * (for example, after a new GPU batch writes fresh target measurements to SQLite).
 */
export function useConfigDetails(
  getInitial: () => Readonly<Record<string, JointConfigDetail>>,
  getWantedKeys: () => readonly (string | null | undefined)[],
  getEpoch?: () => DatasetEpoch | null | undefined,
  getVersion?: () => string | null | undefined,
): (key: string | null | undefined) => JointConfigDetail | null {
  const [extra, setExtra] = createSignal<Record<string, CachedDetailEntry>>({});
  const inFlight = new Set<string>();

  const lookup = (key: string | null | undefined): JointConfigDetail | null => {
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

  createEffect(
    () => {
      const ep = getEpoch?.() ?? undefined;
      const curVer = getVersion?.() ?? '';
      const initial = getInitial();
      const loaded = extra();
      const missing: string[] = [];
      for (const k of getWantedKeys()) {
        if (!k) continue;
        const ck = cacheKey(ep, k);
        const flightKey = `${ck}@${curVer}`;
        if (inFlight.has(flightKey)) continue;
        const cached = loaded[ck];
        const hasFreshCached = Boolean(cached && cached.version === curVer);
        const hasInitial = Boolean(initial[k]);
        if (hasFreshCached || hasInitial) continue;
        if (!missing.includes(k)) missing.push(k);
      }
      return { ep, curVer, missing };
    },
    ({ ep, curVer, missing }) => {
      if (missing.length === 0 || typeof window === 'undefined') return;
      for (const k of missing) inFlight.add(`${cacheKey(ep, k)}@${curVer}`);
      void fetchConfigDetails(missing, ep ?? null)
        .then((fetched) => {
          setExtra((prev) => {
            const next = { ...prev };
            for (const [k, detail] of Object.entries(fetched)) {
              next[cacheKey(ep, k)] = { version: curVer, detail };
            }
            return next;
          });
        })
        .catch(() => {})
        .finally(() => {
          for (const k of missing) inFlight.delete(`${cacheKey(ep, k)}@${curVer}`);
        });
    },
  );

  return lookup;
}
