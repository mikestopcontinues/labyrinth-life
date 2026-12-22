import * as v from 'valibot';

export const SCREEN_KEYS = [
  'frontier',
  'tuner',
  'loops',
  'sweep',
  'sims',
  'roles',
  'roleRate',
  'icons',
  'manifest',
] as const;

export type ScreenKey = (typeof SCREEN_KEYS)[number];

export const ScreenFingerprintsSchema = v.object({
  frontier: v.string(),
  tuner: v.string(),
  loops: v.string(),
  sweep: v.string(),
  sims: v.string(),
  roles: v.string(),
  roleRate: v.string(),
  icons: v.string(),
  manifest: v.string(),
});
export type ScreenFingerprints = v.InferOutput<typeof ScreenFingerprintsSchema>;

export const SCREEN_TO_QUERY_KEYS: Readonly<Record<ScreenKey, readonly string[]>> = {
  frontier: ['lllab:frontier'],
  tuner: ['lllab:tuner'],
  loops: ['lllab:loops'],
  sweep: ['lllab:sweep'],
  sims: ['lllab:sims'],
  roles: ['lllab:roles'],
  roleRate: ['lllab:role-rate'],
  icons: ['lllab:icons'],
  manifest: ['lllab:manifest', 'lllab:page'],
};

export interface RouteSyncTarget {
  readonly screen: ScreenKey;
  readonly queryKeys: readonly string[];
}

export function getRouteSyncTarget(pathname: string): RouteSyncTarget {
  const clean = pathname.replace(/\/+$/, '') || '/';
  if (clean === '/') return { screen: 'frontier', queryKeys: ['lllab:frontier'] };
  if (clean === '/tuner') return { screen: 'tuner', queryKeys: ['lllab:tuner'] };
  if (clean === '/loops') return { screen: 'loops', queryKeys: ['lllab:loops'] };
  if (clean === '/sweep') return { screen: 'sweep', queryKeys: ['lllab:sweep'] };
  if (clean === '/sims') return { screen: 'sims', queryKeys: ['lllab:sims'] };
  if (clean === '/sims/roles') return { screen: 'roles', queryKeys: ['lllab:roles'] };
  if (clean === '/sims/roles/rate') return { screen: 'roleRate', queryKeys: ['lllab:role-rate'] };
  if (clean === '/sims/icons') return { screen: 'icons', queryKeys: ['lllab:icons'] };
  if (clean === '/explore') return { screen: 'manifest', queryKeys: ['lllab:manifest'] };
  if (clean.startsWith('/explore/')) {
    return { screen: 'manifest', queryKeys: ['lllab:page', 'lllab:manifest'] };
  }
  return { screen: 'manifest', queryKeys: ['lllab:manifest'] };
}

export interface ScreenDiffResult {
  readonly changedScreens: readonly ScreenKey[];
  readonly revalidateNow: readonly string[];
  readonly markStaleForLater: readonly string[];
}

/**
 * Computes which query keys should revalidate right now (strictly for the active screen,
 * plus sidebar manifest only when custom pages/manifest itself changed) vs. be marked
 * stale for lazy refresh when the user later visits that screen.
 */
export function diffScreenFingerprints(
  prev: Partial<ScreenFingerprints>,
  next: ScreenFingerprints,
  activePathname: string,
): ScreenDiffResult {
  const target = getRouteSyncTarget(activePathname);
  const activeKeySet = new Set(target.queryKeys);
  const changedScreens: ScreenKey[] = [];
  const revalidateNow = new Set<string>();
  const markStaleForLater = new Set<string>();

  for (const screen of SCREEN_KEYS) {
    const prevFp = prev[screen];
    const nextFp = next[screen];
    if (!prevFp || prevFp === nextFp) continue;
    changedScreens.push(screen);

    for (const qk of SCREEN_TO_QUERY_KEYS[screen]) {
      if (activeKeySet.has(qk)) {
        revalidateNow.add(qk);
      } else if (screen === 'manifest' && qk === 'lllab:manifest') {
        // Sidebar custom report list depends on manifest.json / pages/*.json
        revalidateNow.add(qk);
      } else {
        markStaleForLater.add(qk);
      }
    }
  }

  return {
    changedScreens,
    revalidateNow: [...revalidateNow],
    markStaleForLater: [...markStaleForLater],
  };
}
