import { GameSessionClient, hasAlphaZeroWeights, initEngine, runSimulation } from '@lablife/engine';
import { createAiWorkerHandler } from './handler';
import type { AiWorkerRequest, AiWorkerResponse } from './protocol';
import { createEngineReadiness } from './readiness';

const ALPHAZERO_WEIGHTS_URL = '/models/alphazero-generalist-v11.laz';

const ensureEngineReady = createEngineReadiness({
  initWasm: () => initEngine(),
  initAlphaZeroWeights: () => initEngine({ alphazeroWeightsUrl: ALPHAZERO_WEIGHTS_URL }),
  hasAlphaZeroWeights,
});

const postWorkerResponse = (response: AiWorkerResponse): void => {
  self.postMessage(response);
};

const handler = createAiWorkerHandler({
  ensureEngineReady,
  hasWeights: hasAlphaZeroWeights,
  chooseAction: (replayJson, difficulty, rngSeed) => {
    const session = GameSessionClient.fromReplay(replayJson);
    try {
      // Pass 0 for alphazeroSims so each calibrated AlphaZero tier uses its Rust mcts_config()
      return session.chooseAiAction(difficulty, rngSeed, 0);
    } finally {
      session.dispose();
    }
  },
  runSimChunk: runSimulation,
  postMessage: postWorkerResponse,
});

self.addEventListener('message', (event: MessageEvent<AiWorkerRequest>) => {
  void handler.handleMessage(event.data);
});
