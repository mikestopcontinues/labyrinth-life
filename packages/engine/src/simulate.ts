import { chooseAiAction, createAiRng } from './ai';
import { applyAction, createGame, getActingPlayerIndex, validateStateInvariants } from './engine';
import { CANONICAL_RULESET } from './ruleset';
import {
  POWER_NAMES,
  type AiDifficulty,
  type GameState,
  type PlayerConfig,
  type PowerName,
  type RulesetConfig,
} from './types';
import { PLAYER_COLORS } from './deck';
import type { DeckGenerationConfig, DeckGenerator } from './deckPairing';

export type SimulationOptions = {
  readonly games: number;
  readonly seedPrefix?: string;
  readonly playerCount?: number;
  readonly difficulties?: readonly AiDifficulty[];
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetConfig>;
  readonly deckConfig?: Partial<DeckGenerationConfig>;
  readonly deckGenerator?: DeckGenerator;
  readonly maxStepsPerGame?: number;
  readonly checkInvariants?: boolean;
};

export type PowerStats = {
  readonly power: PowerName;
  readonly uses: number;
  readonly fizzles: number;
  readonly fizzleRate: number;
  /** Win rate of players who triggered this power at least once in a game. */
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

export const runSingleGame = (
  seed: string,
  players: readonly PlayerConfig[],
  ruleset?: Partial<RulesetConfig>,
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
    const boardCount = Object.keys(state.board).length;
    if (boardCount > maxBoardCards) maxBoardCards = boardCount;
    steps++;
  }

  if (checkInvariants) {
    invariantErrors.push(...validateStateInvariants(state));
  }

  return { finalState: state, steps, maxBoardCards, invariantErrors };
};

export const runSimulation = (options: SimulationOptions): SimulationReport => {
  const playerCount = options.playerCount ?? 3;
  const diffs: readonly AiDifficulty[] =
    options.difficulties ?? Array.from({ length: playerCount }, () => 'medium');
  const seedPrefix = options.seedPrefix ?? 'playtest';
  const maxSteps = options.maxStepsPerGame ?? 3500;
  const checkInvariants = options.checkInvariants ?? true;

  const players: PlayerConfig[] = Array.from({ length: playerCount }, (_, i) => ({
    name: `AI ${i + 1}`,
    control: diffs[i % diffs.length]!,
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));

  const seatWins = Array.from({ length: playerCount }, () => 0);
  const powerUses = new Map<PowerName, number>(POWER_NAMES.map((p) => [p, 0]));
  const powerFizzles = new Map<PowerName, number>(POWER_NAMES.map((p) => [p, 0]));
  const powerWinnerGames = new Map<PowerName, number>(POWER_NAMES.map((p) => [p, 0]));
  const powerAnyGames = new Map<PowerName, number>(POWER_NAMES.map((p) => [p, 0]));

  let completed = 0;
  let timedOut = 0;
  let invariantFailures = 0;
  let totalTurns = 0;
  let minTurns = Infinity;
  let maxTurns = 0;
  let totalWinScore = 0;
  let totalSpread = 0;
  let totalMaxBoardCards = 0;
  let totalDeadEnds = 0;
  let totalVoids = 0;
  let suddenDeathGames = 0;
  let armageddonGames = 0;
  let drawGames = 0;
  let deadlockGames = 0;
  let totalReshuffles = 0;
  let endgameTriggeredGames = 0;
  let maxGreedChainObserved = 0;
  let greedChainsOver3 = 0;

  for (let g = 0; g < options.games; g++) {
    const seed = `${seedPrefix}-${g + 1}`;
    const { finalState, maxBoardCards, invariantErrors } = runSingleGame(
      seed,
      players,
      options.ruleset,
      options.targetPoints,
      maxSteps,
      checkInvariants,
      options.deckConfig,
      options.deckGenerator,
    );

    if (invariantErrors.length > 0) {
      invariantFailures++;
    }

    if (finalState.phase.kind !== 'game-over') {
      timedOut++;
      continue;
    }

    completed++;
    totalTurns += finalState.turn;
    totalMaxBoardCards += maxBoardCards;
    if (finalState.turn < minTurns) minTurns = finalState.turn;
    if (finalState.turn > maxTurns) maxTurns = finalState.turn;

    const scores = finalState.players.map((p) => p.score);
    const maxS = Math.max(...scores);
    const minS = Math.min(...scores);
    totalWinScore += maxS;
    totalSpread += maxS - minS;

    const winnerSet = new Set(finalState.phase.winnerIds);
    if (winnerSet.size === 0) {
      drawGames++;
    } else {
      for (const id of winnerSet) {
        seatWins[id] = (seatWins[id] ?? 0) + 1 / winnerSet.size;
      }
    }

    let hadSuddenDeath = false;
    let hadArmageddon = false;
    let hadDeadlock = false;
    const greedByTurn = new Map<number, number>();
    const usedByPlayer = new Map<
      string,
      { readonly playerId: number; readonly power: PowerName }
    >();

    for (const ev of finalState.events) {
      if (ev.kind === 'dead-end') totalDeadEnds++;
      if (ev.kind === 'void') totalVoids++;
      if (ev.kind === 'sudden-death') hadSuddenDeath = true;
      if (ev.kind === 'armageddon') hadArmageddon = true;
      if (ev.kind === 'deadlock-tie') hadDeadlock = true;
      if (ev.kind === 'reshuffle') totalReshuffles++;
      if (ev.kind === 'power' && ev.power) {
        powerUses.set(ev.power, (powerUses.get(ev.power) ?? 0) + 1);
        if (ev.fizzled) {
          powerFizzles.set(ev.power, (powerFizzles.get(ev.power) ?? 0) + 1);
        } else {
          if (ev.power === 'greed') {
            const count = (greedByTurn.get(ev.turn) ?? 0) + 1;
            greedByTurn.set(ev.turn, count);
            if (count > maxGreedChainObserved) maxGreedChainObserved = count;
          }
          usedByPlayer.set(`${ev.playerId}:${ev.power}`, {
            playerId: ev.playerId,
            power: ev.power,
          });
        }
      }
    }

    for (const count of greedByTurn.values()) {
      if (count > 3) greedChainsOver3++;
    }

    if (hadSuddenDeath) suddenDeathGames++;
    if (hadArmageddon) armageddonGames++;
    if (hadDeadlock) deadlockGames++;
    if (hadSuddenDeath || hadArmageddon || hadDeadlock || winnerSet.size === 0) {
      endgameTriggeredGames++;
    }

    for (const { playerId, power } of usedByPlayer.values()) {
      powerAnyGames.set(power, (powerAnyGames.get(power) ?? 0) + 1);
      if (winnerSet.has(playerId)) {
        powerWinnerGames.set(power, (powerWinnerGames.get(power) ?? 0) + 1);
      }
    }
  }

  const denom = Math.max(1, completed);
  const powerStats: PowerStats[] = POWER_NAMES.map((power) => {
    const uses = powerUses.get(power) ?? 0;
    const fizzles = powerFizzles.get(power) ?? 0;
    const playerGames = powerAnyGames.get(power) ?? 0;
    const winnerGames = powerWinnerGames.get(power) ?? 0;
    return {
      power,
      uses,
      fizzles,
      fizzleRate: uses > 0 ? fizzles / uses : 0,
      winnerUseRate: playerGames > 0 ? winnerGames / playerGames : 0,
      avgUsesPerGame: uses / denom,
    };
  }).toSorted((a, b) => b.winnerUseRate - a.winnerUseRate);

  return {
    rulesetId: options.ruleset?.id ?? CANONICAL_RULESET.id,
    gamesRequested: options.games,
    gamesCompleted: completed,
    gamesTimedOut: timedOut,
    invariantFailures,
    avgTurns: totalTurns / denom,
    minTurns: completed > 0 ? minTurns : 0,
    maxTurns,
    avgWinningScore: totalWinScore / denom,
    avgScoreSpread: totalSpread / denom,
    avgMaxBoardCards: totalMaxBoardCards / denom,
    seatWins,
    seatWinRates: seatWins.map((w) => w / denom),
    deadEndsPerGame: totalDeadEnds / denom,
    voidsPerGame: totalVoids / denom,
    suddenDeathGames,
    armageddonGames,
    drawGames,
    deadlockGames,
    reshufflesPerGame: totalReshuffles / denom,
    endgameTriggeredGames,
    maxGreedChainObserved,
    greedChainsOver3,
    powerStats,
  };
};
