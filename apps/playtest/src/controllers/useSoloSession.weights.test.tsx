import { createRoot, createSignal, flush } from 'solid-js';
import type { SoloPresetId } from '@lablife/engine';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import { useSoloSession } from './useSoloSession';

const buildTestSoloLlnnBytes = (): Uint8Array => {
  type Layer =
    | { readonly kind: 'linear'; readonly inDim: number; readonly outDim: number }
    | { readonly kind: 'ln'; readonly dim: number };
  const layers: Layer[] = [
    { kind: 'linear', inDim: 64, outDim: 64 },
    { kind: 'linear', inDim: 64, outDim: 64 },
    { kind: 'linear', inDim: 448, outDim: 256 },
    { kind: 'ln', dim: 256 },
  ];
  for (let b = 0; b < 3; b++) {
    layers.push(
      { kind: 'ln', dim: 256 },
      { kind: 'linear', inDim: 256, outDim: 256 },
      { kind: 'ln', dim: 256 },
      { kind: 'linear', inDim: 64, outDim: 512 },
      { kind: 'linear', inDim: 256, outDim: 256 },
    );
  }
  layers.push(
    { kind: 'ln', dim: 256 },
    { kind: 'linear', inDim: 256, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 2 },
    { kind: 'linear', inDim: 256, outDim: 128 },
    { kind: 'linear', inDim: 112, outDim: 128 },
    { kind: 'ln', dim: 128 },
    { kind: 'linear', inDim: 64, outDim: 256 },
    { kind: 'ln', dim: 128 },
    { kind: 'linear', inDim: 128, outDim: 384 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'ln', dim: 128 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 64 },
    { kind: 'linear', inDim: 64, outDim: 1 },
    { kind: 'linear', inDim: 112, outDim: 1 },
  );
  let total = 48;
  for (const l of layers) {
    total += l.kind === 'linear' ? 8 + l.inDim * l.outDim * 2 + l.outDim * 4 : 8 + l.dim * 8;
  }
  const out = new Uint8Array(total);
  const view = new DataView(out.buffer);
  out.set([0x4c, 0x4c, 0x4e, 0x4e], 0);
  view.setUint32(4, 1, true);
  view.setUint32(8, 2, true);
  const dims = [64, 384, 112, 256, 64, 128, 3];
  for (let i = 0; i < dims.length; i++) view.setUint32(12 + i * 4, dims[i]!, true);
  view.setBigUint64(40, 0xe2b9_57c3_8b25_e161n, true);
  let off = 48;
  for (const l of layers) {
    if (l.kind === 'linear') {
      view.setUint32(off, l.inDim, true);
      view.setUint32(off + 4, l.outDim, true);
      off += 8;
      for (let r = 0; r < l.outDim; r++) {
        view.setUint16(off + (r * l.inDim + (r % l.inDim)) * 2, 0x2400, true);
      }
      off += l.inDim * l.outDim * 2 + l.outDim * 4;
    } else {
      view.setUint32(off, l.dim, true);
      view.setFloat32(off + 4, 1e-5, true);
      off += 8;
      for (let i = 0; i < l.dim; i++) view.setFloat32(off + i * 4, 1.0, true);
      off += l.dim * 8;
    }
  }
  return out;
};

describe('useSoloSession neural weight loading (isolated WASM slot)', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('retries after transient failure and keeps ismcts32 on wave1 across v7 -> wave1 -> v7 switches', async () => {
    const validBytes = buildTestSoloLlnnBytes();
    let attempt = 0;
    const fetchMock = vi.fn((input: string | URL | Request) => {
      const url =
        typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      if (url === '/api/models') {
        attempt += 1;
        if (attempt === 1) {
          return Promise.reject(new Error('transient network error'));
        }
        return Promise.resolve(
          new Response(JSON.stringify({ models: [{ id: 'solo.alphazero.active' }] }), {
            status: 200,
          }),
        );
      }
      return Promise.resolve(new Response(new Uint8Array(validBytes), { status: 200 }));
    });
    vi.stubGlobal('fetch', fetchMock);

    const [preset, setPreset] = createSignal<SoloPresetId>('shadow-hunt');
    let disposeRoot: (() => void) | undefined;
    try {
      let api!: ReturnType<typeof useSoloSession>;
      createRoot((dispose) => {
        disposeRoot = dispose;
        api = useSoloSession({
          presetId: preset,
          seed: () => 'retry-and-switch',
        });
      });
      flush();

      // 1st click fails transiently -> falls back to ismcts32
      await api.handleRequestHint();
      flush();
      expect(api.hintEngine()).toBe('ismcts32');
      expect(attempt).toBe(1);

      // 2nd click retries and loads valid Solo LLNN weights -> uses az!
      await api.handleRequestHint();
      flush();
      expect(attempt).toBe(2);
      expect(api.hintEngine()).toBe('az');

      // Switch v7 -> wave1: must run ismcts32 with zero extra fetches even with az loaded in WASM
      const callsBeforeWave1 = fetchMock.mock.calls.length;
      setPreset('the-other-you-cross-twin');
      flush();
      await api.handleRequestHint();
      flush();
      expect(api.hintEngine()).toBe('ismcts32');
      expect(api.hintLabel()).toMatch(/^Hint: lead with Twin [AB]$/);
      expect(fetchMock.mock.calls.length).toBe(callsBeforeWave1);

      // Switch wave1 -> v7: immediately reuses cached az slot with zero extra fetches
      setPreset('shadow-hunt');
      flush();
      await api.handleRequestHint();
      flush();
      expect(api.hintEngine()).toBe('az');
      expect(fetchMock.mock.calls.length).toBe(callsBeforeWave1);
    } finally {
      disposeRoot?.();
    }
  });
});
