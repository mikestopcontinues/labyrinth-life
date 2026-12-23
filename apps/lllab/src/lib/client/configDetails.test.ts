import { createRoot, createSignal, flush } from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { JointConfigDetail } from '~/lib/domain/schemas';

const fetchConfigDetailsMock = vi.fn();

vi.mock('~/lib/server/rpc', () => ({
  fetchConfigDetails: (...args: unknown[]) => fetchConfigDetailsMock(...args),
}));

import { useConfigDetails } from './configDetails';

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
        () => 'v9',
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
      expect(fetchConfigDetailsMock).toHaveBeenCalledWith(['cfg-lazy'], 'v9');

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
        () => 'v9',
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
});
