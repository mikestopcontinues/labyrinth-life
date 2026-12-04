import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vitest';
import { hasAlphaZeroWeights, initEngine } from '#wasm-runtime';
import { RULESET_PRESETS } from './ruleset';
import { runSimulation } from './simulate';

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

  test('supports ruleset preset simulations (floor 0, all-cards connected, skyscraper)', () => {
    for (const presetId of [
      'no-negative-scores',
      'all-cards-connected',
      'tight-board-skyscraper',
    ]) {
      const preset = RULESET_PRESETS.find((p) => p.id === presetId)!;
      const report = runSimulation({
        games: 2,
        seedPrefix: `preset-${presetId}`,
        playerCount: 2,
        difficulties: ['medium', 'medium'],
        targetPoints: 10,
        ruleset: preset,
        checkInvariants: true,
      });
      expect(report.gamesCompleted).toBe(2);
      expect(report.invariantFailures).toBe(0);
    }
  }, 30_000);

  test('loads trained Burn LAZ1 weights and runs AlphaZero MCTS inside Rust WASM', async () => {
    const here = path.dirname(fileURLToPath(import.meta.url));
    const modelPath = path.resolve(
      here,
      '../../../apps/playtest/public/models/alphazero-generalist-v2.laz',
    );
    expect(fs.existsSync(modelPath)).toBe(true);
    await initEngine({ alphazeroWeightsPath: modelPath });
    expect(hasAlphaZeroWeights()).toBe(true);

    const report = runSimulation({
      games: 4,
      seedPrefix: 'wasm-az-test',
      playerCount: 2,
      difficulties: ['alphazero', 'easy'],
      targetPoints: 7,
      alphazeroSims: 24,
      checkInvariants: true,
    });
    expect(report.gamesCompleted).toBe(4);
    expect(report.invariantFailures).toBe(0);
    expect(report.seatWinRates[0]!).toBeGreaterThanOrEqual(0.5);
  }, 30_000);
});
