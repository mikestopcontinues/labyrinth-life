import assert from 'node:assert/strict';
import { spawn, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { runCoreApiChecks } from './worker-local/apiChecks';
import {
  getFreePort,
  readContractRulesetSchemaVersion,
  repoRoot,
  runWrangler,
  stopChildProcess,
  waitForHealth,
  workerConfig,
  wranglerBin,
} from './worker-local/helpers';
import { runRoomCoreChecks } from './worker-local/roomChecks';
import { runRoomRaceAndNegativeChecks } from './worker-local/roomRaceAndNegativeChecks';

async function main() {
  const expectedSchemaVersion = readContractRulesetSchemaVersion();
  const distIndex = path.join(repoRoot, 'apps/playtest/dist/index.html');
  const workerWasm = path.join(repoRoot, 'crates/lablife-worker/pkg/lablife_worker_bg.wasm');
  assert.ok(
    fs.existsSync(distIndex),
    'Missing apps/playtest/dist/index.html; run `pnpm worker:build` first.',
  );
  assert.ok(
    fs.existsSync(workerWasm),
    'Missing crates/lablife-worker/pkg/lablife_worker_bg.wasm; run `pnpm worker:build` first.',
  );

  const persistDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-worker-local-'));
  const fixtureFile = path.join(persistDir, 'model-fixture.bin');
  const fixtureBytes = Buffer.from('LAZ4-LOCAL-R2-FIXTURE-BYTES');
  fs.writeFileSync(fixtureFile, fixtureBytes);

  let devProc: ChildProcess | null = null;
  const logs: string[] = [];

  try {
    // 1. Apply D1 SQLite migrations locally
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

    // 2. Seed local R2 bucket with mp.alphazero.active (mutable alias) and mp.alphazero.v12 (version-pinned immutable)
    runWrangler([
      'r2',
      'object',
      'put',
      'lablife-models/apps/playtest/public/models/alphazero-generalist-v11.laz',
      '--local',
      '--persist-to',
      persistDir,
      '--file',
      fixtureFile,
      '--content-type',
      'application/octet-stream',
      '--config',
      workerConfig,
    ]);
    runWrangler([
      'r2',
      'object',
      'put',
      'lablife-models/checkpoints/generalist-v12-clean/alphazero-generalist-v12.llnn',
      '--local',
      '--persist-to',
      persistDir,
      '--file',
      fixtureFile,
      '--content-type',
      'application/octet-stream',
      '--config',
      workerConfig,
    ]);

    // 3. Boot real local Cloudflare workerd via `wrangler dev --local`
    const port = await getFreePort();
    const baseUrl = `http://127.0.0.1:${String(port)}`;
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

    await runCoreApiChecks({ baseUrl, expectedSchemaVersion, fixtureBytes });
    await runRoomCoreChecks({ baseUrl, port, logs });
    await runRoomRaceAndNegativeChecks({ baseUrl, port, logs });

    console.log(
      'worker:test OK: verified Static Assets, D1 decks & replays, R2 models, and GameRoom DO RPC + WebSockets in local workerd.',
    );
  } finally {
    if (devProc) {
      await stopChildProcess(devProc, 2_000);
    }
    fs.rmSync(persistDir, { recursive: true, force: true });
  }
}

void main().catch((err: unknown) => {
  console.error(err);
  process.exit(1);
});
