import type { RulesetSpec } from '@lablife/contract';
import {
  POWER_NAMES,
  type AiDifficulty,
  type GameAction,
  type PowerStats,
  type SimulationReport,
} from '@lablife/engine';

export type AiWorkerRequest =
  | {
      readonly type: 'warm-up';
      readonly requestId: number;
    }
  | {
      readonly type: 'choose-ai-action';
      readonly requestId: number;
      readonly replayJson: string;
      readonly difficulty: AiDifficulty;
      readonly rngSeed: string;
    }
  | {
      readonly type: 'run-balance-batch';
      readonly requestId: number;
      readonly games: number;
      readonly playerCount: number;
      readonly difficulty: AiDifficulty;
      readonly rulesetA: RulesetSpec;
      readonly rulesetB: RulesetSpec | null;
      readonly seedPrefix: string;
    }
  | {
      readonly type: 'cancel-batch';
      readonly requestId: number;
    };

export type BalanceProgress = {
  readonly phase: 'A' | 'B';
  readonly completed: number;
  readonly total: number;
  readonly rulesetId: string;
};

export type AiWorkerResponse =
  | {
      readonly type: 'warm-up-ready';
      readonly requestId: number;
      readonly hasAlphaZeroWeights: boolean;
      readonly weightLoadError?: string | null;
    }
  | {
      readonly type: 'ai-action-result';
      readonly requestId: number;
      readonly action: GameAction;
      readonly elapsedMs: number;
      readonly hasAlphaZeroWeights: boolean;
      readonly weightLoadError?: string | null;
    }
  | {
      readonly type: 'balance-progress';
      readonly requestId: number;
      readonly progress: BalanceProgress;
    }
  | {
      readonly type: 'balance-result';
      readonly requestId: number;
      readonly reportA: SimulationReport;
      readonly reportB: SimulationReport | null;
      readonly elapsedMs: number;
    }
  | {
      readonly type: 'cancelled';
      readonly requestId: number;
    }
  | {
      readonly type: 'error';
      readonly requestId: number;
      readonly message: string;
    };

export const isAlphaZeroDifficulty = (difficulty: AiDifficulty): boolean =>
  difficulty.startsWith('az-');

/**
 * Combines chunked `SimulationReport`s from the same ruleset into one exact aggregate report.
 */
export const mergeSimulationReports = (
  reports: readonly SimulationReport[],
  fallbackRulesetId = '',
  fallbackPlayerCount = 0,
): SimulationReport => {
  const first = reports[0];
  if (!first) {
    return {
      rulesetId: fallbackRulesetId,
      gamesRequested: 0,
      gamesCompleted: 0,
      gamesTimedOut: 0,
      invariantFailures: 0,
      avgTurns: 0,
      minTurns: 0,
      maxTurns: 0,
      avgWinningScore: 0,
      avgScoreSpread: 0,
      avgMaxBoardCards: 0,
      seatWins: Array.from({ length: fallbackPlayerCount }, () => 0),
      seatWinRates: Array.from({ length: fallbackPlayerCount }, () => 0),
      deadEndsPerGame: 0,
      voidsPerGame: 0,
      suddenDeathGames: 0,
      armageddonGames: 0,
      drawGames: 0,
      deadlockGames: 0,
      reshufflesPerGame: 0,
      endgameTriggeredGames: 0,
      maxGreedChainObserved: 0,
      greedChainsOver3: 0,
      powerStats: POWER_NAMES.map((power) => ({
        power,
        uses: 0,
        fizzles: 0,
        fizzleRate: 0,
        winnerUseRate: 0,
        avgUsesPerGame: 0,
      })),
    };
  }

  if (reports.length === 1) {
    return first;
  }

  let gamesRequested = 0;
  let gamesCompleted = 0;
  let gamesTimedOut = 0;
  let invariantFailures = 0;
  let turnsWeightedSum = 0;
  let minTurns = Infinity;
  let maxTurns = 0;
  let winningScoreWeightedSum = 0;
  let scoreSpreadWeightedSum = 0;
  let maxBoardWeightedSum = 0;
  let deadEndsWeightedSum = 0;
  let voidsWeightedSum = 0;
  let reshufflesWeightedSum = 0;
  let suddenDeathGames = 0;
  let armageddonGames = 0;
  let drawGames = 0;
  let deadlockGames = 0;
  let maxGreedChainObserved = 0;
  let greedChainsOver3 = 0;

  const seatCount = first.seatWins.length;
  const seatWins = Array.from({ length: seatCount }, () => 0);

  const powerUses = new Map<string, number>();
  const powerFizzles = new Map<string, number>();
  const powerWinnerUseWeighted = new Map<string, number>();
  for (const p of POWER_NAMES) {
    powerUses.set(p, 0);
    powerFizzles.set(p, 0);
    powerWinnerUseWeighted.set(p, 0);
  }

  for (const r of reports) {
    gamesRequested += r.gamesRequested;
    gamesCompleted += r.gamesCompleted;
    gamesTimedOut += r.gamesTimedOut;
    invariantFailures += r.invariantFailures;

    if (r.gamesCompleted > 0) {
      turnsWeightedSum += r.avgTurns * r.gamesCompleted;
      if (r.minTurns < minTurns) minTurns = r.minTurns;
      if (r.maxTurns > maxTurns) maxTurns = r.maxTurns;
      winningScoreWeightedSum += r.avgWinningScore * r.gamesCompleted;
      scoreSpreadWeightedSum += r.avgScoreSpread * r.gamesCompleted;
    }

    maxBoardWeightedSum += r.avgMaxBoardCards * r.gamesRequested;
    deadEndsWeightedSum += r.deadEndsPerGame * r.gamesRequested;
    voidsWeightedSum += r.voidsPerGame * r.gamesRequested;
    reshufflesWeightedSum += r.reshufflesPerGame * r.gamesRequested;

    suddenDeathGames += r.suddenDeathGames;
    armageddonGames += r.armageddonGames;
    drawGames += r.drawGames;
    deadlockGames += r.deadlockGames;
    if (r.maxGreedChainObserved > maxGreedChainObserved) {
      maxGreedChainObserved = r.maxGreedChainObserved;
    }
    greedChainsOver3 += r.greedChainsOver3;

    for (let s = 0; s < seatCount; s++) {
      seatWins[s] = (seatWins[s] ?? 0) + (r.seatWins[s] ?? 0);
    }

    for (const ps of r.powerStats) {
      powerUses.set(ps.power, (powerUses.get(ps.power) ?? 0) + ps.uses);
      powerFizzles.set(ps.power, (powerFizzles.get(ps.power) ?? 0) + ps.fizzles);
      powerWinnerUseWeighted.set(
        ps.power,
        (powerWinnerUseWeighted.get(ps.power) ?? 0) + ps.winnerUseRate * ps.uses,
      );
    }
  }

  const denomC = Math.max(1, gamesCompleted);
  const denomG = Math.max(1, gamesRequested);

  const powerStats: PowerStats[] = POWER_NAMES.map((power) => {
    const uses = powerUses.get(power) ?? 0;
    const fizzles = powerFizzles.get(power) ?? 0;
    const total = uses + fizzles;
    return {
      power,
      uses,
      fizzles,
      fizzleRate: total > 0 ? fizzles / total : 0,
      winnerUseRate: uses > 0 ? (powerWinnerUseWeighted.get(power) ?? 0) / uses : 0,
      avgUsesPerGame: uses / denomG,
    };
  });

  return {
    rulesetId: first.rulesetId,
    gamesRequested,
    gamesCompleted,
    gamesTimedOut,
    invariantFailures,
    avgTurns: gamesCompleted > 0 ? turnsWeightedSum / denomC : 0,
    minTurns: gamesCompleted > 0 && Number.isFinite(minTurns) ? minTurns : 0,
    maxTurns: gamesCompleted > 0 ? maxTurns : 0,
    avgWinningScore: gamesCompleted > 0 ? winningScoreWeightedSum / denomC : 0,
    avgScoreSpread: gamesCompleted > 0 ? scoreSpreadWeightedSum / denomC : 0,
    avgMaxBoardCards: gamesRequested > 0 ? maxBoardWeightedSum / denomG : 0,
    seatWins,
    seatWinRates: seatWins.map((w) => (gamesCompleted > 0 ? w / denomC : 0)),
    deadEndsPerGame: gamesRequested > 0 ? deadEndsWeightedSum / denomG : 0,
    voidsPerGame: gamesRequested > 0 ? voidsWeightedSum / denomG : 0,
    suddenDeathGames,
    armageddonGames,
    drawGames,
    deadlockGames,
    reshufflesPerGame: gamesRequested > 0 ? reshufflesWeightedSum / denomG : 0,
    endgameTriggeredGames: suddenDeathGames + armageddonGames + drawGames + deadlockGames,
    maxGreedChainObserved,
    greedChainsOver3,
    powerStats,
  };
};
