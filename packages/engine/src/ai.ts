import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import type { AiDifficulty, GameAction, GameState } from './types';

export type AiRng = () => number;

export const createAiRng = (seed: string): AiRng => {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  let state = h >>> 0;
  return () => {
    const next = (state + 0x6d2b79f5) | 0;
    state = next >>> 0;
    let t = Math.imul(next ^ (next >>> 15), 1 | next);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
};

/**
 * Selects a legal action for the acting player using the canonical Rust WASM core:
 * - `'easy'`, `'medium'`, `'hard'`: Stage-1 heuristic policies (runway + quadratic bash-the-leader)
 * - `'az-novice' | 'az-casual' | 'az-club' | 'az-expert' | 'az-master' | 'az-oracle'`: Calibrated Burn AlphaZero v4 tiers (LAZ3 f16 + Root Determinized FPU-PUCT MCTS)
 */
export const chooseAiAction = (
  state: GameState,
  difficulty: AiDifficulty,
  rng?: AiRng,
  alphazeroSims = 64,
): GameAction => {
  const seedStr = rng
    ? `${state.seed}:${state.turn}:${state.events.length}:${Math.floor(rng() * 1e9)}`
    : `${state.seed}:${state.turn}:${state.events.length}`;
  const raw = ensureWasmReady().wasm_choose_ai_action(
    JSON.stringify(state),
    difficulty,
    seedStr,
    alphazeroSims,
  );
  return parseWasmJson<GameAction>(raw);
};
