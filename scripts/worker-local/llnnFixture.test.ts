import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  initSync,
  wasm_has_solo_model_slot,
  wasm_last_solo_weight_load_error,
  wasm_load_solo_model_slot,
  WasmSoloSession,
} from '../../packages/engine/dist-wasm/lablife_wasm.js';
import { repoRoot } from './helpers';
import { buildDeterministicSoloLlnnBytes, resolveOrCreateLocalSoloLlnnFile } from './llnnFixture';

const SOLO_MODEL_SLOT = 'solo.alphazero.active';

describe('Solo LLNN fixture', () => {
  it('loads synthetic Solo LLNN bytes through SoloFastNet and returns a valid AZ hint', () => {
    const wasmPath = path.join(repoRoot, 'packages/engine/dist-wasm/lablife_wasm_bg.wasm');
    initSync({ module: fs.readFileSync(wasmPath) });

    const bytes = buildDeterministicSoloLlnnBytes();
    wasm_load_solo_model_slot(SOLO_MODEL_SLOT, bytes);
    expect(wasm_last_solo_weight_load_error()).toBeUndefined();
    expect(wasm_has_solo_model_slot(SOLO_MODEL_SLOT)).toBe(true);

    const session = new WasmSoloSession('solo-llnn-fixture-test', 'shadow-hunt');
    try {
      const hintRaw = session.choose_hint_action_json(
        'az',
        'hint-fixture-seed',
        4,
        SOLO_MODEL_SLOT,
      );
      const parsed: unknown = JSON.parse(hintRaw);
      expect(parsed).toMatchObject({ type: expect.any(String) });
      const appliedRaw = session.apply_action_and_state_json(hintRaw, false);
      const applied: unknown = JSON.parse(appliedRaw);
      expect(applied).toMatchObject({ ok: true, value: { actionCount: 1 } });
      expect(session.action_count()).toBe(1);
    } finally {
      session.free();
    }
  });

  it('resolves or writes a non-empty local Solo LLNN file cleanly', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-solo-fixture-'));
    try {
      const resolved = resolveOrCreateLocalSoloLlnnFile(tmpDir);
      expect(fs.existsSync(resolved)).toBe(true);
      expect(fs.statSync(resolved).size).toBeGreaterThan(48);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
