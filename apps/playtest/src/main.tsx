import { initEngine } from '@labyrinth-life/engine';
import '@labyrinth-life/ui/tokens.css';
import './tokens.css';
import { render } from '@solidjs/web';
import { Router } from './router';
import { getAiWorkerClient } from './worker/aiWorkerClient';

// Main thread initializes the lightweight rules/graph WASM core only;
// the dedicated AI Web Worker loads the AlphaZero v10 weights off-thread.
void initEngine().then(() => {
  render(() => <Router />, document.getElementById('root')!);
  getAiWorkerClient().warmUp();
});
