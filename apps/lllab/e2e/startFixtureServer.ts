import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { buildE2eFixture, E2E_APP_DIR, E2E_DATA_DIR } from './fixtureBuilder';

const dataDir = buildE2eFixture(E2E_DATA_DIR);
const repoRoot = path.resolve(E2E_APP_DIR, '../..');
const staticDir = path.join(E2E_APP_DIR, 'dist');
const labdBin =
  process.env.LABD_BIN?.trim() || path.join(repoRoot, 'target', 'release', 'lablife-labd');
const port = String(Number(process.env.LLLAB_E2E_PORT || 4184));

function assertSyncStepOk(label: string, res: ReturnType<typeof spawnSync>): void {
  if (res.error) {
    console.error(`[e2e] ${label} failed to spawn: ${res.error.message}`);
    process.exit(1);
  }
  if (res.signal) {
    console.error(`[e2e] ${label} terminated by signal ${res.signal}`);
    process.exit(1);
  }
  if (res.status !== 0) {
    console.error(`[e2e] ${label} exited with status ${String(res.status ?? 1)}`);
    process.exit(res.status ?? 1);
  }
}

if (!existsSync(path.join(staticDir, 'index.html'))) {
  const localViteBin = path.join(E2E_APP_DIR, 'node_modules', '.bin', 'vite');
  const buildRes = existsSync(localViteBin)
    ? spawnSync(localViteBin, ['build'], {
        cwd: E2E_APP_DIR,
        stdio: 'inherit',
      })
    : spawnSync('pnpm', ['--filter', '@lablife/lllab', 'build'], {
        cwd: repoRoot,
        stdio: 'inherit',
      });
  assertSyncStepOk('lllab static build', buildRes);
}

if (!existsSync(labdBin)) {
  const cargoRes = spawnSync('cargo', ['build', '--release', '--bin', 'lablife-labd'], {
    cwd: repoRoot,
    stdio: 'inherit',
  });
  assertSyncStepOk('cargo build lablife-labd', cargoRes);
}

const child = spawn(
  labdBin,
  ['serve', '--port', port, '--data-dir', dataDir, '--static-dir', staticDir],
  {
    cwd: repoRoot,
    stdio: 'inherit',
    env: {
      ...process.env,
      LABLIFE_DATA_DIR: dataDir,
      LABLIFE_SOLO_COSMO_HOST: 'off',
      LABLIFE_AUTO_SOLO_SYNC: '0',
    },
  },
);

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
