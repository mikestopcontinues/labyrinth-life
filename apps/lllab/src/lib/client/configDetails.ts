import { createEffect, createSignal } from 'solid-js';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';
import { fetchConfigDetails } from '~/lib/server/rpc';

const cacheKey = (epoch: DatasetEpoch | undefined, key: string) => `${epoch ?? 'auto'}:${key}`;

/**
 * Reactive cache of per-config drilldown details (`cells`, `cohorts`, `poll`, `frictions`).
 * Seeds synchronously from SSR-preloaded `initialDetails` and lazily fetches missing keys via RPC.
 */
export function useConfigDetails(
  getInitial: () => Readonly<Record<string, JointConfigDetail>>,
  getWantedKeys: () => readonly (string | null | undefined)[],
  getEpoch?: () => DatasetEpoch | null | undefined,
): (key: string | null | undefined) => JointConfigDetail | null {
  const [extra, setExtra] = createSignal<Record<string, JointConfigDetail>>({});
  const inFlight = new Set<string>();

  const lookup = (key: string | null | undefined): JointConfigDetail | null => {
    if (!key) return null;
    const ep = getEpoch?.() ?? undefined;
    return extra()[cacheKey(ep, key)] ?? getInitial()[key] ?? null;
  };

  createEffect(
    () => {
      const ep = getEpoch?.() ?? undefined;
      const initial = getInitial();
      const loaded = extra();
      const missing: string[] = [];
      for (const k of getWantedKeys()) {
        if (!k) continue;
        const ck = cacheKey(ep, k);
        if (initial[k] || loaded[ck] || inFlight.has(ck)) continue;
        if (!missing.includes(k)) missing.push(k);
      }
      return { ep, missing };
    },
    ({ ep, missing }) => {
      if (missing.length === 0 || typeof window === 'undefined') return;
      for (const k of missing) inFlight.add(cacheKey(ep, k));
      void fetchConfigDetails(missing, ep ?? null)
        .then((fetched) => {
          setExtra((prev) => {
            const next = { ...prev };
            for (const [k, detail] of Object.entries(fetched)) {
              next[cacheKey(ep, k)] = detail;
            }
            return next;
          });
        })
        .catch(() => {})
        .finally(() => {
          for (const k of missing) inFlight.delete(cacheKey(ep, k));
        });
    },
  );

  return lookup;
}
