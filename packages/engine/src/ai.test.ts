import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test, vi } from 'vitest';
import {
  ensureWasmReady,
  hasAlphaZeroWeights,
  hasModelSlot,
  initEngine,
  lastWeightLoadError,
  loadModelSlot,
} from '#wasm-runtime';
import { chooseAiAction, createAiRng } from './ai';
import { createGame, getLegalActions } from './engine';
import { RULESET_PRESETS } from './ruleset';
import { createDefaultPlayers, runSimulation } from './simulate';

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

  test('supports v8 human playtesting kit presets with 0 invariant failures', () => {
    for (const presetId of [
      'v8-kit1-double-crown',
      'v8-kit2-simpler-ring',
      'v8-kit3-max-bgg-open',
      'v8-kit4-purist-1edit',
      'v8-kit1-playmat-pm9',
      'all-cards-connected',
    ]) {
      const preset = RULESET_PRESETS.find((p) => p.id === presetId);
      expect(preset, `preset ${presetId} must exist`).toBeDefined();
      const report = runSimulation({
        games: 2,
        seedPrefix: `preset-${presetId}`,
        playerCount: 2,
        difficulties: ['medium', 'medium'],
        targetPoints: 10,
        ruleset: preset!,
        checkInvariants: true,
      });
      expect(report.gamesCompleted).toBe(2);
      expect(report.invariantFailures).toBe(0);
    }
  }, 45_000);

  test('loads trained Burn LAZ4 v8 weights and runs calibrated AlphaZero tiers inside Rust WASM', async () => {
    const here = path.dirname(fileURLToPath(import.meta.url));
    const modelPath = path.resolve(
      here,
      '../../../apps/playtest/public/models/alphazero-generalist-v11.laz',
    );
    expect(fs.existsSync(modelPath)).toBe(true);
    await initEngine({ alphazeroWeightsPath: modelPath });
    expect(hasAlphaZeroWeights()).toBe(true);
    expect(lastWeightLoadError()).toBeNull();
    expect(hasModelSlot('default')).toBe(true);
    expect(hasModelSlot('nonexistent-slot')).toBe(false);
    loadModelSlot('preview', new Uint8Array(fs.readFileSync(modelPath)));
    expect(hasModelSlot('preview')).toBe(true);

    const kit1 = RULESET_PRESETS.find((p) => p.id === 'v8-kit1-double-crown');
    expect(kit1).toBeDefined();
    const report = runSimulation({
      games: 4,
      seedPrefix: 'wasm-az-v8-test',
      playerCount: 2,
      difficulties: ['az-club', 'az-novice'],
      targetPoints: 12,
      ruleset: kit1!,
      alphazeroSims: 16,
      checkInvariants: true,
    });
    expect(report.gamesCompleted).toBe(4);
    expect(report.invariantFailures).toBe(0);

    // Default alphazeroSims in chooseAiAction must be 0 so calibrated Rust tier mcts_config() applies
    const state = createGame({
      seed: 'az-default-sims-check',
      players: createDefaultPlayers(2, ['az-novice', 'az-novice']),
      ruleset: kit1!,
    });
    const spy = vi.spyOn(ensureWasmReady(), 'wasm_choose_ai_action');
    try {
      const act = chooseAiAction(state, 'az-novice', createAiRng('seed-1'));
      expect(getLegalActions(state)).toContainEqual(act);
      expect(spy).toHaveBeenCalledWith(expect.any(String), 'az-novice', expect.any(String), 0);
    } finally {
      spy.mockRestore();
    }
  }, 60_000);
});
