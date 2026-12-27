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

let wasmReadyPromise: Promise<void> | null = null;
let weightsReadyPromise: Promise<void> | null = null;

const ensureEngineReady = (needAlphaZeroWeights = true): Promise<void> => {
  if (!wasmReadyPromise) {
    wasmReadyPromise = initEngine().catch((err: unknown) => {
      wasmReadyPromise = null;
      throw err;
    });
  }
  if (!needAlphaZeroWeights) {
    return wasmReadyPromise;
  }
  if (!weightsReadyPromise) {
    weightsReadyPromise = wasmReadyPromise
      .then(() => initEngine({ alphazeroWeightsUrl: ALPHAZERO_WEIGHTS_URL }))
      .catch((err: unknown) => {
        weightsReadyPromise = null;
        throw err;
      });
  }
  return weightsReadyPromise;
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
