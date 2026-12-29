import fs from 'node:fs';
import path from 'node:path';
import { repoRoot } from './helpers';

const MP_ENCODER_HASH = 0xdadb_4720_b656_310en;

/**
 * Constructs a valid, finite, deterministic `LLNN` v1 MP AlphaZero weight buffer in memory
 * matching `lablife_ai::fast_net::MP_MODEL_DIMS` so local workerd E2E tests work cleanly in
 * clean CI environments with zero multi-MB Git weight blobs.
 */
function buildDeterministicMpLlnnBytes(): Uint8Array {
  type Layer =
    | { readonly kind: 'linear'; readonly inDim: number; readonly outDim: number }
    | { readonly kind: 'ln'; readonly dim: number };

  const layers: Layer[] = [
    { kind: 'linear', inDim: 64, outDim: 64 },
    { kind: 'linear', inDim: 384, outDim: 512 },
    { kind: 'ln', dim: 512 },
  ];
  for (let b = 0; b < 6; b++) {
    layers.push(
      { kind: 'ln', dim: 512 },
      { kind: 'linear', inDim: 512, outDim: 512 },
      { kind: 'ln', dim: 512 },
      { kind: 'linear', inDim: 64, outDim: 1024 },
      { kind: 'linear', inDim: 512, outDim: 512 },
    );
  }
  layers.push(
    { kind: 'ln', dim: 512 },
    { kind: 'linear', inDim: 512, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 6 },
    { kind: 'linear', inDim: 512, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'ln', dim: 128 },
    { kind: 'ln', dim: 128 },
    { kind: 'linear', inDim: 128, outDim: 384 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'ln', dim: 128 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 128 },
    { kind: 'linear', inDim: 128, outDim: 64 },
    { kind: 'linear', inDim: 64, outDim: 1 },
  );

  let totalBytes = 48;
  for (const layer of layers) {
    totalBytes +=
      layer.kind === 'linear'
        ? 8 + layer.inDim * layer.outDim * 2 + layer.outDim * 4
        : 8 + layer.dim * 8;
  }

  const out = new Uint8Array(totalBytes);
  const view = new DataView(out.buffer);
  out.set([0x4c, 0x4c, 0x4e, 0x4e], 0);
  view.setUint32(4, 1, true);
  view.setUint32(8, 1, true);
  const dims = [64, 384, 128, 512, 64, 128, 6];
  for (let i = 0; i < dims.length; i++) {
    view.setUint32(12 + i * 4, dims[i]!, true);
  }
  view.setBigUint64(40, MP_ENCODER_HASH, true);

  let off = 48;
  for (const layer of layers) {
    if (layer.kind === 'linear') {
      view.setUint32(off, layer.inDim, true);
      view.setUint32(off + 4, layer.outDim, true);
      off += 8;
      const stride = layer.inDim;
      for (let r = 0; r < layer.outDim; r++) {
        const c = r % stride;
        view.setUint16(off + (r * stride + c) * 2, 0x2400, true);
      }
      off += layer.inDim * layer.outDim * 2 + layer.outDim * 4;
    } else {
      view.setUint32(off, layer.dim, true);
      view.setFloat32(off + 4, 1e-5, true);
      off += 8;
      for (let i = 0; i < layer.dim; i++) {
        view.setFloat32(off + i * 4, 1.0, true);
      }
      off += layer.dim * 8;
    }
  }
  return out;
}

/**
 * Returns the path to the local trained v12 LLNN checkpoint when present, or writes a valid
 * deterministic synthetic LLNN fixture into `fallbackDir` so local R2 seeding always succeeds.
 */
export function resolveOrCreateLocalMpLlnnFile(fallbackDir: string): string {
  const localV12 = path.join(
    repoRoot,
    'checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn',
  );
  if (fs.existsSync(localV12)) {
    return localV12;
  }
  const fixturePath = path.join(fallbackDir, 'alphazero-generalist-v12.llnn');
  fs.writeFileSync(fixturePath, buildDeterministicMpLlnnBytes());
  return fixturePath;
}
