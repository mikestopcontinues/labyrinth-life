import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test, vi } from 'vitest';
import {
  ensureWasmReady,
  hasAlphaZeroWeights,
  hasModelSlot,
  initEngine,
  lastWeightLoadError,
  loadAlphaZeroWeights,
  loadModelSlot,
} from '#wasm-runtime';
import { chooseAiAction, createAiRng } from './ai';
import { createGame, getLegalActions } from './engine';
import { RULESET_PRESETS } from './ruleset';
import { createDefaultPlayers, runSimulation } from './simulate';

const MP_ENCODER_HASH = 0x419b_39eb_ac5b_8c57n;

/**
 * Constructs a valid, finite, deterministic `LLNN` v1 MP AlphaZero weight buffer in memory
 * matching `lablife_ai::fast_net::MP_MODEL_DIMS` so CI runs cleanly with zero Git weight blobs.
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
  // Header: "LLNN", schema_version=1, family=MpAz(1), dims(64,384,128,512,64,128,6), encoder_hash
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
      // Small finite f16 weights (~0.0156 = 0x2400) on diagonal entries, 0 elsewhere; zero biases.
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

function localLegacyV12LlnnIfPresent(): Uint8Array | null {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const v12Path = path.resolve(
    here,
    '../../../checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn',
  );
  if (fs.existsSync(v12Path)) {
    return new Uint8Array(fs.readFileSync(v12Path));
  }
  return null;
}

describe('AI difficulty levels and headless simulation', () => {
  test('runs complete games cleanly across easy, medium, and hard AI with 0 invariant errors', () => {
    const report = runSimulation({
      games: 6,
      seedPrefix: 'ai-test',
      playerCount: 3,
      difficulties: ['easy', 'medium', 'hard'],
      targetPoints: 12,
      checkInvariants: true,
    });

    expect(report.gamesCompleted).toBe(6);
    expect(report.gamesTimedOut).toBe(0);
    expect(report.invariantFailures).toBe(0);
    expect(report.powerStats).toHaveLength(16);
  }, 30_000);

  test('hard AI beats easy AI significantly over a head-to-head match', () => {
    const report = runSimulation({
      games: 12,
      seedPrefix: 'hard-vs-easy',
      playerCount: 2,
      difficulties: ['easy', 'hard'],
      targetPoints: 10,
      checkInvariants: false,
    });

    expect(report.gamesCompleted).toBe(12);
    // Seat 1 (hard AI) should outperform Seat 0 (easy AI)
    expect(report.seatWinRates[1]!).toBeGreaterThan(report.seatWinRates[0]!);
  }, 30_000);

  test('supports all v13 ruleset presets with 0 invariant failures', () => {
    for (const presetId of [
      'v13-open-canonical',
      'v13-pm18-canonical',
      'v13-single-card-sanctuary',
      'v13-peek-and-swap',
      'v13-keep-goal-hand',
      'v13-local-teleport',
    ]) {
      const preset = RULESET_PRESETS.find((p) => p.id === presetId);
      expect(preset, `preset ${presetId} must exist`).toBeDefined();
      const report = runSimulation({
        games: 2,
        seedPrefix: `preset-${presetId}`,
        playerCount: 2,
        difficulties: ['medium', 'medium'],
        targetPoints: 10,
        ruleset: preset!.spec,
        checkInvariants: true,
      });
      expect(report.gamesCompleted).toBe(2);
      expect(report.invariantFailures).toBe(0);
    }
  }, 45_000);

  test('loads deterministic v13 LLNN weights inside Rust WASM and rejects legacy v12 hash mismatch cleanly', async () => {
    const validBytes = buildDeterministicMpLlnnBytes();
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-llnn-test-'));
    const tmpModelPath = path.join(tmpDir, 'test-v13.llnn');
    try {
      fs.writeFileSync(tmpModelPath, validBytes);
      await initEngine({ alphazeroWeightsPath: tmpModelPath });
      expect(hasAlphaZeroWeights()).toBe(true);
      expect(lastWeightLoadError()).toBeNull();
      expect(hasModelSlot('default')).toBe(true);
      expect(hasModelSlot('nonexistent-slot')).toBe(false);

      loadModelSlot('preview', buildDeterministicMpLlnnBytes());
      expect(hasModelSlot('preview')).toBe(true);
      expect(lastWeightLoadError()).toBeNull();

      const legacyV12 = localLegacyV12LlnnIfPresent();
      if (legacyV12) {
        expect(() => loadModelSlot('legacy-v12', legacyV12)).toThrow();
        expect(hasModelSlot('legacy-v12')).toBe(false);
        expect(lastWeightLoadError()).not.toBeNull();
        // Reload valid v13 default to leave clean state
        loadAlphaZeroWeights(validBytes);
        expect(lastWeightLoadError()).toBeNull();
      }

      const singleCard = RULESET_PRESETS.find((p) => p.id === 'v13-single-card-sanctuary');
      expect(singleCard).toBeDefined();
      const report = runSimulation({
        games: 4,
        seedPrefix: 'wasm-az-v13-test',
        playerCount: 2,
        difficulties: ['az-club', 'az-novice'],
        targetPoints: 12,
        ruleset: singleCard!.spec,
        alphazeroSims: 16,
        checkInvariants: true,
      });
      expect(report.gamesCompleted).toBe(4);
      expect(report.invariantFailures).toBe(0);

      // Default alphazeroSims in chooseAiAction must be 0 so calibrated Rust tier mcts_config() applies
      const state = createGame({
        seed: 'az-default-sims-check',
        players: createDefaultPlayers(2, ['az-novice', 'az-novice']),
        ruleset: singleCard!.spec,
      });
      const spy = vi.spyOn(ensureWasmReady(), 'wasm_choose_ai_action');
      try {
        const act = chooseAiAction(state, 'az-novice', createAiRng('seed-1'));
        expect(getLegalActions(state)).toContainEqual(act);
        expect(spy).toHaveBeenCalledWith(expect.any(String), 'az-novice', expect.any(String), 0);
      } finally {
        spy.mockRestore();
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }, 60_000);

  test('loadModelSlot and loadAlphaZeroWeights record and clear lastWeightLoadError without clobbering valid slots', async () => {
    const here = path.dirname(fileURLToPath(import.meta.url));
    const validBytes = buildDeterministicMpLlnnBytes();

    // Seed valid slots first
    loadModelSlot('preview', validBytes);
    expect(hasModelSlot('preview')).toBe(true);
    expect(lastWeightLoadError()).toBeNull();

    // Failed load into an existing slot records lastWeightLoadError and preserves the existing valid slot
    expect(() => loadModelSlot('preview', new Uint8Array([0x42, 0x41, 0x44, 0x21]))).toThrow();
    expect(lastWeightLoadError()).toMatch(/Invalid model weights header/i);
    expect(hasModelSlot('preview')).toBe(true);

    // Failed load into a new slot leaves hasModelSlot(slot) === false and updates lastWeightLoadError
    expect(() => loadModelSlot('broken-slot', new Uint8Array(32))).toThrow();
    expect(hasModelSlot('broken-slot')).toBe(false);
    expect(lastWeightLoadError()).not.toBeNull();

    // Successful loadModelSlot clears lastWeightLoadError back to null
    loadModelSlot('preview', validBytes);
    expect(lastWeightLoadError()).toBeNull();
    expect(hasModelSlot('preview')).toBe(true);

    // Failed loadAlphaZeroWeights records error without clobbering default slot, and valid reload clears it
    loadAlphaZeroWeights(validBytes);
    expect(hasAlphaZeroWeights()).toBe(true);
    expect(() => loadAlphaZeroWeights(new Uint8Array([1, 2, 3, 4]))).toThrow();
    expect(lastWeightLoadError()).toMatch(/Invalid model weights header/i);
    expect(hasAlphaZeroWeights()).toBe(true);
    loadAlphaZeroWeights(validBytes);
    expect(lastWeightLoadError()).toBeNull();

    // Failed initEngine with missing file path throws Error and records Error.message in lastWeightLoadError
    await expect(
      initEngine({ alphazeroWeightsPath: path.join(here, '__does_not_exist__.llnn') }),
    ).rejects.toThrow();
    expect(lastWeightLoadError()).toMatch(/ENOENT|no such file/i);
    loadAlphaZeroWeights(validBytes);
    expect(lastWeightLoadError()).toBeNull();
  }, 60_000);
});
