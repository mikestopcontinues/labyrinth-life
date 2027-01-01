import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { JointConfigDetail } from '~/lib/domain/schemas';

const fetchConfigDetailsMock = vi.fn();

vi.mock('~/lib/client/api', () => ({
  fetchConfigDetails: (...args: unknown[]) => fetchConfigDetailsMock(...args),
}));

import { isDossierDetailPending, resolveDossierDisplayDetail } from './configDetails';
import { useConfigDetails } from './configDetails.svelte';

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

describe('useConfigDetails (Svelte 5 Runes)', () => {
  beforeEach(() => {
    fetchConfigDetailsMock.mockReset();
    vi.stubGlobal('window', globalThis);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('serves preloaded initialDetails synchronously and lazily fetches missing keys', async () => {
    const preloaded = makeDetail('cfg-pre', 36);
    const fetched = makeDetail('cfg-lazy', 12);
    fetchConfigDetailsMock.mockResolvedValue({ 'cfg-lazy': fetched });

    let wanted = $state.raw<readonly string[]>(['cfg-pre']);
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({ 'cfg-pre': preloaded }),
        () => wanted,
        () => 'mp',
        () => 'v1',
      );
    });

    try {
      flushSync();
      expect(lookup('cfg-pre')?.cells[0]?.n).toBe(36);
      expect(fetchConfigDetailsMock).not.toHaveBeenCalled();

      wanted = ['cfg-lazy'];
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
      expect(fetchConfigDetailsMock).toHaveBeenCalledWith(['cfg-lazy'], 'mp');

      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-lazy')?.cells[0]?.n).toBe(12);
    } finally {
      stop();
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

    let version = $state('2026-12-23T01:00:00Z');
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({}),
        () => ['cfg-a'],
        () => 'mp',
        () => version,
      );
    });

    try {
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(4);

      version = '2026-12-23T01:00:30Z';
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(4);

      resolveV2({ 'cfg-a': makeDetail('cfg-a', 16) });
      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-a')?.cells[0]?.n).toBe(16);
    } finally {
      stop();
    }
  });

  it('discards stale responses from an earlier dataset version', async () => {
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

    let version = $state('v1');
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({}),
        () => ['cfg-race'],
        () => 'mp',
        () => version,
      );
    });

    try {
      flushSync();
      version = 'v2';
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);

      resolveV2({ 'cfg-race': makeDetail('cfg-race', 32) });
      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-race')?.cells[0]?.n).toBe(32);

      resolveV1({ 'cfg-race': makeDetail('cfg-race', 4) });
      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-race')?.cells[0]?.n).toBe(32);
    } finally {
      stop();
    }
  });

  it('tracks not-found keys without infinite refetching and surfaces RPC errors cleanly', async () => {
    fetchConfigDetailsMock
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('labd unavailable'))
      .mockResolvedValueOnce({ 'cfg-err': makeDetail('cfg-err', 20) });

    let wanted = $state.raw<readonly string[]>(['cfg-missing']);
    let version = $state('v1');
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({}),
        () => wanted,
        () => 'mp',
        () => version,
      );
    });

    try {
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(1);
      expect(lookup('cfg-missing')).toBeNull();
      expect(lookup.isNotFound('cfg-missing')).toBe(true);
      expect(lookup.lastError).toBeNull();

      wanted = ['cfg-err'];
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(2);
      expect(lookup.errorFor('cfg-err')).toBe('labd unavailable');
      expect(lookup.lastError).toBe('labd unavailable');

      version = 'v2';
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(fetchConfigDetailsMock).toHaveBeenCalledTimes(3);
      expect(lookup('cfg-err')?.cells[0]?.n).toBe(20);
      expect(lookup.errorFor('cfg-err')).toBeNull();
      expect(lookup.lastError).toBeNull();
    } finally {
      stop();
    }
  });

  it('clears lastError on 200 OK empty response, clearError(), and healthy cached switch', async () => {
    fetchConfigDetailsMock
      .mockRejectedValueOnce(new Error('labd timeout'))
      .mockResolvedValueOnce({})
      .mockRejectedValueOnce(new Error('transient 503'));

    let wanted = $state.raw<readonly string[]>(['cfg-fail-1']);
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({ 'cfg-healthy': makeDetail('cfg-healthy', 24) }),
        () => wanted,
        () => 'mp',
        () => 'v1',
      );
    });

    try {
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup.lastError).toBe('labd timeout');
      expect(lookup.errorFor('cfg-fail-1')).toBe('labd timeout');

      wanted = ['cfg-empty-200'];
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup.isNotFound('cfg-empty-200')).toBe(true);
      expect(lookup.lastError).toBeNull();

      wanted = ['cfg-fail-2'];
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup.lastError).toBe('transient 503');

      lookup.clearError();
      flushSync();
      expect(lookup.lastError).toBeNull();

      wanted = ['cfg-healthy'];
      flushSync();
      expect(lookup('cfg-healthy')?.cells[0]?.n).toBe(24);
      expect(lookup.lastError).toBeNull();
    } finally {
      stop();
    }
  });

  it('preserves lastError when key B succeeds while key A is still wanted and failed', async () => {
    fetchConfigDetailsMock
      .mockRejectedValueOnce(new Error('key A failed'))
      .mockResolvedValueOnce({ 'cfg-b': makeDetail('cfg-b', 18) });

    let wanted = $state.raw<readonly string[]>(['cfg-a']);
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({}),
        () => wanted,
        () => 'mp',
        () => 'v1',
      );
    });

    try {
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup.lastError).toBe('key A failed');

      wanted = ['cfg-a', 'cfg-b'];
      flushSync();
      await flushMicrotasks();
      flushSync();
      expect(lookup('cfg-b')?.cells[0]?.n).toBe(18);
      expect(lookup.lastError).toBe('key A failed');

      wanted = ['cfg-b'];
      flushSync();
      expect(lookup.lastError).toBeNull();
    } finally {
      stop();
    }
  });

  it('tracks reactive isPending and clears stale detail when next snapshotVersion settles missing', async () => {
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

    let version = $state('p1:main/wal:cqr-v1');
    let lookup!: ReturnType<typeof useConfigDetails>;
    const stop = $effect.root(() => {
      lookup = useConfigDetails(
        () => ({}),
        () => ['cfg-live'],
        () => 'mp',
        () => version,
      );
    });

    try {
      flushSync();
      expect(lookup.isPending(null)).toBe(false);
      expect(lookup.isPending('cfg-live')).toBe(true);

      resolveV1({ 'cfg-live': makeDetail('cfg-live', 24) });
      await flushMicrotasks();
      flushSync();
      expect(lookup.isPending('cfg-live')).toBe(false);
      expect(lookup('cfg-live')?.cells[0]?.n).toBe(24);

      version = 'p1:main/wal:cqr-v2';
      flushSync();
      expect(lookup.isPending('cfg-live')).toBe(true);

      resolveV2({});
      await flushMicrotasks();
      flushSync();
      expect(lookup.isPending('cfg-live')).toBe(false);
      expect(lookup.isNotFound('cfg-live')).toBe(true);
      expect(lookup('cfg-live')).toBeNull();
    } finally {
      stop();
    }
  });

  it('prevents ConfigDossier cross-config stale detail misattribution once fetch settles', () => {
    const detailA = makeDetail('cfg-a', 40);
    const detailB = makeDetail('cfg-b', 16);

    let stateVal = $state.raw<{
      recordKey: string;
      detail: JointConfigDetail | null;
      pending: boolean;
    }>({ recordKey: 'cfg-a', detail: detailA, pending: false });
    let prev: JointConfigDetail | null = null;
    const displayDetail = $derived.by(() => {
      const next = resolveDossierDisplayDetail(
        stateVal.detail,
        prev,
        stateVal.recordKey,
        stateVal.pending,
      );
      prev = next;
      return next;
    });
    const isPending = $derived(
      isDossierDetailPending(displayDetail, stateVal.recordKey, stateVal.pending),
    );

    const stop = $effect.root(() => {
      expect(displayDetail?.key).toBe('cfg-a');
      expect(isPending).toBe(false);

      stateVal = { recordKey: 'cfg-b', detail: null, pending: true };
      flushSync();
      expect(displayDetail?.key).toBe('cfg-a');
      expect(isPending).toBe(true);

      stateVal = { recordKey: 'cfg-b', detail: null, pending: false };
      flushSync();
      expect(displayDetail).toBeNull();
      expect(isPending).toBe(false);

      stateVal = { recordKey: 'cfg-b', detail: detailB, pending: false };
      flushSync();
      expect(displayDetail?.key).toBe('cfg-b');
      expect(isPending).toBe(false);

      stateVal = { recordKey: 'cfg-c', detail: detailB, pending: false };
      flushSync();
      expect(displayDetail).toBeNull();
      expect(isPending).toBe(false);
    });
    stop();
  });
});
