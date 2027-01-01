import fs from 'node:fs';
import path from 'node:path';
import { repoRoot } from './helpers';

const MP_ENCODER_HASH = 0x419b_39eb_ac5b_8c57n;
const SOLO_ENCODER_HASH = 0xe2b9_57c3_8b25_e161n;

export const MP_MODEL_R2_KEY =
  'lablife-models/checkpoints/generalist-v13-film/alphazero-generalist-v13.llnn';
export const SOLO_MODEL_R2_KEY = 'lablife-models/checkpoints/solo-v7b/best.llnn';

type LlnnLayer =
  | { readonly kind: 'linear'; readonly inDim: number; readonly outDim: number }
  | { readonly kind: 'ln'; readonly dim: number };

function encodeLlnnBytes(
  family: 1 | 2,
  dims: readonly [number, number, number, number, number, number, number],
  encoderHash: bigint,
  layers: readonly LlnnLayer[],
): Uint8Array {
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
  view.setUint32(8, family, true);
  for (let i = 0; i < dims.length; i++) {
    view.setUint32(12 + i * 4, dims[i]!, true);
  }
  view.setBigUint64(40, encoderHash, true);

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
 * Constructs a valid, finite, deterministic `LLNN` v1 MP AlphaZero weight buffer in memory
 * matching `lablife_ai::fast_net::MP_MODEL_DIMS` so local workerd E2E tests work cleanly in
 * clean CI environments with zero multi-MB Git weight blobs.
 */
function buildDeterministicMpLlnnBytes(): Uint8Array {
  const layers: LlnnLayer[] = [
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
  return encodeLlnnBytes(1, [64, 384, 128, 512, 64, 128, 6], MP_ENCODER_HASH, layers);
}

/**
 * Constructs a valid, finite, deterministic `LLNN` v1 Solo AlphaZero weight buffer in memory
 * matching `lablife_solo_ai::fast_net::SOLO_MODEL_DIMS` (`ModelFamily::SoloAz = 2`) and
 * `SOLO_ENCODER_HASH` (`0xe2b9_57c3_8b25_e161`).
 */
export function buildDeterministicSoloLlnnBytes(): Uint8Array {
  const layers: LlnnLayer[] = [
    { kind: 'linear', inDim: 64, outDim: 64 }, // rule_fc1
    { kind: 'linear', inDim: 64, outDim: 64 }, // rule_fc2
    { kind: 'linear', inDim: 448, outDim: 256 }, // in_fc (RULE_DIM 64 + STATE_DIM 384)
    { kind: 'ln', dim: 256 }, // in_ln
  ];
  for (let b = 0; b < 3; b++) {
    layers.push(
      { kind: 'ln', dim: 256 }, // res[b].ln1
      { kind: 'linear', inDim: 256, outDim: 256 }, // res[b].fc1
      { kind: 'ln', dim: 256 }, // res[b].ln2
      { kind: 'linear', inDim: 64, outDim: 512 }, // res[b].film_fc
      { kind: 'linear', inDim: 256, outDim: 256 }, // res[b].fc2
    );
  }
  layers.push(
    { kind: 'ln', dim: 256 }, // trunk_ln
    { kind: 'linear', inDim: 256, outDim: 128 }, // val_fc1
    { kind: 'linear', inDim: 128, outDim: 2 }, // val_fc2 ([z_raw, pwin_logit])
    { kind: 'linear', inDim: 256, outDim: 128 }, // state_to_act
    { kind: 'linear', inDim: 112, outDim: 128 }, // act_fc1 (ACTION_DIM 112)
    { kind: 'ln', dim: 128 }, // act_ln1
    { kind: 'linear', inDim: 64, outDim: 256 }, // act_film_fc
    // FastActionSetBlock
    { kind: 'ln', dim: 128 }, // attn_ln
    { kind: 'linear', inDim: 128, outDim: 384 }, // attn_qkv
    { kind: 'linear', inDim: 128, outDim: 128 }, // attn_out
    { kind: 'ln', dim: 128 }, // act_ffn_ln
    { kind: 'linear', inDim: 128, outDim: 128 }, // act_ffn1
    { kind: 'linear', inDim: 128, outDim: 128 }, // act_ffn2
    { kind: 'linear', inDim: 128, outDim: 64 }, // act_score
    { kind: 'linear', inDim: 64, outDim: 1 }, // act_out
    { kind: 'linear', inDim: 112, outDim: 1 }, // act_skip
  );
  return encodeLlnnBytes(2, [64, 384, 112, 256, 64, 128, 3], SOLO_ENCODER_HASH, layers);
}

/**
 * Returns the path to the local trained v13 LLNN checkpoint when present, or writes a valid
 * deterministic synthetic v13 LLNN fixture into `fallbackDir` so local R2 seeding always succeeds.
 */
export function resolveOrCreateLocalMpLlnnFile(fallbackDir: string): string {
  const localV13 = path.join(
    repoRoot,
    'checkpoints/generalist-v13-film/alphazero-generalist-v13.llnn',
  );
  if (fs.existsSync(localV13)) {
    return localV13;
  }
  const fixturePath = path.join(fallbackDir, 'alphazero-generalist-v13.llnn');
  fs.writeFileSync(fixturePath, buildDeterministicMpLlnnBytes());
  return fixturePath;
}

/**
 * Returns the path to the local trained Solo v7b LLNN checkpoint when present, or writes a valid
 * deterministic synthetic Solo LLNN fixture into `fallbackDir` so local R2 seeding always succeeds.
 */
export function resolveOrCreateLocalSoloLlnnFile(fallbackDir: string): string {
  const localSolo = path.join(repoRoot, 'checkpoints/solo-v7b/best.llnn');
  if (fs.existsSync(localSolo)) {
    return localSolo;
  }
  const fixturePath = path.join(fallbackDir, 'solo-v7b-best.llnn');
  fs.writeFileSync(fixturePath, buildDeterministicSoloLlnnBytes());
  return fixturePath;
}
