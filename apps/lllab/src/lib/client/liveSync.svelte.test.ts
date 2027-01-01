import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ScreenFingerprints } from '~/lib/domain/syncRouting';

const revalidateMock = vi.fn();

vi.mock('./queryCache.svelte', () => ({
  revalidateQueries: (keys: readonly string[]) => revalidateMock(keys),
}));

import { createLiveSyncController, useLiveSync } from './liveSync.svelte';

const BASE_SCREENS: ScreenFingerprints = {
  overview: 'o1',
  rules: 'ru1',
  progress: 'p1',
  ablations: 'ab1',
  solo: 's1',
  roles: 'r1',
  roleRate: 'rr1',
  icons: 'i1',
  manifest: 'm1',
};

function stubBrowser(pathname: string, hidden = false) {
  vi.stubGlobal('window', { location: { pathname } });
  vi.stubGlobal('document', { hidden });
}

describe('createLiveSyncController (Svelte 5 Runes)', () => {
  beforeEach(() => {
    revalidateMock.mockReset();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('isolates state per instance and ignores subsequent seed calls once populated', () => {
    let a!: ReturnType<typeof createLiveSyncController>;
    let b!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      a = createLiveSyncController();
      b = createLiveSyncController();
    });
    try {
      a.seed('fp-a', '2026-12-23T01:00:00Z', BASE_SCREENS);
      flushSync();
      a.seed('fp-a-ignored', '2026-12-23T03:00:00Z', BASE_SCREENS);
      b.seed('fp-b', '2026-12-23T02:00:00Z', BASE_SCREENS);
      flushSync();

      expect(a.fingerprint).toBe('fp-a');
      expect(a.updatedAt).toBe('2026-12-23T01:00:00Z');
      expect(b.fingerprint).toBe('fp-b');
      expect(b.updatedAt).not.toBe(a.updatedAt);
      expect(a.lastChecked).toBeNull();
    } finally {
      stop();
    }
  });

  it('revalidates only active screen keys immediately and defers off-route changes until onNavigate', async () => {
    stubBrowser('/rules');
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({
          fingerprint: 'fp-2',
          updatedAt: '2026-12-23T01:05:00Z',
          screens: {
            ...BASE_SCREENS,
            rules: 'ru2',
            roles: 'r2',
          },
        }),
    });
    vi.stubGlobal('fetch', fetchMock);

    let ctrl!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      ctrl = createLiveSyncController();
    });
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      flushSync();

      ctrl.onNavigate('/roles/cards');
      expect(revalidateMock).not.toHaveBeenCalled();

      await ctrl.check(false);
      flushSync();
      expect(ctrl.status).toBe('updated');
      expect(ctrl.lastChecked).not.toBeNull();
      expect(revalidateMock).toHaveBeenCalledTimes(1);
      expect(revalidateMock).toHaveBeenCalledWith(['lllab:rules']);

      ctrl.onNavigate('/style/icons');
      expect(revalidateMock).toHaveBeenCalledTimes(1);

      ctrl.onNavigate('/roles/cards');
      expect(revalidateMock).toHaveBeenCalledTimes(2);
      expect(revalidateMock).toHaveBeenLastCalledWith(['lllab:roles']);

      ctrl.onNavigate('/roles/cards');
      expect(revalidateMock).toHaveBeenCalledTimes(2);

      vi.advanceTimersByTime(2600);
      flushSync();
      expect(ctrl.status).toBe('synced');
      ctrl.stop();
    } finally {
      stop();
    }
  });

  it('forceReload revalidates current route plus manifest and clears pending flash on stop', async () => {
    stubBrowser('/rules');
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({
          fingerprint: 'fp-force',
          updatedAt: '2026-12-23T01:10:00Z',
          screens: BASE_SCREENS,
        }),
    });
    vi.stubGlobal('fetch', fetchMock);

    let ctrl!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      ctrl = createLiveSyncController();
    });
    try {
      await ctrl.check(true);
      flushSync();
      expect(ctrl.status).toBe('updated');
      expect(revalidateMock).toHaveBeenCalledWith(['lllab:rules', 'lllab:manifest']);

      await ctrl.check(true);
      ctrl.stop();
      vi.advanceTimersByTime(3000);
      flushSync();
      expect(ctrl.status).toBe('updated');
    } finally {
      stop();
    }
  });

  it('marks offline on network error, non-OK HTTP status, or invalid schema and recovers cleanly', async () => {
    stubBrowser('/rules');
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(new Error('network down'))
      .mockResolvedValueOnce({ ok: false, status: 503 })
      .mockResolvedValueOnce({
        ok: true,
        json: () => Promise.resolve({ invalid: true }),
      })
      .mockResolvedValueOnce({
        ok: true,
        json: () =>
          Promise.resolve({
            fingerprint: 'fp-1',
            updatedAt: '2026-12-23T01:00:00Z',
            screens: BASE_SCREENS,
          }),
      });
    vi.stubGlobal('fetch', fetchMock);

    let ctrl!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      ctrl = createLiveSyncController();
    });
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      flushSync();

      await ctrl.check(false);
      expect(ctrl.status).toBe('offline');
      await ctrl.check(false);
      expect(ctrl.status).toBe('offline');
      await ctrl.check(false);
      expect(ctrl.status).toBe('offline');
      await ctrl.check(false);
      expect(ctrl.status).toBe('synced');
      ctrl.stop();
    } finally {
      stop();
    }
  });

  it('polls on start(), skips when document.hidden is true, ignores duplicate start(), and stops cleanly', async () => {
    const doc = { hidden: false };
    vi.stubGlobal('window', { location: { pathname: '/' } });
    vi.stubGlobal('document', doc);
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({
          fingerprint: 'fp-1',
          updatedAt: '2026-12-23T01:00:00Z',
          screens: BASE_SCREENS,
        }),
    });
    vi.stubGlobal('fetch', fetchMock);

    let ctrl!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      ctrl = createLiveSyncController();
    });
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      ctrl.start(1000);
      ctrl.start(1000);

      await vi.advanceTimersByTimeAsync(1000);
      expect(fetchMock).toHaveBeenCalledTimes(1);

      doc.hidden = true;
      await vi.advanceTimersByTimeAsync(2000);
      expect(fetchMock).toHaveBeenCalledTimes(1);

      doc.hidden = false;
      await vi.advanceTimersByTimeAsync(1000);
      expect(fetchMock).toHaveBeenCalledTimes(2);

      ctrl.stop();
      await vi.advanceTimersByTimeAsync(3000);
      expect(fetchMock).toHaveBeenCalledTimes(2);
    } finally {
      stop();
    }
  });

  it('throws from useLiveSync outside LiveSync context provider', () => {
    expect(() => {
      useLiveSync();
    }).toThrow();
  });

  it('aborts superseded polls and ignores out-of-order stale manifest responses via checkSeq', async () => {
    stubBrowser('/rules');
    const signals: Array<AbortSignal | undefined> = [];
    let resolveSlow!: (res: unknown) => void;
    let resolveFast!: (res: unknown) => void;

    const fetchMock = vi
      .fn()
      .mockImplementationOnce((_url: string, init?: { signal?: AbortSignal }) => {
        signals.push(init?.signal);
        return new Promise((resolve) => {
          resolveSlow = resolve;
        });
      })
      .mockImplementationOnce((_url: string, init?: { signal?: AbortSignal }) => {
        signals.push(init?.signal);
        return new Promise((resolve) => {
          resolveFast = resolve;
        });
      });
    vi.stubGlobal('fetch', fetchMock);

    let ctrl!: ReturnType<typeof createLiveSyncController>;
    const stop = $effect.root(() => {
      ctrl = createLiveSyncController();
    });
    try {
      ctrl.seed('fp-1', '2026-12-23T01:00:00Z', BASE_SCREENS);
      const pSlow = ctrl.check(false);
      const pFast = ctrl.check(false);

      expect(signals[0]?.aborted).toBe(true);
      expect(signals[1]?.aborted).toBe(false);

      resolveFast({
        ok: true,
        json: () =>
          Promise.resolve({
            fingerprint: 'fp-new',
            updatedAt: '2026-12-28T02:00:00Z',
            screens: { ...BASE_SCREENS, rules: 'ru-new' },
          }),
      });
      await pFast;
      expect(ctrl.fingerprint).toBe('fp-new');
      expect(ctrl.updatedAt).toBe('2026-12-28T02:00:00Z');
      expect(ctrl.status).toBe('updated');

      resolveSlow({
        ok: true,
        json: () =>
          Promise.resolve({
            fingerprint: 'fp-old',
            updatedAt: '2026-12-20T00:00:00Z',
            screens: { ...BASE_SCREENS, rules: 'ru-old' },
          }),
      });
      await pSlow;
      expect(ctrl.fingerprint).toBe('fp-new');
      expect(ctrl.updatedAt).toBe('2026-12-28T02:00:00Z');
      expect(revalidateMock).toHaveBeenCalledTimes(1);
      ctrl.stop();
    } finally {
      stop();
    }
  });
});
