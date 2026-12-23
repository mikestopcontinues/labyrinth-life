import { createRoot, flush } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ScreenFingerprints } from '~/lib/domain/syncRouting';

const revalidateMock = vi.fn();

vi.mock('@solidjs/router', () => ({
  revalidate: (...args: unknown[]) => revalidateMock(...args),
}));

import { createLiveSyncController } from './liveSync';

const BASE_SCREENS: ScreenFingerprints = {
  overview: 'o1',
  frontier: 'f1',
  tuner: 't1',
  loops: 'l1',
  sweep: 's1',
  roles: 'r1',
  roleRate: 'rr1',
  icons: 'i1',
  manifest: 'm1',
};

function stubBrowser(pathname: string) {
  vi.stubGlobal('window', { location: { pathname } });
  vi.stubGlobal('document', { hidden: false });
}

describe('createLiveSyncController', () => {
  beforeEach(() => {
    revalidateMock.mockReset();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('isolates state per instance (no cross-request module-scope leaks)', () => {
    const { a, b, dispose } = createRoot((d) => ({
      a: createLiveSyncController(),
      b: createLiveSyncController(),
      dispose: d,
    }));
    try {
      a.seed('fp-a', '2026-12-23T01:00:00Z', BASE_SCREENS);
      b.seed('fp-b', '2026-12-23T02:00:00Z', BASE_SCREENS);
      flush();

      expect(a.fingerprint).toBe('fp-a');
      expect(b.fingerprint).toBe('fp-b');
      expect(a.updatedAt).not.toBe(b.updatedAt);
    } finally {
      dispose();
    }
  });

  it('revalidates only active screen keys immediately and defers off-route changes until onNavigate', async () => {
    stubBrowser('/rules/tuner');
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        fingerprint: 'fp-2',
        updatedAt: '2026-12-23T01:05:00Z',
        screens: {
          ...BASE_SCREENS,
          tuner: 't2',
          roles: 'r2',
        },
      }),
    });
    vi.stubGlobal('fetch', fetchMock);

    const { ctrl, dispose } = createRoot((d) => ({
      ctrl: createLiveSyncController(),
      dispose: d,
    }));
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      flush();

      await ctrl.check(false);
      flush();
      expect(ctrl.status).toBe('updated');
      expect(revalidateMock).toHaveBeenCalledTimes(1);
      expect(revalidateMock).toHaveBeenCalledWith(['lllab:tuner']);

      ctrl.onNavigate('/audience/roles');
      expect(revalidateMock).toHaveBeenCalledTimes(2);
      expect(revalidateMock).toHaveBeenLastCalledWith(['lllab:roles']);

      ctrl.onNavigate('/audience/roles');
      expect(revalidateMock).toHaveBeenCalledTimes(2);

      vi.advanceTimersByTime(2600);
      flush();
      expect(ctrl.status).toBe('synced');
      ctrl.stop();
    } finally {
      dispose();
    }
  });

  it('marks offline on fetch failure and recovers to synced on next healthy check', async () => {
    stubBrowser('/rules/tuner');
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(new Error('network down'))
      .mockResolvedValueOnce({
        ok: true,
        json: async () => ({
          fingerprint: 'fp-1',
          updatedAt: '2026-12-23T01:00:00Z',
          screens: BASE_SCREENS,
        }),
      });
    vi.stubGlobal('fetch', fetchMock);

    const { ctrl, dispose } = createRoot((d) => ({
      ctrl: createLiveSyncController(),
      dispose: d,
    }));
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      flush();

      await ctrl.check(false);
      flush();
      expect(ctrl.status).toBe('offline');

      await ctrl.check(false);
      flush();
      expect(ctrl.status).toBe('synced');
      ctrl.stop();
    } finally {
      dispose();
    }
  });
});
