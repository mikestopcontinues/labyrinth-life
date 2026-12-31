import type { RulesetSpec } from '@lablife/contract';
import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import { chooseAiAction, createAiRng } from './ai';
import { PLAYER_COLORS, type DeckGenerationConfig, type DeckGenerator } from './deck';
import { applyAction, createGame, getActingPlayerIndex, validateStateInvariants } from './engine';
import { CANONICAL_RULESET, createRuleset, getDefaultTargetPoints } from './ruleset';
import {
  POWER_NAMES,
  type AiDifficulty,
  type GameState,
  type PlayerConfig,
  type PowerName,
} from './types';

export type SimulationOptions = {
  readonly games: number;
  readonly seedPrefix?: string;
  readonly playerCount?: number;
  readonly difficulties?: readonly AiDifficulty[];
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetSpec>;
  readonly deckConfig?: Partial<DeckGenerationConfig>;
  readonly deckGenerator?: DeckGenerator;
  readonly maxStepsPerGame?: number;
  readonly checkInvariants?: boolean;
  readonly alphazeroSims?: number;
};

export type PowerStats = {
  readonly power: PowerName;
  readonly uses: number;
  readonly fizzles: number;
  readonly fizzleRate: number;
  readonly winnerUseRate: number;
  readonly avgUsesPerGame: number;
};

export type SimulationReport = {
  readonly rulesetId: string;
  readonly gamesRequested: number;
  readonly gamesCompleted: number;
  readonly gamesTimedOut: number;
  readonly invariantFailures: number;
  readonly avgTurns: number;
  readonly minTurns: number;
  readonly maxTurns: number;
  readonly avgWinningScore: number;
  readonly avgScoreSpread: number;
  readonly avgMaxBoardCards: number;
  readonly seatWins: readonly number[];
  readonly seatWinRates: readonly number[];
  readonly deadEndsPerGame: number;
  readonly voidsPerGame: number;
  readonly suddenDeathGames: number;
  readonly armageddonGames: number;
  readonly drawGames: number;
  readonly deadlockGames: number;
  readonly reshufflesPerGame: number;
  readonly endgameTriggeredGames: number;
  readonly maxGreedChainObserved: number;
  readonly greedChainsOver3: number;
  readonly powerStats: readonly PowerStats[];
};

type RustSimReport = {
  readonly rulesetId: string;
  readonly totalGames: number;
  readonly completedGames: number;
  readonly timedOutGames: number;
  readonly avgTurns: number;
  readonly minTurns: number;
  readonly maxTurns: number;
  readonly avgMaxBoardCards: number;
  readonly avgWinningScore: number;
  readonly avgScoreSpread: number;
  readonly deadEndsPerGame: number;
  readonly voidsPerGame: number;
  readonly suddenDeathsPerGame: number;
  readonly armageddonsPerGame: number;
  readonly deadlocksPerGame: number;
  readonly drawsPerGame: number;
  readonly winRateBySeat: readonly number[];
  readonly powerUsage: Readonly<Record<PowerName, number>>;
  readonly powerFizzles: Readonly<Record<PowerName, number>>;
  readonly invariantViolationCount: number;
};

export const runSingleGame = (
  seed: string,
  players: readonly PlayerConfig[],
  ruleset?: Partial<RulesetSpec>,
  targetPoints?: number,
  maxSteps = 4000,
  checkInvariants = false,
  deckConfig?: Partial<DeckGenerationConfig>,
  deckGenerator?: DeckGenerator,
): {
  readonly finalState: GameState;
  readonly steps: number;
  readonly maxBoardCards: number;
  readonly invariantErrors: string[];
} => {
  let state = createGame({ seed, players, ruleset, targetPoints, deckConfig, deckGenerator });
  const rng = createAiRng(`sim:${seed}`);
  const invariantErrors: string[] = [];
  let steps = 0;
  let maxBoardCards = Object.keys(state.board).length;

  while (state.phase.kind !== 'game-over' && steps < maxSteps) {
    if (checkInvariants) {
      const errs = validateStateInvariants(state);
      if (errs.length > 0) {
        invariantErrors.push(...errs);
        break;
      }
    }
    const actorIdx = getActingPlayerIndex(state);
    const control = state.players[actorIdx]?.control ?? 'medium';
    const diff: AiDifficulty = control === 'human' ? 'medium' : control;
    const action = chooseAiAction(state, diff, rng);
    const next = applyAction(state, action);
    if (!next.ok) {
      invariantErrors.push(`Step ${steps}: ${next.error.code} - ${next.error.message}`);
      break;
    }
    state = next.value;
    const bCount = Object.keys(state.board).length;
    if (bCount > maxBoardCards) maxBoardCards = bCount;
    steps++;
  }

  return { finalState: state, steps, maxBoardCards, invariantErrors };
};

/**
 * Runs a full multi-game batch simulation natively inside Rust WASM (50–100× faster than JS).
 */
export const runSimulation = (options: SimulationOptions): SimulationReport => {
  const playerCount = options.playerCount ?? options.difficulties?.length ?? 3;
  const difficulties: AiDifficulty[] = Array.from(
    { length: playerCount },
    (_, i) => options.difficulties?.[i] ?? 'medium',
  );
  const ruleset = options.ruleset ? createRuleset(options.ruleset) : CANONICAL_RULESET;
  const targetPoints = options.targetPoints ?? getDefaultTargetPoints(playerCount);
  const seedPrefix = options.seedPrefix ?? `sim-v13-${ruleset.board}`;
  const maxStepsPerGame = options.maxStepsPerGame ?? 4000;

  const prebuiltDecks = options.deckGenerator
    ? Array.from(
        { length: options.games },
        (_, g) =>
          options.deckGenerator!.getOrCreateDeck(`${seedPrefix}-${g + 1}`, options.deckConfig)
            .cards,
      )
    : null;

  const raw = ensureWasmReady().wasm_run_simulation(
    JSON.stringify({
      games: options.games,
      difficulties,
      ruleset,
      targetPoints,
      seedPrefix,
      maxStepsPerGame,
      checkInvariants: options.checkInvariants ?? false,
      prebuiltDecks,
      alphazeroSims: options.alphazeroSims,
    }),
  );
  const r = parseWasmJson<RustSimReport>(raw);
  const denomG = Math.max(1, r.totalGames);
  const seatWins = r.winRateBySeat.map((rate) => rate * r.completedGames);
  const suddenDeathGames = Math.round(r.suddenDeathsPerGame * r.totalGames);
  const armageddonGames = Math.round(r.armageddonsPerGame * r.totalGames);
  const drawGames = Math.round(r.drawsPerGame * r.totalGames);
  const deadlockGames = Math.round(r.deadlocksPerGame * r.totalGames);

  const powerStats: PowerStats[] = POWER_NAMES.map((power) => {
    const uses = r.powerUsage[power] ?? 0;
    const fizzles = r.powerFizzles[power] ?? 0;
    const total = uses + fizzles;
    return {
      power,
      uses,
      fizzles,
      fizzleRate: total > 0 ? fizzles / total : 0,
      winnerUseRate: 0,
      avgUsesPerGame: uses / denomG,
    };
  });

  return {
    rulesetId: r.rulesetId,
    gamesRequested: r.totalGames,
    gamesCompleted: r.completedGames,
    gamesTimedOut: r.timedOutGames,
    invariantFailures: r.invariantViolationCount,
    avgTurns: r.avgTurns,
    minTurns: r.minTurns,
    maxTurns: r.maxTurns,
    avgWinningScore: r.avgWinningScore,
    avgScoreSpread: r.avgScoreSpread,
    avgMaxBoardCards: r.avgMaxBoardCards,
    seatWins,
    seatWinRates: r.winRateBySeat,
    deadEndsPerGame: r.deadEndsPerGame,
    voidsPerGame: r.voidsPerGame,
    suddenDeathGames,
    armageddonGames,
    drawGames,
    deadlockGames,
    reshufflesPerGame: 0,
    endgameTriggeredGames: suddenDeathGames + armageddonGames + drawGames + deadlockGames,
    maxGreedChainObserved: 0,
    greedChainsOver3: 0,
    powerStats,
  };
};

export const createDefaultPlayers = (
  count: number,
  difficulties?: readonly AiDifficulty[],
): PlayerConfig[] =>
  Array.from({ length: count }, (_, i) => ({
    name: `AI ${i + 1}`,
    control: difficulties?.[i] ?? 'medium',
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));
