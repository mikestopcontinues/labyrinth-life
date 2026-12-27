import {
  chooseAiAction,
  createAiRng,
  hasAlphaZeroWeights,
  initEngine,
  runSimulation,
} from '@lablife/engine';
import { createAiWorkerHandler } from './handler';
import type { AiWorkerRequest, AiWorkerResponse } from './protocol';

const ALPHAZERO_WEIGHTS_URL = '/models/alphazero-generalist-v11.laz';

let readyPromise: Promise<void> | null = null;

const ensureEngineReady = (): Promise<void> => {
  if (!readyPromise) {
    readyPromise = initEngine({ alphazeroWeightsUrl: ALPHAZERO_WEIGHTS_URL }).catch(
      (err: unknown) => {
        readyPromise = null;
        throw err;
      },
    );
  }
  return readyPromise;
};

const postWorkerResponse = (response: AiWorkerResponse): void => {
  self.postMessage(response);
};

const handler = createAiWorkerHandler({
  ensureEngineReady,
  hasWeights: hasAlphaZeroWeights,
  chooseAction: (state, difficulty, rngSeed) =>
    // Pass 0 for alphazeroSims so each calibrated AlphaZero tier uses its Rust mcts_config()
    chooseAiAction(state, difficulty, createAiRng(rngSeed), 0),
  runSimChunk: runSimulation,
  postMessage: postWorkerResponse,
});

self.addEventListener('message', (event: MessageEvent<AiWorkerRequest>) => {
  void handler.handleMessage(event.data);
});
