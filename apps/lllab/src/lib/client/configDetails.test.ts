import { createMemo, createRoot, createSignal, flush } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { JointConfigDetail } from '~/lib/domain/schemas';

const fetchConfigDetailsMock = vi.fn();

vi.mock('~/lib/client/api', () => ({
  fetchConfigDetails: (...args: unknown[]) => fetchConfigDetailsMock(...args),
}));

import {
  isDossierDetailPending,
  resolveDossierDisplayDetail,
  useConfigDetails,
} from './configDetails';

function makeDetail(key: string, sampleN: number): JointConfigDetail {
  return {
    key,
    cells: [
      {
        p: 2,
        t: 24,
        n: sampleN,
        pm: 86,
        sk: 80,
        pc: 90,
        ar: 82,
        fr: 85,
        tr: 34,
        p95: 44,
        sd: 0.5,
        ls: 8,
        de: 0,
        vl: 0.1,
        ok: true,
      },
    ],
    cohorts: [{ id: 'C1', bgg: 7.7, churn: 1.2 }],
    poll: [{ p: 2, min: 30, waitSec: 25, best: 40, rec: 50, notRec: 10, verdict: 'best' }],
    frictions: [],
  };
}

function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe('useConfigDetails', () => {
  beforeEach(() => {
    fetchConfigDetailsMock.mockReset();
    vi.stubGlobal('window', globalThis);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('serves preloaded initialDetails synchronously without RPC and lazily fetches missing keys', async () => {
    const preloaded = makeDetail('cfg-pre', 36);
    const fetched = makeDetail('cfg-lazy', 12);
    fetchConfigDetailsMock.mockResolvedValue({ 'cfg-lazy': fetched });

    const { lookup, setWanted, dispose } = createRoot((d) => {
      const [wanted, setW] = createSignal<readonly string[]>(['cfg-pre']);
      const l = useConfigDetails(
        () => ({ 'cfg-pre': preloaded }),
        wanted,
        () => 'mp',
        () => 'v1',
      );
      return { lookup: l, setWanted: setW, dispose: d };
    });

    try {
      flush();
      expect(lookup('cfg-pre')?.cells[0]?.n).toBe(36);
      expect(fetchConfigDetailsMock).not.toHaveBeenCalled();

      setWanted(['cfg-lazy']);
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
      expect(fetchConfigDetailsMock).toHaveBeenCalledWith(['cfg-lazy'], 'mp');

      await flushMicrotasks();
      flush();
      expect(lookup('cfg-lazy')?.cells[0]?.n).toBe(12);
    } finally {
      dispose();
    }
  });

  it('re-fetches stale cached details when dataset version advances while keeping prior data visible', async () => {
    let resolveV2!: (val: Record<string, JointConfigDetail>) => void;
    fetchConfigDetailsMock
      .mockResolvedValueOnce({ 'cfg-a': makeDetail('cfg-a', 4) })
      .mockImplementationOnce(
        () =>
          new Promise<Record<string, JointConfigDetail>>((resolve) => {
            resolveV2 = resolve;
          }),
      );

    const { lookup, setVersion, dispose } = createRoot((d) => {
      const [version, setVer] = createSignal('2026-12-23T01:00:00Z');
      const l = useConfigDetails(
        () => ({}),
        () => ['cfg-a'],
        () => 'mp',
        version,
      );
      return { lookup: l, setVersion: setVer, dispose: d };
    });

    try {
      flush();
      await flushMicrotasks();
      flush();
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(4);

      setVersion('2026-12-23T01:00:30Z');
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(4);

      resolveV2({ 'cfg-a': makeDetail('cfg-a', 16) });
      await flushMicrotasks();
      flush();
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(16);
    } finally {
      dispose();
    }
  });

  it('discards stale responses from an earlier dataset version so they cannot overwrite newer data', async () => {
    let resolveV1!: (val: Record<string, JointConfigDetail>) => void;
    let resolveV2!: (val: Record<string, JointConfigDetail>) => void;
    fetchConfigDetailsMock
      .mockImplementationOnce(
        () =>
          new Promise<Record<string, JointConfigDetail>>((resolve) => {
            resolveV1 = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<Record<string, JointConfigDetail>>((resolve) => {
            resolveV2 = resolve;
          }),
      );

    const { lookup, setVersion, dispose } = createRoot((d) => {
      const [version, setVer] = createSignal('v1');
      const l = useConfigDetails(
        () => ({}),
        () => ['cfg-race'],
        () => 'mp',
        version,
      );
      return { lookup: l, setVersion: setVer, dispose: d };
    });

    try {
      flush();
      setVersion('v2');
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);

      // v2 resolves first with fresh n=32
      resolveV2({ 'cfg-race': makeDetail('cfg-race', 32) });
      await flushMicrotasks();
      flush();
      expect(lookup('cfg-race')?.cells[0]?.n).toBe(32);

      // Stale v1 resolves later with old n=4 -> MUST be ignored
      resolveV1({ 'cfg-race': makeDetail('cfg-race', 4) });
      await flushMicrotasks();
      flush();
      expect(lookup('cfg-race')?.cells[0]?.n).toBe(32);
    } finally {
      dispose();
    }
  });

  it('tracks not-found keys without infinite refetching and surfaces RPC errors cleanly', async () => {
    fetchConfigDetailsMock
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('labd unavailable'))
      .mockResolvedValueOnce({ 'cfg-err': makeDetail('cfg-err', 20) });

    const { lookup, setWanted, setVersion, dispose } = createRoot((d) => {
      const [wanted, setW] = createSignal<readonly string[]>(['cfg-missing']);
      const [version, setVer] = createSignal('v1');
      const l = useConfigDetails(
        () => ({}),
        wanted,
        () => 'mp',
        version,
      );
      return { lookup: l, setWanted: setW, setVersion: setVer, dispose: d };
    });

    try {
      flush();
      await flushMicrotasks();
      flush();
      // Missing key was fetched ONCE, recorded as not-found, and NOT refetched infinitely
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
      expect(lookup('cfg-missing')).toBeNull();
      expect(lookup.isNotFound('cfg-missing')).toBe(true);
      expect(lookup.lastError()).toBeNull();

      // Network failure records error and does NOT refetch infinitely within the same version
      setWanted(['cfg-err']);
      flush();
      await flushMicrotasks();
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);
      expect(lookup.errorFor('cfg-err')).toBe('labd unavailable');
      expect(lookup.lastError()).toBe('labd unavailable');

      // Advancing dataset version retries cleanly and clears the error once resolved
      setVersion('v2');
      flush();
      await flushMicrotasks();
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(3);
      expect(lookup('cfg-err')?.cells[0]?.n).toBe(20);
      expect(lookup.errorFor('cfg-err')).toBeNull();
      expect(lookup.lastError()).toBeNull();
    } finally {
      dispose();
    }
  });

  it('clears lastError on 200 OK empty details response and via clearError()', async () => {
    fetchConfigDetailsMock
      .mockRejectedValueOnce(new Error('labd timeout'))
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('transient 503'));

    const { lookup, setWanted, dispose } = createRoot((d) => {
      const [wanted, setW] = createSignal<readonly string[]>(['cfg-fail-1']);
      const l = useConfigDetails(
        () => ({ 'cfg-healthy': makeDetail('cfg-healthy', 24) }),
        wanted,
        () => 'mp',
        () => 'v1',
      );
      return { lookup: l, setWanted: setW, dispose: d };
    });

    try {
      // (a) Failed fetch sets lastError()
      flush();
      await flushMicrotasks();
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
      expect(lookup.lastError()).toBe('labd timeout');
      expect(lookup.errorFor('cfg-fail-1')).toBe('labd timeout');

      // (b) Subsequent 200 OK with {} (empty details, foundKeys.length === 0) clears lastError()
      setWanted(['cfg-empty-200']);
      flush();
      await flushMicrotasks();
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);
      expect(lookup.isNotFound('cfg-empty-200')).toBe(true);
      expect(lookup.lastError()).toBeNull();

      // (c) clearError() resets lastError() immediately after a failed fetch
      setWanted(['cfg-fail-2']);
      flush();
      await flushMicrotasks();
      flush();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(3);
      expect(lookup.lastError()).toBe('transient 503');

      lookup.clearError();
      flush();
      expect(lookup.lastError()).toBeNull();

      // Switching back to a healthy cached key also never resurrects a stale error banner
      setWanted(['cfg-healthy']);
      flush();
      expect(lookup('cfg-healthy')?.cells[0]?.n).toBe(24);
      expect(lookup.lastError()).toBeNull();
    } finally {
      dispose();
    }
  });

  it('clears stale lastError when switching to an already-cached healthy config', async () => {
    fetchConfigDetailsMock.mockRejectedValueOnce(new Error('boom'));

    const { lookup, setWanted, dispose } = createRoot((d) => {
      const [wanted, setW] = createSignal<readonly string[]>(['cfg-broken']);
      const l = useConfigDetails(
        () => ({ 'cfg-cached': makeDetail('cfg-cached', 30) }),
        wanted,
        () => 'mp',
        () => 'v1',
      );
      return { lookup: l, setWanted: setW, dispose: d };
    });

    try {
      flush();
      await flushMicrotasks();
      flush();
      expect(lookup.lastError()).toBe('boom');

      setWanted(['cfg-cached']);
      flush();
      expect(lookup('cfg-cached')?.cells[0]?.n).toBe(30);
      expect(lookup.lastError()).toBeNull();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
    } finally {
      dispose();
    }
  });

  it('preserves lastError when key B succeeds while key A is still wanted and failed', async () => {
    fetchConfigDetailsMock
      .mockRejectedValueOnce(new Error('key A failed'))
      .mockResolvedValueOnce({ 'cfg-b': makeDetail('cfg-b', 18) });

    const { lookup, setWanted, dispose } = createRoot((d) => {
      const [wanted, setW] = createSignal<readonly string[]>(['cfg-a']);
      const l = useConfigDetails(
        () => ({}),
        wanted,
        () => 'mp',
        () => 'v1',
      );
      return { lookup: l, setWanted: setW, dispose: d };
    });

    try {
      flush();
      await flushMicrotasks();
      flush();
      expect(lookup.errorFor('cfg-a')).toBe('key A failed');
      expect(lookup.lastError()).toBe('key A failed');

      // Add key B while key A remains wanted and failed -> B's success must NOT wipe lastError!
      setWanted(['cfg-a', 'cfg-b']);
      flush();
      await flushMicrotasks();
      flush();
      expect(lookup('cfg-b')?.cells[0]?.n).toBe(18);
      expect(lookup.errorFor('cfg-a')).toBe('key A failed');
      expect(lookup.lastError()).toBe('key A failed');

      // Once key A is no longer wanted, lastError clears cleanly
      setWanted(['cfg-b']);
      flush();
      expect(lookup.lastError()).toBeNull();
    } finally {
      dispose();
    }
  });

  it('tracks reactive isPending across fetch lifecycle and clears stale detail when next snapshotVersion settles missing', async () => {
    let resolveV1!: (val: Record<string, JointConfigDetail>) => void;
    let resolveV2!: (val: Record<string, JointConfigDetail>) => void;
    fetchConfigDetailsMock
      .mockImplementationOnce(
        () =>
          new Promise<Record<string, JointConfigDetail>>((resolve) => {
            resolveV1 = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<Record<string, JointConfigDetail>>((resolve) => {
            resolveV2 = resolve;
          }),
      );

    const { lookup, setVersion, dispose } = createRoot((d) => {
      const [version, setVer] = createSignal('p1:main/wal:cqr-v1');
      const l = useConfigDetails(
        () => ({}),
        () => ['cfg-live'],
        () => 'mp',
        version,
      );
      return { lookup: l, setVersion: setVer, dispose: d };
    });

    try {
      flush();
      expect(lookup.isPending(null)).toBe(false);
      expect(lookup.isPending('cfg-live')).toBe(true);

      resolveV1({ 'cfg-live': makeDetail('cfg-live', 24) });
      await flushMicrotasks();
      flush();
      expect(lookup.isPending('cfg-live')).toBe(false);
      expect(lookup('cfg-live')?.cells[0]?.n).toBe(24);

      // Live CQR/snapshotVersion bump triggers re-fetch; if v2 returns empty (missing), stale v1 detail clears
      setVersion('p1:main/wal:cqr-v2');
      flush();
      expect(lookup.isPending('cfg-live')).toBe(true);
      expect(lookup('cfg-live')?.cells[0]?.n).toBe(24);

      resolveV2({});
      await flushMicrotasks();
      flush();
      expect(lookup.isPending('cfg-live')).toBe(false);
      expect(lookup.isNotFound('cfg-live')).toBe(true);
      expect(lookup('cfg-live')).toBeNull();
    } finally {
      dispose();
    }
  });

  it('prevents ConfigDossier cross-config stale detail misattribution once fetch settles missing or fails', () => {
    const detailA = makeDetail('cfg-a', 40);
    const detailB = makeDetail('cfg-b', 16);

    const { displayDetail, isPending, setState, dispose } = createRoot((d) => {
      const [state, setS] = createSignal<{
        recordKey: string;
        detail: JointConfigDetail | null;
        pending: boolean;
      }>({ recordKey: 'cfg-a', detail: detailA, pending: false });

      const dd = createMemo<JointConfigDetail | null>((prev) =>
        resolveDossierDisplayDetail(state().detail, prev, state().recordKey, state().pending),
      );
      const ip = createMemo(() => isDossierDetailPending(dd(), state().recordKey, state().pending));
      return { displayDetail: dd, isPending: ip, setState: setS, dispose: d };
    });

    try {
      flush();
      expect(displayDetail()?.key).toBe('cfg-a');
      expect(isPending()).toBe(false);

      // Switching to cfg-b while fetch is active keeps cfg-a momentarily with aria-busy active
      setState({ recordKey: 'cfg-b', detail: null, pending: true });
      flush();
      expect(displayDetail()?.key).toBe('cfg-a');
      expect(isPending()).toBe(true);

      // Once cfg-b settles as 404/missing/error (pending=false, detail=null), cfg-a MUST clear immediately
      setState({ recordKey: 'cfg-b', detail: null, pending: false });
      flush();
      expect(displayDetail()).toBeNull();
      expect(isPending()).toBe(false);

      // Switching to cfg-b with resolved detail shows cfg-b cleanly and never leaves pending stuck
      setState({ recordKey: 'cfg-b', detail: detailB, pending: false });
      flush();
      expect(displayDetail()?.key).toBe('cfg-b');
      expect(isPending()).toBe(false);

      // Even if a stale detail with a mismatched key is passed once pending=false, it is rejected
      setState({ recordKey: 'cfg-c', detail: detailB, pending: false });
      flush();
      expect(displayDetail()).toBeNull();
      expect(isPending()).toBe(false);
    } finally {
      dispose();
    }
  });
});
