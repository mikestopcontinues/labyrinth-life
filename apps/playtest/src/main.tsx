import { initEngine } from '@labyrinth-life/engine';
import '@labyrinth-life/ui/tokens.css';
import { render } from '@solidjs/web';
import { App } from './App';
import { Router } from './router';
import './tokens.css';
import { getAiWorkerClient } from './worker/aiWorkerClient';

// Main thread initializes the lightweight rules/graph WASM core only;
// the dedicated AI Web Worker loads the 8.1 MB AlphaZero weights off-thread.
void initEngine().then(() => {
  render(
    () => <Router>{(routeProps) => <App>{routeProps.children}</App>}</Router>,
    document.getElementById('root')!,
  );
  getAiWorkerClient().warmUp();
});
