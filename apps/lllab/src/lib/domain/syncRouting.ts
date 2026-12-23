import * as v from 'valibot';

export const SCREEN_KEYS = [
  'overview',
  'frontier',
  'tuner',
  'loops',
  'sweep',
  'roles',
  'roleRate',
  'icons',
  'manifest',
] as const;

export type ScreenKey = (typeof SCREEN_KEYS)[number];

export const ScreenFingerprintsSchema = v.object({
  overview: v.string(),
  frontier: v.string(),
  tuner: v.string(),
  loops: v.string(),
  sweep: v.string(),
  roles: v.string(),
  roleRate: v.string(),
  icons: v.string(),
  manifest: v.string(),
});
export type ScreenFingerprints = v.InferOutput<typeof ScreenFingerprintsSchema>;

export const SCREEN_TO_QUERY_KEYS: Readonly<Record<ScreenKey, readonly string[]>> = {
  overview: ['lllab:overview'],
  frontier: ['lllab:frontier'],
  tuner: ['lllab:tuner'],
  loops: ['lllab:loops'],
  sweep: ['lllab:sweep'],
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
  if (clean === '/') return { screen: 'overview', queryKeys: ['lllab:overview'] };
  if (clean === '/rules/top') return { screen: 'frontier', queryKeys: ['lllab:frontier'] };
  if (clean === '/rules/tuner') return { screen: 'tuner', queryKeys: ['lllab:tuner'] };
  if (clean === '/rules/progress') return { screen: 'loops', queryKeys: ['lllab:loops'] };
  if (clean === '/rules/sweep') return { screen: 'sweep', queryKeys: ['lllab:sweep'] };
  if (clean === '/rules/reports' || clean.startsWith('/rules/reports/')) {
    return { screen: 'manifest', queryKeys: ['lllab:page', 'lllab:manifest'] };
  }
  if (clean === '/audience/roles') return { screen: 'roles', queryKeys: ['lllab:roles'] };
  if (clean === '/audience/roles/rate') {
    return { screen: 'roleRate', queryKeys: ['lllab:role-rate'] };
  }
  if (clean === '/audience/icons') return { screen: 'icons', queryKeys: ['lllab:icons'] };
  if (clean === '/audience/reports' || clean.startsWith('/audience/reports/')) {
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
