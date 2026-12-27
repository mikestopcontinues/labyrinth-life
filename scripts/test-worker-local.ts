import assert from 'node:assert/strict';
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as v from 'valibot';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const wranglerBin = path.join(repoRoot, 'node_modules/.bin/wrangler');
const workerConfig = path.join(repoRoot, 'crates/lablife-worker/wrangler.jsonc');

function readContractRulesetSchemaVersion(): number {
  const typesPath = path.join(repoRoot, 'packages/contract/src/generated/types.ts');
  const text = fs.readFileSync(typesPath, 'utf8');
  const match = /export const RULESET_SCHEMA_VERSION = (\d+) as const;/.exec(text);
  assert.ok(match?.[1], 'Could not read RULESET_SCHEMA_VERSION from generated contract');
  return Number(match[1]);
}

const healthSchema = v.object({
  ok: v.literal(true),
  service: v.literal('lablife-worker'),
  rulesetSchemaVersion: v.number(),
});

const deckSchema = v.object({
  seed: v.string(),
  specHash: v.string(),
  source: v.string(),
  config: v.object({
    maxDelta: v.number(),
    maxTries: v.number(),
    spanValue: v.number(),
    exitValue: v.number(),
  }),
  cards: v.array(v.unknown()),
});

const deckListSchema = v.object({
  decks: v.array(v.object({ seed: v.string() })),
});

const modelsListSchema = v.object({
  models: v.array(v.object({ id: v.string(), sha256: v.string() })),
});

const replayMetaSchema = v.object({
  id: v.string(),
  rulesetSchemaVersion: v.number(),
  actionCount: v.number(),
});

const replayRecordSchema = v.object({
  replay: v.object({
    ruleset: v.object({
      deck: v.object({ market: v.string() }),
      powers: v.object({ creativity: v.string() }),
    }),
  }),
});

const roomSnapshotSchema = v.object({
  roomId: v.string(),
  seed: v.string(),
  maxPlayers: v.number(),
  seats: v.array(v.unknown()),
  actionSeq: v.number(),
});

const wsFrameSchema = v.object({
  type: v.string(),
  snapshot: roomSnapshotSchema,
});

const wsErrorFrameSchema = v.object({
  type: v.literal('room-error'),
  status: v.number(),
  error: v.string(),
});

function parseJsonString<T extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  schema: T,
  raw: string,
): v.InferOutput<T> {
  const parsed: unknown = JSON.parse(raw);
  return v.parse(schema, parsed);
}

function getFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close();
        reject(new Error('failed to allocate free TCP port'));
        return;
      }
      const { port } = addr;
      srv.close(() => resolve(port));
    });
  });
}

function runWrangler(args: readonly string[]): void {
  execFileSync(wranglerBin, [...args], {
    cwd: repoRoot,
    env: { ...process.env, WRANGLER_HIDE_BANNER: 'true', WRANGLER_SEND_METRICS: 'false' },
    stdio: 'pipe',
  });
}

async function waitForHealth(
  baseUrl: string,
  proc: ChildProcess,
  logs: readonly string[],
  deadline = Date.now() + 30_000,
): Promise<void> {
  if (proc.exitCode !== null) {
    throw new Error(`wrangler dev exited early (code ${String(proc.exitCode)}):\n${logs.join('')}`);
  }
  try {
    const res = await fetch(`${baseUrl}/api/health`);
    if (res.ok) return;
  } catch {
    // Still booting
  }
  if (Date.now() >= deadline) {
    throw new Error(`Timed out waiting for wrangler dev at ${baseUrl}:\n${logs.join('')}`);
  }
  await new Promise((r) => setTimeout(r, 250));
  return waitForHealth(baseUrl, proc, logs, deadline);
}

function nextWsMessage(ws: WebSocket, timeoutMs = 5_000): Promise<string> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('WebSocket message timeout')), timeoutMs);
    const onMsg = (ev: MessageEvent) => {
      clearTimeout(timer);
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      resolve(typeof ev.data === 'string' ? ev.data : String(ev.data));
    };
    const onErr = () => {
      clearTimeout(timer);
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      reject(new Error('WebSocket error'));
    };
    ws.addEventListener('message', onMsg);
    ws.addEventListener('error', onErr);
  });
}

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

    // 2. Seed local R2 bucket with mp.alphazero.active object key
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

    // 4. Static Assets + SPA routing
    const rootRes = await fetch(`${baseUrl}/`);
    assert.equal(rootRes.status, 200);
    assert.ok((await rootRes.text()).includes('<!doctype html>'));

    const playSpaRes = await fetch(`${baseUrl}/play?seed=worker-test`);
    assert.equal(playSpaRes.status, 200);
    assert.ok((await playSpaRes.text()).includes('<!doctype html>'));

    // 5. Health + Method Not Allowed
    const healthRes = await fetch(`${baseUrl}/api/health`);
    assert.equal(healthRes.status, 200);
    const health = v.parse(healthSchema, await healthRes.json());
    assert.equal(health.rulesetSchemaVersion, expectedSchemaVersion);

    const badMethod = await fetch(`${baseUrl}/api/health`, { method: 'DELETE' });
    assert.equal(badMethod.status, 405);
    assert.equal(badMethod.headers.get('allow'), 'GET');

    // 6. Decks: Rust WASM generation + D1 cache hit + listing + 400 validation
    const deck1Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
    assert.equal(deck1Res.status, 200);
    const deck1 = v.parse(deckSchema, await deck1Res.json());
    assert.equal(deck1.seed, 'workerd-seed-42');
    assert.equal(deck1.source, 'generated');
    assert.equal(deck1.cards.length, 120);

    const deck2Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
    assert.equal(deck2Res.status, 200);
    const deck2 = v.parse(deckSchema, await deck2Res.json());
    assert.equal(deck2.source, 'store');
    assert.equal(deck2.specHash, deck1.specHash);
    assert.deepEqual(deck2.config, deck1.config);
    assert.equal(deck2.config.maxTries, 10);

    const listRes = await fetch(`${baseUrl}/api/decks`);
    assert.equal(listRes.status, 200);
    const listBody = v.parse(deckListSchema, await listRes.json());
    assert.equal(listBody.decks.length, 1);
    assert.equal(listBody.decks[0]?.seed, 'workerd-seed-42');

    const blankSeed = await fetch(`${baseUrl}/api/decks/%20%20`);
    assert.equal(blankSeed.status, 400);

    // 7. Models: embedded manifest list + R2 immutable streaming
    const modelsRes = await fetch(`${baseUrl}/api/models`);
    assert.equal(modelsRes.status, 200);
    const modelsBody = v.parse(modelsListSchema, await modelsRes.json());
    const activeModel = modelsBody.models.find((m) => m.id === 'mp.alphazero.active');
    assert.ok(activeModel, 'Expected mp.alphazero.active in /api/models');

    const modelBinRes = await fetch(`${baseUrl}/api/models/mp.alphazero.active`);
    assert.equal(modelBinRes.status, 200);
    assert.ok(modelBinRes.headers.get('cache-control')?.includes('must-revalidate'));
    assert.equal(modelBinRes.headers.get('x-model-sha256'), activeModel.sha256);
    assert.equal(modelBinRes.headers.get('etag'), `"${activeModel.sha256}"`);
    const modelBytes = Buffer.from(await modelBinRes.arrayBuffer());
    assert.deepEqual(modelBytes, fixtureBytes);

    const missingModel = await fetch(`${baseUrl}/api/models/does-not-exist`);
    assert.equal(missingModel.status, 404);

    // 8. Replays: Playtest WireRulesetConfig normalization + Wave-B rejection + 413 cap
    const baseWireRuleset = {
      id: 'v8-kit1-double-crown',
      name: 'Kit #1',
      description: 'Playtest wire test',
      commandSteps: 5,
      matchPoints: 2,
      mismatchPoints: -1,
      deadEndPenalty: -1,
      allowNegativeScores: false,
      initialHandSize: 5,
      targetPointsByPlayerCount: { '2': 20, '3': 18 },
      connectivityMode: 'touched-only',
      reorientMustFlip: true,
      powerChainMode: 'no-repeat-power',
      maxChainDepth: null,
      commandCanWinOnOtherTurn: true,
      stealthScoring: 'all-entered',
      stealthAllowRevisitCard: true,
      deckExhaustionMode: 'reshuffle-then-sudden-death',
      voidOnEmptyDeck: 'keep-goal',
      greedChainLimit: null,
      deadlockMode: 'draw-tie',
      placementOverflowMode: 'replace-to-discard',
      infinitePlaymat: false,
      boardRadiusLimit: null,
      disabledPowers: [],
      marketMode: 'open2',
      creativityMode: 'board-or-market',
    };

    const replayPost = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: expectedSchemaVersion,
        seed: 'workerd-seed-42',
        playerCount: 3,
        targetPoints: 18,
        ruleset: baseWireRuleset,
        actions: [{ type: 'draft-market-card', marketIdx: 0 }],
      }),
    });
    assert.equal(replayPost.status, 201);
    const replayMeta = v.parse(replayMetaSchema, await replayPost.json());
    assert.ok(replayMeta.id.startsWith('rpl-'));
    assert.equal(replayMeta.rulesetSchemaVersion, expectedSchemaVersion);
    assert.equal(replayMeta.actionCount, 1);

    const replayGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`);
    assert.equal(replayGet.status, 200);
    const replayRecord = v.parse(replayRecordSchema, await replayGet.json());
    assert.equal(replayRecord.replay.ruleset.deck.market, 'open2');
    assert.equal(replayRecord.replay.ruleset.powers.creativity, 'board-or-market');

    const illegalReplay = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: expectedSchemaVersion,
        seed: 'workerd-seed-42',
        playerCount: 3,
        targetPoints: 18,
        ruleset: { ...baseWireRuleset, marketMode: 'blind-deck' },
        actions: [],
      }),
    });
    assert.equal(illegalReplay.status, 400);

    const oversizeReplay = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: 'x'.repeat(256 * 1024 + 32),
    });
    assert.equal(oversizeReplay.status, 413);

    // 9. Durable Object GameRoom: SQLite RPC lifecycle + real WebSocket Hibernation broadcast
    const missingRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`);
    assert.equal(missingRoom.status, 404);

    const initRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2 }),
    });
    assert.equal(initRoom.status, 201);
    const roomSnap0 = v.parse(roomSnapshotSchema, await initRoom.json());
    assert.equal(roomSnap0.roomId, 'smoke-room');
    assert.equal(roomSnap0.actionSeq, 0);

    const dupInit = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2 }),
    });
    assert.equal(dupInit.status, 409);

    const join1 = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'Mike' }),
    });
    assert.equal(join1.status, 200);

    const join2 = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'Aria' }),
    });
    assert.equal(join2.status, 200);

    const joinFull = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'Extra' }),
    });
    assert.equal(joinFull.status, 409);

    const ws = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
    const firstFrame = parseJsonString(wsFrameSchema, await nextWsMessage(ws));
    assert.equal(firstFrame.type, 'room-snapshot');
    assert.equal(firstFrame.snapshot.seats.length, 2);
    assert.equal(firstFrame.snapshot.actionSeq, 0);

    const nextBroadcastPromise = nextWsMessage(ws);
    ws.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 0,
        action: { type: 'step-move' },
      }),
    );
    const broadcastFrame = parseJsonString(wsFrameSchema, await nextBroadcastPromise);
    assert.equal(broadcastFrame.type, 'room-snapshot');
    assert.equal(broadcastFrame.snapshot.actionSeq, 1);

    // Oversized WebSocket frame (>16 KiB) must be rejected with status 413 before WASM/SQLite
    const oversizeWsPromise = nextWsMessage(ws);
    ws.send('x'.repeat(16 * 1024 + 64));
    const oversizeWsFrame = parseJsonString(wsErrorFrameSchema, await oversizeWsPromise);
    assert.equal(oversizeWsFrame.status, 413);
    ws.close();

    const persistedSnapRes = await fetch(`${baseUrl}/api/rooms/smoke-room`);
    assert.equal(persistedSnapRes.status, 200);
    const persistedSnap = v.parse(roomSnapshotSchema, await persistedSnapRes.json());
    assert.equal(persistedSnap.actionSeq, 1);

    const unknownApi = await fetch(`${baseUrl}/api/does-not-exist`);
    assert.equal(unknownApi.status, 404);

    console.log(
      'worker:test OK: verified Static Assets, D1 decks & replays, R2 models, and GameRoom DO RPC + WebSockets in local workerd.',
    );
  } finally {
    if (devProc && devProc.exitCode === null) {
      devProc.kill('SIGTERM');
      await new Promise((r) => setTimeout(r, 400));
    }
    fs.rmSync(persistDir, { recursive: true, force: true });
  }
}

void main().catch((err: unknown) => {
  console.error(err);
  process.exit(1);
});
