import {
  CANONICAL_RULESET,
  chooseAiAction,
  createAiRng,
  createGame,
  getLegalActions,
  initEngine,
  PLAYER_COLORS,
  RULESET_PRESETS,
  runSimulation,
} from '@lablife/engine';
import { beforeAll, describe, expect, it } from 'vitest';
import { createAiWorkerClient, isAbortError, type WorkerLike } from './aiWorkerClient';
import { createAiWorkerHandler } from './handler';
import {
  mergeSimulationReports,
  type AiWorkerRequest,
  type AiWorkerResponse,
  type BalanceProgress,
} from './protocol';

beforeAll(async () => {
  await initEngine();
});

const createInProcessWorker = () => {
  const messageListeners: ((event: MessageEvent<AiWorkerResponse>) => void)[] = [];
  let terminated = false;

  const handler = createAiWorkerHandler({
    ensureEngineReady: () => initEngine(),
    hasWeights: () => false,
    chooseAction: (state, difficulty, rngSeed) =>
      chooseAiAction(state, difficulty, createAiRng(rngSeed), 0),
    runSimChunk: runSimulation,
    postMessage: (response) => {
      if (terminated) return;
      const evt = { data: response } as MessageEvent<AiWorkerResponse>;
      for (const listener of messageListeners) {
        listener(evt);
      }
    },
  });

  const worker: WorkerLike = {
    postMessage: (req: AiWorkerRequest) => {
      if (terminated) return;
      void handler.handleMessage(req);
    },
    terminate: () => {
      terminated = true;
    },
    addEventListener: (type, listener) => {
      if (type === 'message') {
        messageListeners.push(listener as (event: MessageEvent<AiWorkerResponse>) => void);
      }
    },
  };

  return { worker, isTerminated: () => terminated };
};

describe('playtest AI worker', () => {
  it('merges chunked SimulationReports with exact parity against unchunked stats', () => {
    const chunk1 = runSimulation({
      games: 2,
      playerCount: 2,
      difficulties: ['easy', 'easy'],
      ruleset: CANONICAL_RULESET,
      seedPrefix: 'merge-parity-c0',
    });
    const chunk2 = runSimulation({
      games: 2,
      playerCount: 2,
      difficulties: ['easy', 'easy'],
      ruleset: CANONICAL_RULESET,
      seedPrefix: 'merge-parity-c2',
    });

    const merged = mergeSimulationReports([chunk1, chunk2]);
    expect(merged.rulesetId).toBe(CANONICAL_RULESET.id);
    expect(merged.gamesRequested).toBe(4);
    expect(merged.gamesCompleted).toBe(chunk1.gamesCompleted + chunk2.gamesCompleted);
    expect(merged.minTurns).toBe(Math.min(chunk1.minTurns, chunk2.minTurns));
    expect(merged.maxTurns).toBe(Math.max(chunk1.maxTurns, chunk2.maxTurns));
    expect(merged.deadEndsPerGame).toBeCloseTo(
      (chunk1.deadEndsPerGame + chunk2.deadEndsPerGame) / 2,
      10,
    );
    expect(merged.seatWinRates.reduce((a, b) => a + b, 0)).toBeCloseTo(
      merged.gamesCompleted > 0
        ? (merged.gamesCompleted - merged.drawGames) / merged.gamesCompleted
        : 0,
      6,
    );
  });

  it('executes chooseAiAction asynchronously and returns a legal GameAction', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const state = createGame({
      seed: 'worker-turn-1',
      players: [
        { name: 'AI 1', control: 'medium', color: PLAYER_COLORS[0]! },
        { name: 'AI 2', control: 'medium', color: PLAYER_COLORS[1]! },
      ],
      ruleset: RULESET_PRESETS[0],
    });

    const res = await client.chooseAiAction({
      state,
      difficulty: 'medium',
      rngSeed: 'worker-turn-1:0',
    });
    const legal = getLegalActions(state);
    expect(legal).toContainEqual(res.action);
    expect(res.elapsedMs).toBeGreaterThanOrEqual(0);
    client.dispose();
  });

  it('streams Balance Lab progress across A & B rulesets and returns both reports', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const progressTicks: BalanceProgress[] = [];
    const kit1 = RULESET_PRESETS[0]!;
    const kit2 = RULESET_PRESETS[1]!;

    const result = await client.runBalanceBatch(
      {
        games: 4,
        playerCount: 2,
        difficulty: 'easy',
        rulesetA: kit1,
        rulesetB: kit2,
        seedPrefix: 'worker-lab-test',
      },
      (p) => progressTicks.push(p),
    );

    expect(result.reportA.gamesRequested).toBe(4);
    expect(result.reportB?.gamesRequested).toBe(4);
    expect(progressTicks).toEqual([
      { phase: 'A', completed: 2, total: 4, rulesetId: kit1.id },
      { phase: 'A', completed: 4, total: 4, rulesetId: kit1.id },
      { phase: 'B', completed: 2, total: 4, rulesetId: kit2.id },
      { phase: 'B', completed: 4, total: 4, rulesetId: kit2.id },
    ]);
    client.dispose();
  });

  it('cancels an in-flight Balance Lab batch via AbortSignal', async () => {
    const client = createAiWorkerClient(() => createInProcessWorker().worker);
    const controller = new AbortController();
    const seen: BalanceProgress[] = [];

    const promise = client.runBalanceBatch(
      {
        games: 6,
        playerCount: 2,
        difficulty: 'easy',
        rulesetA: RULESET_PRESETS[0]!,
        rulesetB: RULESET_PRESETS[1]!,
        seedPrefix: 'worker-cancel-test',
      },
      (p) => {
        seen.push(p);
        controller.abort();
      },
      controller.signal,
    );

    await expect(promise).rejects.toSatisfy((err: unknown) => isAbortError(err));
    expect(seen.length).toBe(1);
    client.dispose();
  });

  it('terminates the worker immediately when an AlphaZero turn is aborted mid-flight', async () => {
    let terminatedCount = 0;
    let posted = 0;
    const client = createAiWorkerClient(() => ({
      postMessage: () => {
        posted += 1;
      },
      terminate: () => {
        terminatedCount += 1;
      },
      addEventListener: () => {},
    }));

    const state = createGame({
      seed: 'worker-az-cancel',
      players: [
        { name: 'AZ 1', control: 'az-expert', color: PLAYER_COLORS[0]! },
        { name: 'AZ 2', control: 'az-expert', color: PLAYER_COLORS[1]! },
      ],
      ruleset: RULESET_PRESETS[0],
    });

    const controller = new AbortController();
    const promise = client.chooseAiAction(
      { state, difficulty: 'az-expert', rngSeed: 'az-abort' },
      controller.signal,
    );
    expect(posted).toBe(1);

    controller.abort();
    await expect(promise).rejects.toSatisfy((err: unknown) => isAbortError(err));
    expect(terminatedCount).toBe(1);
  });

  it('ignores late cancel-batch messages for already-completed request IDs without leaking state', async () => {
    const responses: AiWorkerResponse[] = [];
    const handler = createAiWorkerHandler({
      ensureEngineReady: () => initEngine(),
      hasWeights: () => false,
      chooseAction: (state, difficulty, rngSeed) =>
        chooseAiAction(state, difficulty, createAiRng(rngSeed), 0),
      runSimChunk: runSimulation,
      postMessage: (response) => {
        responses.push(response);
      },
    });

    const state = createGame({
      seed: 'worker-late-cancel',
      players: [
        { name: 'AI 1', control: 'easy', color: PLAYER_COLORS[0]! },
        { name: 'AI 2', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: RULESET_PRESETS[0],
    });

    await handler.handleMessage({
      type: 'choose-ai-action',
      requestId: 42,
      state,
      difficulty: 'easy',
      rngSeed: 'late-1',
    });
    expect(responses[0]?.type).toBe('ai-action-result');

    // Late cancel for finished requestId 42 must NOT linger in cancelledIds
    await handler.handleMessage({ type: 'cancel-batch', requestId: 42 });

    // Reusing requestId 42 later must succeed rather than being falsely cancelled
    await handler.handleMessage({
      type: 'choose-ai-action',
      requestId: 42,
      state,
      difficulty: 'easy',
      rngSeed: 'late-2',
    });
    expect(responses[1]?.type).toBe('ai-action-result');
  });
});
