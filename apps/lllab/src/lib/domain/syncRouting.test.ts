import { describe, expect, it } from 'vitest';
import { diffScreenFingerprints, getRouteSyncTarget, type ScreenFingerprints } from './syncRouting';

const BASE_FPS: ScreenFingerprints = {
  frontier: 'f1',
  tuner: 't1',
  loops: 'l1',
  sweep: 'sw1',
  sims: 's1',
  roles: 'r1',
  roleRate: 'rr1',
  icons: 'i1',
  manifest: 'm1',
};

describe('syncRouting', () => {
  it('maps each LLLab route to its exact screen and query keys', () => {
    expect(getRouteSyncTarget('/')).toEqual({ screen: 'frontier', queryKeys: ['lllab:frontier'] });
    expect(getRouteSyncTarget('/tuner')).toEqual({ screen: 'tuner', queryKeys: ['lllab:tuner'] });
    expect(getRouteSyncTarget('/sims/roles')).toEqual({
      screen: 'roles',
      queryKeys: ['lllab:roles'],
    });
    expect(getRouteSyncTarget('/sims/roles/')).toEqual({
      screen: 'roles',
      queryKeys: ['lllab:roles'],
    });
    expect(getRouteSyncTarget('/sims/roles/rate')).toEqual({
      screen: 'roleRate',
      queryKeys: ['lllab:role-rate'],
    });
    expect(getRouteSyncTarget('/explore/custom-report')).toEqual({
      screen: 'manifest',
      queryKeys: ['lllab:page', 'lllab:manifest'],
    });
  });

  it('never revalidates /sims/roles when rules, sweep, or unrelated BGG sims data changes', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      frontier: 'f2',
      tuner: 't2',
      sweep: 'sw2',
      sims: 's2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/sims/roles');
    expect(diff.revalidateNow).toEqual([]);
    expect(diff.markStaleForLater).toEqual(
      expect.arrayContaining(['lllab:frontier', 'lllab:tuner', 'lllab:sweep', 'lllab:sims']),
    );
    expect(diff.markStaleForLater).not.toContain('lllab:roles');
    expect(diff.markStaleForLater).not.toContain('lllab:manifest');
  });

  it('revalidates only lllab:roles when role files change while viewing /sims/roles', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      roles: 'r2',
      frontier: 'f2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/sims/roles');
    expect(diff.revalidateNow).toEqual(['lllab:roles']);
    expect(diff.markStaleForLater).toEqual(['lllab:frontier']);
  });

  it('revalidates lllab:manifest only when custom pages or manifest.json itself changes', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      manifest: 'm2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/sims/roles');
    expect(diff.revalidateNow).toEqual(['lllab:manifest']);
    expect(diff.markStaleForLater).toEqual(['lllab:page']);
  });

  it('scopes roleRate updates strictly to /sims/roles/rate', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      roleRate: 'rr2',
    };
    const onRoles = diffScreenFingerprints(BASE_FPS, next, '/sims/roles');
    expect(onRoles.revalidateNow).toEqual([]);
    expect(onRoles.markStaleForLater).toEqual(['lllab:role-rate']);

    const onRate = diffScreenFingerprints(BASE_FPS, next, '/sims/roles/rate');
    expect(onRate.revalidateNow).toEqual(['lllab:role-rate']);
    expect(onRate.markStaleForLater).toEqual([]);
  });
});
