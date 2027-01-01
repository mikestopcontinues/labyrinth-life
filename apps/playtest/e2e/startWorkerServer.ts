import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  repoRoot,
  runWrangler,
  stopChildProcess,
  waitForHealth,
  workerConfig,
  wranglerBin,
} from '../../../scripts/worker-local/helpers';
import {
  MP_MODEL_R2_KEY,
  resolveOrCreateLocalMpLlnnFile,
  resolveOrCreateLocalSoloLlnnFile,
  SOLO_MODEL_R2_KEY,
} from '../../../scripts/worker-local/llnnFixture';

const port = Number(process.env.PLAYTEST_E2E_PORT || 4173);
const baseUrl = `http://127.0.0.1:${String(port)}`;
const pnpmBin = process.platform === 'win32' ? 'pnpm.cmd' : 'pnpm';

function ensureBuildArtifacts(): void {
  const distIndex = path.join(repoRoot, 'apps/playtest/dist/index.html');
  const workerWasm = path.join(repoRoot, 'crates/lablife-worker/pkg/lablife_worker_bg.wasm');

  if (!fs.existsSync(distIndex)) {
    execFileSync(pnpmBin, ['playtest:build'], { cwd: repoRoot, stdio: 'inherit' });
  }
  if (!fs.existsSync(workerWasm)) {
    execFileSync(pnpmBin, ['worker:wasm:build'], { cwd: repoRoot, stdio: 'inherit' });
  }
}

async function main(): Promise<void> {
  ensureBuildArtifacts();

  const persistDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-playtest-e2e-'));
  let devProc: ChildProcess | null = null;
  let cleanedUp = false;
  const logs: string[] = [];

  const cleanup = async (exitCode: number | null = null): Promise<void> => {
    if (cleanedUp) return;
    cleanedUp = true;
    if (devProc) {
      await stopChildProcess(devProc, 2_000);
      devProc = null;
    }
    fs.rmSync(persistDir, { recursive: true, force: true });
    if (exitCode !== null) {
      process.exit(exitCode);
    }
  };

  process.on('SIGINT', () => {
    void cleanup(0);
  });
  process.on('SIGTERM', () => {
    void cleanup(0);
  });

  try {
    // 1. Apply local D1 SQLite migrations
    runWrangler([
      'd1',
      'migrations',
      'apply',
      'DB',
      '--local',
      '--persist-to',
      persistDir,
      '--config',
      workerConfig,
    ]);

    // 2. Seed local R2 with MP v13 + Solo v7b LLNN weights (real checkpoints if present, else synthetic)
    const mpModelFile = resolveOrCreateLocalMpLlnnFile(persistDir);
    runWrangler([
      'r2',
      'object',
      'put',
      MP_MODEL_R2_KEY,
      '--local',
      '--persist-to',
      persistDir,
      '--file',
      mpModelFile,
      '--content-type',
      'application/octet-stream',
      '--config',
      workerConfig,
    ]);

    const soloModelFile = resolveOrCreateLocalSoloLlnnFile(persistDir);
    runWrangler([
      'r2',
      'object',
      'put',
      SOLO_MODEL_R2_KEY,
      '--local',
      '--persist-to',
      persistDir,
      '--file',
      soloModelFile,
      '--content-type',
      'application/octet-stream',
      '--config',
      workerConfig,
    ]);

    // 3. Boot real local Cloudflare workerd serving Playtest Static Assets + D1 + R2 + DO
    devProc = spawn(
      wranglerBin,
      [
        'dev',
        '--local',
        '--ip',
        '127.0.0.1',
        '--port',
        String(port),
        '--persist-to',
        persistDir,
        '--config',
        workerConfig,
        '--show-interactive-dev-session=false',
      ],
      {
        cwd: repoRoot,
        env: { ...process.env, WRANGLER_HIDE_BANNER: 'true', WRANGLER_SEND_METRICS: 'false' },
        stdio: ['ignore', 'pipe', 'pipe'],
      },
    );
    devProc.stdout?.on('data', (chunk: Buffer) => logs.push(chunk.toString('utf8')));
    devProc.stderr?.on('data', (chunk: Buffer) => logs.push(chunk.toString('utf8')));

    await waitForHealth(baseUrl, devProc, logs);
    console.log(`playtest e2e workerd ready at ${baseUrl}`);

    await new Promise<void>((resolve) => {
      devProc?.once('exit', () => resolve());
    });
  } catch (err: unknown) {
    console.error(err);
    await cleanup(1);
    return;
  }

  await cleanup(0);
}

void main();
