/**
 * Seeds Wrangler's local R2 bucket with both `mp.alphazero.active` and `solo.alphazero.active`
 * so `pnpm worker:dev` + `pnpm playtest` serve real neural weights when local checkpoints exist
 * (falling back to valid deterministic synthetic `LLNN` buffers in clean checkouts/CI).
 *
 * Strictly local (`--local`) — never touches remote Cloudflare R2.
 */
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { repoRoot, runWrangler, workerConfig } from './worker-local/helpers';
import {
  MP_MODEL_R2_KEY,
  resolveOrCreateLocalMpLlnnFile,
  resolveOrCreateLocalSoloLlnnFile,
  SOLO_MODEL_R2_KEY,
} from './worker-local/llnnFixture';

function seedLocalModel(label: string, r2Key: string, filePath: string): void {
  const source = filePath.startsWith(path.join(repoRoot, 'checkpoints'))
    ? 'real checkpoint'
    : 'synthetic LLNN fixture';
  runWrangler([
    'r2',
    'object',
    'put',
    r2Key,
    '--local',
    '--file',
    filePath,
    '--content-type',
    'application/octet-stream',
    '--config',
    workerConfig,
  ]);
  console.log(`Seeded local R2 ${label} (${source}): ${r2Key}`);
}

function main(): void {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-seed-models-'));
  try {
    seedLocalModel('mp.alphazero.active', MP_MODEL_R2_KEY, resolveOrCreateLocalMpLlnnFile(tmpDir));
    seedLocalModel(
      'solo.alphazero.active',
      SOLO_MODEL_R2_KEY,
      resolveOrCreateLocalSoloLlnnFile(tmpDir),
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

main();
