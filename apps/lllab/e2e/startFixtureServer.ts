import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { buildE2eFixture, E2E_APP_DIR, E2E_DATA_DIR } from './fixtureBuilder';

const dataDir = buildE2eFixture(E2E_DATA_DIR);
const repoRoot = path.resolve(E2E_APP_DIR, '../..');
const staticDir = path.join(E2E_APP_DIR, 'dist');
const labdBin = path.join(repoRoot, 'target', 'release', 'lablife-labd');

if (!existsSync(path.join(staticDir, 'index.html'))) {
  const buildRes = spawnSync('pnpm', ['--filter', '@lablife/lllab', 'build'], {
    cwd: repoRoot,
    stdio: 'inherit',
  });
  if (buildRes.status !== 0) {
    process.exit(buildRes.status ?? 1);
  }
}

if (!existsSync(labdBin)) {
  const cargoRes = spawnSync('cargo', ['build', '--release', '--bin', 'lablife-labd'], {
    cwd: repoRoot,
    stdio: 'inherit',
  });
  if (cargoRes.status !== 0) {
    process.exit(cargoRes.status ?? 1);
  }
}

const child = spawn(
  labdBin,
  ['serve', '--port', '4184', '--data-dir', dataDir, '--static-dir', staticDir],
  {
    cwd: repoRoot,
    stdio: 'inherit',
    env: {
      ...process.env,
      LABLIFE_DATA_DIR: dataDir,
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
