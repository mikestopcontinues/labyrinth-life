import type { RulesetSpec } from '@lablife/contract';
import type {
  AiDifficulty,
  GameAction,
  SimulationOptions,
  SimulationReport,
} from '@lablife/engine';
import {
  isAlphaZeroDifficulty,
  mergeSimulationReports,
  type AiWorkerRequest,
  type AiWorkerResponse,
} from './protocol';

export type AiWorkerHandlerDeps = {
  readonly ensureEngineReady: (needAlphaZeroWeights?: boolean) => Promise<void>;
  readonly hasWeights: () => boolean;
  readonly getWeightLoadError?: () => string | null;
  readonly chooseAction: (
    replayJson: string,
    difficulty: AiDifficulty,
    rngSeed: string,
  ) => GameAction;
  readonly runSimChunk: (options: SimulationOptions) => SimulationReport;
  readonly postMessage: (response: AiWorkerResponse) => void;
  readonly yieldToEventLoop?: () => Promise<void>;
  readonly now?: () => number;
};

const defaultYield = (): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, 0);
  });

export const createAiWorkerHandler = (deps: AiWorkerHandlerDeps) => {
  const activeRequestIds = new Set<number>();
  const cancelledIds = new Set<number>();
  const yieldStep = deps.yieldToEventLoop ?? defaultYield;
  const now = deps.now ?? (() => performance.now());

  const runChunkedRuleset = async (params: {
    readonly requestId: number;
    readonly phase: 'A' | 'B';
    readonly games: number;
    readonly playerCount: number;
    readonly difficulty: AiDifficulty;
    readonly ruleset: RulesetSpec;
    readonly seedPrefix: string;
  }): Promise<SimulationReport | null> => {
    const rulesetLabel = `v13-${params.ruleset.board}-${params.ruleset.command}`;
    const diffs: AiDifficulty[] = Array.from(
      { length: params.playerCount },
      () => params.difficulty,
    );
    const chunkSize = isAlphaZeroDifficulty(params.difficulty) ? 1 : 2;
    const chunks: SimulationReport[] = [];

    const runStep = async (completed: number): Promise<SimulationReport | null> => {
      if (completed >= params.games) {
        return mergeSimulationReports(chunks, rulesetLabel, params.playerCount);
      }
      if (cancelledIds.has(params.requestId)) {
        return null;
      }
      const nextCount = Math.min(chunkSize, params.games - completed);
      const chunkReport = deps.runSimChunk({
        games: nextCount,
        playerCount: params.playerCount,
        difficulties: diffs,
        ruleset: params.ruleset,
        seedPrefix: `${params.seedPrefix}-c${completed}`,
        checkInvariants: false,
      });
      chunks.push(chunkReport);
      const nextCompleted = completed + nextCount;

      if (cancelledIds.has(params.requestId)) {
        return null;
      }

      deps.postMessage({
        type: 'balance-progress',
        requestId: params.requestId,
        progress: {
          phase: params.phase,
          completed: nextCompleted,
          total: params.games,
          rulesetId: rulesetLabel,
        },
      });

      if (nextCompleted < params.games) {
        await yieldStep();
      }
      return runStep(nextCompleted);
    };

    return runStep(0);
  };

  const handleMessage = async (req: AiWorkerRequest): Promise<void> => {
    if (req.type === 'cancel-batch') {
      if (activeRequestIds.has(req.requestId)) {
        cancelledIds.add(req.requestId);
      }
      return;
    }

    activeRequestIds.add(req.requestId);
    try {
      const needAlphaZeroWeights = req.type === 'warm-up' || isAlphaZeroDifficulty(req.difficulty);
      await deps.ensureEngineReady(needAlphaZeroWeights);

      if (req.type === 'warm-up') {
        deps.postMessage({
          type: 'warm-up-ready',
          requestId: req.requestId,
          hasAlphaZeroWeights: deps.hasWeights(),
          weightLoadError: deps.getWeightLoadError?.() ?? null,
        });
        return;
      }

      if (req.type === 'choose-ai-action') {
        if (cancelledIds.delete(req.requestId)) {
          deps.postMessage({ type: 'cancelled', requestId: req.requestId });
          return;
        }
        const t0 = now();
        const action = deps.chooseAction(req.replayJson, req.difficulty, req.rngSeed);
        const elapsedMs = now() - t0;
        deps.postMessage({
          type: 'ai-action-result',
          requestId: req.requestId,
          action,
          elapsedMs,
          hasAlphaZeroWeights: deps.hasWeights(),
          weightLoadError: deps.getWeightLoadError?.() ?? null,
        });
        return;
      }

      if (req.type === 'run-balance-batch') {
        const t0 = now();
        const reportA = await runChunkedRuleset({
          requestId: req.requestId,
          phase: 'A',
          games: req.games,
          playerCount: req.playerCount,
          difficulty: req.difficulty,
          ruleset: req.rulesetA,
          seedPrefix: req.seedPrefix,
        });
        if (!reportA) {
          deps.postMessage({ type: 'cancelled', requestId: req.requestId });
          return;
        }

        let reportB: SimulationReport | null = null;
        if (req.rulesetB && JSON.stringify(req.rulesetB) !== JSON.stringify(req.rulesetA)) {
          reportB = await runChunkedRuleset({
            requestId: req.requestId,
            phase: 'B',
            games: req.games,
            playerCount: req.playerCount,
            difficulty: req.difficulty,
            ruleset: req.rulesetB,
            seedPrefix: req.seedPrefix,
          });
          if (!reportB) {
            deps.postMessage({ type: 'cancelled', requestId: req.requestId });
            return;
          }
        }

        deps.postMessage({
          type: 'balance-result',
          requestId: req.requestId,
          reportA,
          reportB,
          elapsedMs: now() - t0,
        });
        return;
      }

      req satisfies never;
    } catch (err: unknown) {
      deps.postMessage({
        type: 'error',
        requestId: req.requestId,
        message: err instanceof Error ? err.message : String(err),
      });
    } finally {
      activeRequestIds.delete(req.requestId);
      cancelledIds.delete(req.requestId);
    }
  };

  return { handleMessage };
};
