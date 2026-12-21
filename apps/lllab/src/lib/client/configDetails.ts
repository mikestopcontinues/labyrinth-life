import { createEffect, createSignal } from 'solid-js';
import type { JointConfigDetail } from '~/lib/domain/schemas';
import { fetchConfigDetails } from '~/lib/server/rpc';

/**
 * Reactive cache of per-config drilldown details (`cells`, `cohorts`, `poll`, `frictions`).
 * Seeds synchronously from SSR-preloaded `initialDetails` and lazily fetches missing keys via RPC.
 */
export function useConfigDetails(
  getInitial: () => Readonly<Record<string, JointConfigDetail>>,
  getWantedKeys: () => readonly (string | null | undefined)[],
): (key: string | null | undefined) => JointConfigDetail | null {
  const [extra, setExtra] = createSignal<Record<string, JointConfigDetail>>({});
  const inFlight = new Set<string>();

  const lookup = (key: string | null | undefined): JointConfigDetail | null => {
    if (!key) return null;
    return extra()[key] ?? getInitial()[key] ?? null;
  };

  createEffect(
    () => {
      const initial = getInitial();
      const loaded = extra();
      const missing: string[] = [];
      for (const k of getWantedKeys()) {
        if (!k) continue;
        if (initial[k] || loaded[k] || inFlight.has(k)) continue;
        if (!missing.includes(k)) missing.push(k);
      }
      return missing;
    },
    (missing) => {
      if (missing.length === 0 || typeof window === 'undefined') return;
      for (const k of missing) inFlight.add(k);
      void fetchConfigDetails(missing)
        .then((fetched) => {
          setExtra((prev) => ({ ...prev, ...fetched }));
        })
        .catch(() => {})
        .finally(() => {
          for (const k of missing) inFlight.delete(k);
        });
    },
  );

  return lookup;
}
