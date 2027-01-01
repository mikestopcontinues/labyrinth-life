import * as v from 'valibot';

const SCREEN_KEYS = [
  'overview',
  'rules',
  'progress',
  'ablations',
  'solo',
  'roles',
  'roleRate',
  'icons',
  'manifest',
] as const;

type ScreenKey = (typeof SCREEN_KEYS)[number];

export const ScreenFingerprintsSchema = v.object({
  overview: v.string(),
  rules: v.string(),
  progress: v.string(),
  ablations: v.string(),
  solo: v.string(),
  roles: v.string(),
  roleRate: v.string(),
  icons: v.string(),
  manifest: v.string(),
});
export type ScreenFingerprints = v.InferOutput<typeof ScreenFingerprintsSchema>;

const SCREEN_TO_QUERY_KEYS: Readonly<Record<ScreenKey, readonly string[]>> = {
  overview: ['lllab:overview'],
  rules: ['lllab:rules'],
  progress: ['lllab:loops', 'lllab:sweep'],
  ablations: ['lllab:ablations'],
  solo: ['lllab:solo', 'lllab:solo-sweep-config'],
  roles: ['lllab:roles'],
  roleRate: ['lllab:role-rate'],
  icons: ['lllab:icons'],
  manifest: ['lllab:manifest', 'lllab:page', 'lllab:rules-calibration', 'lllab:solo-rules-report'],
};

export interface RouteSyncTarget {
  readonly screen: ScreenKey;
  readonly queryKeys: readonly string[];
}

export function getRouteSyncTarget(pathname: string): RouteSyncTarget {
  const clean = pathname.replace(/\/+$/, '') || '/';
  if (clean === '/') return { screen: 'overview', queryKeys: ['lllab:overview'] };
  if (clean === '/rules') return { screen: 'rules', queryKeys: ['lllab:rules'] };
  if (clean === '/rules/progress') {
    return { screen: 'progress', queryKeys: ['lllab:loops', 'lllab:sweep'] };
  }
  if (clean === '/rules/ablations') {
    return { screen: 'ablations', queryKeys: ['lllab:ablations'] };
  }
  if (clean === '/rules/solo') {
    return { screen: 'solo', queryKeys: ['lllab:solo'] };
  }
  if (clean === '/rules/solo/progress') {
    return { screen: 'solo', queryKeys: ['lllab:solo', 'lllab:solo-sweep-config'] };
  }
  if (clean === '/reports/ablations') {
    return { screen: 'ablations', queryKeys: ['lllab:ablations'] };
  }
  if (clean === '/roles/cards' || clean === '/roles/health') {
    return { screen: 'roles', queryKeys: ['lllab:roles'] };
  }
  if (clean === '/roles/rater' || clean === '/roles/insights') {
    return { screen: 'roleRate', queryKeys: ['lllab:role-rate'] };
  }
  if (clean === '/style/overview' || clean === '/style/icons') {
    return { screen: 'icons', queryKeys: ['lllab:icons'] };
  }
  if (clean === '/reports' || clean.startsWith('/reports/')) {
    return {
      screen: 'manifest',
      queryKeys: [
        'lllab:page',
        'lllab:rules-calibration',
        'lllab:solo-rules-report',
        'lllab:manifest',
      ],
    };
  }
  return { screen: 'manifest', queryKeys: ['lllab:manifest'] };
}

export interface ScreenDiffResult {
  readonly changedScreens: readonly ScreenKey[];
  readonly revalidateNow: readonly string[];
  readonly markStaleForLater: readonly string[];
}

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
