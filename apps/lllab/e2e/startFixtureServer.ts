import { spawn } from 'node:child_process';
import path from 'node:path';
import { buildE2eFixture, E2E_APP_DIR, E2E_DATA_DIR } from './fixtureBuilder';

const dataDir = buildE2eFixture(E2E_DATA_DIR);
const viteBin = path.join(E2E_APP_DIR, 'node_modules', '.bin', 'vite');

const child = spawn(viteBin, ['--port', '4175', '--strictPort', '--bypass-lock'], {
  cwd: E2E_APP_DIR,
  stdio: 'inherit',
  env: {
    ...process.env,
    LLLAB_DATA_DIR: dataDir,
  },
});

const forwardSignal = (sig: NodeJS.Signals) => {
  if (!child.killed) child.kill(sig);
};
process.on('SIGINT', () => forwardSignal('SIGINT'));
process.on('SIGTERM', () => forwardSignal('SIGTERM'));

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 0);
});
