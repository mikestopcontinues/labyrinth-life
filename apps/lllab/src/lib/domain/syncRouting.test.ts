import { describe, expect, it } from 'vitest';
import { diffScreenFingerprints, getRouteSyncTarget, type ScreenFingerprints } from './syncRouting';

const BASE_FPS: ScreenFingerprints = {
  overview: 'o1',
  frontier: 'f1',
  tuner: 't1',
  loops: 'l1',
  sweep: 'sw1',
  roles: 'r1',
  roleRate: 'rr1',
  icons: 'i1',
  manifest: 'm1',
};

describe('syncRouting', () => {
  it('maps each LLLab route to its exact screen and query keys', () => {
    expect(getRouteSyncTarget('/')).toEqual({ screen: 'overview', queryKeys: ['lllab:overview'] });
    expect(getRouteSyncTarget('/rules/top')).toEqual({
      screen: 'frontier',
      queryKeys: ['lllab:frontier'],
    });
    expect(getRouteSyncTarget('/rules/tuner')).toEqual({
      screen: 'tuner',
      queryKeys: ['lllab:tuner'],
    });
    expect(getRouteSyncTarget('/rules/progress')).toEqual({
      screen: 'loops',
      queryKeys: ['lllab:loops'],
    });
    expect(getRouteSyncTarget('/rules/sweep')).toEqual({
      screen: 'sweep',
      queryKeys: ['lllab:sweep'],
    });
    expect(getRouteSyncTarget('/roles/cards')).toEqual({
      screen: 'roles',
      queryKeys: ['lllab:roles'],
    });
    expect(getRouteSyncTarget('/roles/cards/')).toEqual({
      screen: 'roles',
      queryKeys: ['lllab:roles'],
    });
    expect(getRouteSyncTarget('/roles/health')).toEqual({
      screen: 'roles',
      queryKeys: ['lllab:roles'],
    });
    expect(getRouteSyncTarget('/roles/rater')).toEqual({
      screen: 'roleRate',
      queryKeys: ['lllab:role-rate'],
    });
    expect(getRouteSyncTarget('/roles/insights')).toEqual({
      screen: 'roleRate',
      queryKeys: ['lllab:role-rate'],
    });
    expect(getRouteSyncTarget('/style/overview')).toEqual({
      screen: 'icons',
      queryKeys: ['lllab:icons'],
    });
    expect(getRouteSyncTarget('/style/icons')).toEqual({
      screen: 'icons',
      queryKeys: ['lllab:icons'],
    });
    expect(getRouteSyncTarget('/reports')).toEqual({
      screen: 'manifest',
      queryKeys: ['lllab:page', 'lllab:manifest'],
    });
    expect(getRouteSyncTarget('/reports/v10-audit')).toEqual({
      screen: 'manifest',
      queryKeys: ['lllab:page', 'lllab:manifest'],
    });
  });

  it('never revalidates /roles/cards when rules or sweep data changes', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      overview: 'o2',
      frontier: 'f2',
      tuner: 't2',
      sweep: 'sw2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/roles/cards');
    expect(diff.revalidateNow).toEqual([]);
    expect(diff.markStaleForLater).toEqual(
      expect.arrayContaining(['lllab:overview', 'lllab:frontier', 'lllab:tuner', 'lllab:sweep']),
    );
    expect(diff.markStaleForLater).not.toContain('lllab:roles');
    expect(diff.markStaleForLater).not.toContain('lllab:manifest');
  });

  it('revalidates only lllab:roles when role files change while viewing /roles/cards', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      roles: 'r2',
      frontier: 'f2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/roles/cards');
    expect(diff.revalidateNow).toEqual(['lllab:roles']);
    expect(diff.markStaleForLater).toEqual(['lllab:frontier']);
  });

  it('revalidates lllab:manifest only when custom pages or manifest.json itself changes', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      manifest: 'm2',
    };
    const diff = diffScreenFingerprints(BASE_FPS, next, '/roles/cards');
    expect(diff.revalidateNow).toEqual(['lllab:manifest']);
    expect(diff.markStaleForLater).toEqual(['lllab:page']);
  });

  it('scopes roleRate updates strictly to /roles/rater and /roles/insights', () => {
    const next: ScreenFingerprints = {
      ...BASE_FPS,
      roleRate: 'rr2',
    };
    const onCards = diffScreenFingerprints(BASE_FPS, next, '/roles/cards');
    expect(onCards.revalidateNow).toEqual([]);
    expect(onCards.markStaleForLater).toEqual(['lllab:role-rate']);

    const onRater = diffScreenFingerprints(BASE_FPS, next, '/roles/rater');
    expect(onRater.revalidateNow).toEqual(['lllab:role-rate']);
    expect(onRater.markStaleForLater).toEqual([]);

    const onInsights = diffScreenFingerprints(BASE_FPS, next, '/roles/insights');
    expect(onInsights.revalidateNow).toEqual(['lllab:role-rate']);
    expect(onInsights.markStaleForLater).toEqual([]);
  });
});
