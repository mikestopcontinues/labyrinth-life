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
  id: v.string(),
  createdAt: v.string(),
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

const roomEventsListSchema = v.object({
  roomId: v.string(),
  actionSeq: v.number(),
  hasMore: v.boolean(),
  actions: v.array(
    v.object({
      seq: v.number(),
      seatIndex: v.number(),
      action: v.record(v.string(), v.unknown()),
    }),
  ),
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

function closeWsAndWait(ws: WebSocket, code?: number, reason?: string): Promise<void> {
  if (ws.readyState === WebSocket.CLOSED) return Promise.resolve();
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      ws.removeEventListener('close', onClose);
      resolve();
    }, 2_000);
    const onClose = () => {
      clearTimeout(timer);
      ws.removeEventListener('close', onClose);
      resolve();
    };
    ws.addEventListener('close', onClose);
    if (code === undefined) {
      ws.close();
    } else {
      ws.close(code, reason);
    }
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

    // 6. Decks: Rust WASM generation + D1 cache hit + 304 Not Modified + trimmed seed parity + listing + 400 validation
    const deck1Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
    assert.equal(deck1Res.status, 200);
    const deck1Etag = deck1Res.headers.get('etag');
    assert.ok(deck1Etag, 'Expected ETag header on /api/decks/:seed');
    assert.equal(deck1Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
    const deck1 = v.parse(deckSchema, await deck1Res.json());
    assert.equal(deck1.seed, 'workerd-seed-42');
    assert.equal(deck1.source, 'generated');
    assert.equal(deck1.cards.length, 120);

    const deck2Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
    assert.equal(deck2Res.status, 200);
    assert.equal(deck2Res.headers.get('etag'), deck1Etag);
    const deck2 = v.parse(deckSchema, await deck2Res.json());
    assert.equal(deck2.source, 'store');
    assert.equal(deck2.specHash, deck1.specHash);
    assert.deepEqual(deck2.config, deck1.config);
    assert.equal(deck2.config.maxTries, 10);

    const deck304Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`, {
      headers: { 'If-None-Match': deck1Etag },
    });
    assert.equal(deck304Res.status, 304);
    assert.equal(await deck304Res.text(), '');
    assert.equal(deck304Res.headers.get('etag'), deck1Etag);
    assert.equal(deck304Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');

    const paddedDeck304Res = await fetch(`${baseUrl}/api/decks/%20workerd-seed-42%20`, {
      headers: { 'If-None-Match': deck1Etag },
    });
    assert.equal(paddedDeck304Res.status, 304);
    assert.equal(await paddedDeck304Res.text(), '');
    assert.equal(paddedDeck304Res.headers.get('etag'), deck1Etag);

    const listRes = await fetch(`${baseUrl}/api/decks`);
    assert.equal(listRes.status, 200);
    const listBody = v.parse(deckListSchema, await listRes.json());
    assert.equal(listBody.decks.length, 1);
    assert.equal(listBody.decks[0]?.seed, 'workerd-seed-42');

    const blankSeed = await fetch(`${baseUrl}/api/decks/%20%20`);
    assert.equal(blankSeed.status, 400);

    // 7. Models: embedded manifest list + R2 streaming + 304 Not Modified + missing R2 object 404
    const modelsRes = await fetch(`${baseUrl}/api/models`);
    assert.equal(modelsRes.status, 200);
    const modelsBody = v.parse(modelsListSchema, await modelsRes.json());
    const activeModel = modelsBody.models.find((m) => m.id === 'mp.alphazero.active');
    assert.ok(activeModel, 'Expected mp.alphazero.active in /api/models');

    const modelBinRes = await fetch(`${baseUrl}/api/models/mp.alphazero.active`);
    assert.equal(modelBinRes.status, 200);
    assert.equal(modelBinRes.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
    assert.equal(modelBinRes.headers.get('x-model-sha256'), activeModel.sha256);
    assert.equal(modelBinRes.headers.get('etag'), `"${activeModel.sha256}"`);
    const modelBytes = Buffer.from(await modelBinRes.arrayBuffer());
    assert.deepEqual(modelBytes, fixtureBytes);

    const model304Res = await fetch(`${baseUrl}/api/models/mp.alphazero.active`, {
      headers: { 'If-None-Match': `"${activeModel.sha256}"` },
    });
    assert.equal(model304Res.status, 304);
    assert.equal(await model304Res.text(), '');
    assert.equal(model304Res.headers.get('etag'), `"${activeModel.sha256}"`);
    assert.equal(model304Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
    assert.equal(model304Res.headers.get('x-model-sha256'), activeModel.sha256);

    const missingModel = await fetch(`${baseUrl}/api/models/does-not-exist`);
    assert.equal(missingModel.status, 404);

    const missingModelWildcard = await fetch(`${baseUrl}/api/models/does-not-exist`, {
      headers: { 'If-None-Match': '*' },
    });
    assert.equal(missingModelWildcard.status, 404);

    // Version-pinned model returns immutable Cache-Control on both 200 and 304
    const v12Model = modelsBody.models.find((m) => m.id === 'mp.alphazero.v12');
    assert.ok(v12Model, 'Expected mp.alphazero.v12 in /api/models');
    const v12Res = await fetch(`${baseUrl}/api/models/mp.alphazero.v12`);
    assert.equal(v12Res.status, 200);
    assert.equal(v12Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');
    assert.equal(v12Res.headers.get('etag'), `"${v12Model.sha256}"`);
    const v12304Res = await fetch(`${baseUrl}/api/models/mp.alphazero.v12`, {
      headers: { 'If-None-Match': `"${v12Model.sha256}"` },
    });
    assert.equal(v12304Res.status, 304);
    assert.equal(await v12304Res.text(), '');
    assert.equal(v12304Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');

    // Manifest-registered model absent from R2 must return 404 on BOTH exact ETag and wildcard
    const unseededModel = modelsBody.models.find((m) => m.id === 'solo.alphazero.active');
    assert.ok(unseededModel, 'Expected solo.alphazero.active in /api/models');
    const unseededMatchRes = await fetch(`${baseUrl}/api/models/solo.alphazero.active`, {
      headers: { 'If-None-Match': `"${unseededModel.sha256}"` },
    });
    assert.equal(unseededMatchRes.status, 404);
    const unseededWildcardRes = await fetch(`${baseUrl}/api/models/solo.alphazero.active`, {
      headers: { 'If-None-Match': '*' },
    });
    assert.equal(unseededWildcardRes.status, 404);

    // 8. Replays: Playtest WireRulesetConfig normalization + 304 + duplicate INSERT OR IGNORE + Wave-B rejection + 413 cap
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

    const replayPayloadBody = JSON.stringify({
      rulesetSchemaVersion: expectedSchemaVersion,
      seed: 'workerd-seed-42',
      playerCount: 3,
      targetPoints: 18,
      ruleset: baseWireRuleset,
      actions: [{ type: 'draft-market-card', marketIdx: 0 }],
    });

    const replayPost = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: replayPayloadBody,
    });
    assert.equal(replayPost.status, 201);
    const replayMeta = v.parse(replayMetaSchema, await replayPost.json());
    assert.ok(replayMeta.id.startsWith('rpl-'));
    assert.equal(replayMeta.rulesetSchemaVersion, expectedSchemaVersion);
    assert.equal(replayMeta.actionCount, 1);

    const replayGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`);
    assert.equal(replayGet.status, 200);
    const replayEtag = replayGet.headers.get('etag');
    assert.equal(replayEtag, `"${replayMeta.id}"`);
    assert.equal(replayGet.headers.get('cache-control'), 'public, max-age=31536000, immutable');
    const replayRecord = v.parse(replayRecordSchema, await replayGet.json());
    assert.equal(replayRecord.id, replayMeta.id);
    assert.equal(replayRecord.replay.ruleset.deck.market, 'open2');
    assert.equal(replayRecord.replay.ruleset.powers.creativity, 'board-or-market');
    const originalCreatedAt = replayRecord.createdAt;

    const replay304Res = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`, {
      headers: { 'If-None-Match': replayEtag },
    });
    assert.equal(replay304Res.status, 304);
    assert.equal(await replay304Res.text(), '');
    assert.equal(replay304Res.headers.get('etag'), replayEtag);
    assert.equal(replay304Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');

    const missingReplayWildcard = await fetch(`${baseUrl}/api/replays/rpl-0000000000000000`, {
      headers: { 'If-None-Match': '*' },
    });
    assert.equal(missingReplayWildcard.status, 404);

    // Duplicate POST /api/replays returns identical ID and preserves original createdAt in D1
    await new Promise((r) => setTimeout(r, 20));
    const dupReplayPost = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: replayPayloadBody,
    });
    assert.equal(dupReplayPost.status, 201);
    const dupReplayMeta = v.parse(replayMetaSchema, await dupReplayPost.json());
    assert.equal(dupReplayMeta.id, replayMeta.id);

    const dupReplayGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`);
    assert.equal(dupReplayGet.status, 200);
    const dupReplayRecord = v.parse(replayRecordSchema, await dupReplayGet.json());
    assert.equal(dupReplayRecord.createdAt, originalCreatedAt);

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

    // 9. Durable Object GameRoom: SQLite RPC lifecycle + 2 concurrent WebSockets + pagination + bounds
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

    const dupJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: '  Mike  ' }),
    });
    assert.equal(dupJoin.status, 409);

    const longNameJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'A'.repeat(65) }),
    });
    assert.equal(longNameJoin.status, 400);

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

    // Attach 2 concurrent WebSocket clients to the same GameRoom
    const ws1 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
    const ws1InitPromise = nextWsMessage(ws1);
    const ws2 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
    const ws2InitPromise = nextWsMessage(ws2);
    const [ws1InitRaw, ws2InitRaw] = await Promise.all([ws1InitPromise, ws2InitPromise]);

    const firstFrame1 = parseJsonString(wsFrameSchema, ws1InitRaw);
    const firstFrame2 = parseJsonString(wsFrameSchema, ws2InitRaw);
    assert.equal(firstFrame1.type, 'room-snapshot');
    assert.equal(firstFrame1.snapshot.seats.length, 2);
    assert.equal(firstFrame1.snapshot.actionSeq, 0);
    assert.equal(firstFrame2.type, 'room-snapshot');
    assert.equal(firstFrame2.snapshot.seats.length, 2);
    assert.equal(firstFrame2.snapshot.actionSeq, 0);

    // Event #1 submitted via socket 1 must broadcast in real time to BOTH ws1 and ws2
    const ws1Broadcast1 = nextWsMessage(ws1);
    const ws2Broadcast1 = nextWsMessage(ws2);
    ws1.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 0,
        action: { type: 'step-move' },
      }),
    );
    const [b1Raw, b2Raw] = await Promise.all([ws1Broadcast1, ws2Broadcast1]);
    const broadcastFrame1 = parseJsonString(wsFrameSchema, b1Raw);
    const broadcastFrame2 = parseJsonString(wsFrameSchema, b2Raw);
    assert.equal(broadcastFrame1.type, 'room-snapshot');
    assert.equal(broadcastFrame1.snapshot.actionSeq, 1);
    assert.equal(broadcastFrame2.type, 'room-snapshot');
    assert.equal(broadcastFrame2.snapshot.actionSeq, 1);

    const persistedAfter1Res = await fetch(`${baseUrl}/api/rooms/smoke-room`);
    assert.equal(persistedAfter1Res.status, 200);
    const persistedAfter1 = v.parse(roomSnapshotSchema, await persistedAfter1Res.json());
    assert.equal(persistedAfter1.actionSeq, 1);

    // Event #2 submitted via HTTP POST /api/rooms/:id/events must ALSO broadcast to BOTH ws1 and ws2
    const ws1Broadcast2 = nextWsMessage(ws1);
    const ws2Broadcast2 = nextWsMessage(ws2);
    const httpActionRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        type: 'submit-action',
        seatIndex: 1,
        action: { type: 'end-turn', turn: 2 },
      }),
    });
    assert.equal(httpActionRes.status, 200);
    const httpActionSnap = v.parse(roomSnapshotSchema, await httpActionRes.json());
    assert.equal(httpActionSnap.actionSeq, 2);

    const [httpB1Raw, httpB2Raw] = await Promise.all([ws1Broadcast2, ws2Broadcast2]);
    const httpBroadcast1 = parseJsonString(wsFrameSchema, httpB1Raw);
    const httpBroadcast2 = parseJsonString(wsFrameSchema, httpB2Raw);
    assert.equal(httpBroadcast1.type, 'room-snapshot');
    assert.equal(httpBroadcast1.snapshot.actionSeq, 2);
    assert.equal(httpBroadcast2.type, 'room-snapshot');
    assert.equal(httpBroadcast2.snapshot.actionSeq, 2);

    // Oversized WebSocket frame (>16 KiB) must be rejected with status 413 before WASM/SQLite
    const oversizeWsPromise = nextWsMessage(ws1);
    ws1.send('x'.repeat(16 * 1024 + 64));
    const oversizeWsFrame = parseJsonString(wsErrorFrameSchema, await oversizeWsPromise);
    assert.equal(oversizeWsFrame.status, 413);

    // Close ws1 with no close code (1005) and ws2 with 1000; webSocketClose must not throw TypeError
    await Promise.all([closeWsAndWait(ws1), closeWsAndWait(ws2, 1000, 'done')]);
    await new Promise((r) => setTimeout(r, 100));
    const combinedLogs = logs.join('');
    assert.ok(
      !combinedLogs.includes('Invalid WebSocket close code'),
      `Unexpected WebSocket close error in workerd logs:\n${combinedLogs}`,
    );

    // Room events pagination, blank/invalid afterSeq & limit validation, unknown seat, and oversized HTTP bodies
    const blankAfterSeqRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=`);
    assert.equal(blankAfterSeqRes.status, 400);

    const negativeAfterSeqRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=-1`);
    assert.equal(negativeAfterSeqRes.status, 400);

    const badLimits = ['', '%20', '0', '-1', '2001', '1.5', 'abc'] as const;
    const badLimitResults = await Promise.all(
      badLimits.map(async (badLimit) => ({
        badLimit,
        res: await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=0&limit=${badLimit}`),
      })),
    );
    for (const { badLimit, res } of badLimitResults) {
      assert.equal(
        res.status,
        400,
        `Expected 400 for invalid limit=${badLimit}, got ${String(res.status)}`,
      );
    }

    const allEventsRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`);
    assert.equal(allEventsRes.status, 200);
    const allEvents = v.parse(roomEventsListSchema, await allEventsRes.json());
    assert.equal(allEvents.roomId, 'smoke-room');
    assert.equal(allEvents.actionSeq, 2);
    assert.equal(allEvents.hasMore, false);
    assert.equal(allEvents.actions.length, 2);
    assert.equal(allEvents.actions[0]?.seq, 1);
    assert.equal(allEvents.actions[1]?.seq, 2);

    const limitedPage1Res = await fetch(
      `${baseUrl}/api/rooms/smoke-room/events?afterSeq=0&limit=1`,
    );
    assert.equal(limitedPage1Res.status, 200);
    const limitedPage1 = v.parse(roomEventsListSchema, await limitedPage1Res.json());
    assert.equal(limitedPage1.actionSeq, 2);
    assert.equal(limitedPage1.hasMore, true);
    assert.equal(limitedPage1.actions.length, 1);
    assert.equal(limitedPage1.actions[0]?.seq, 1);

    const pagedEventsRes = await fetch(
      `${baseUrl}/api/rooms/smoke-room/events?afterSeq=1&limit=10`,
    );
    assert.equal(pagedEventsRes.status, 200);
    const pagedEvents = v.parse(roomEventsListSchema, await pagedEventsRes.json());
    assert.equal(pagedEvents.actionSeq, 2);
    assert.equal(pagedEvents.hasMore, false);
    assert.equal(pagedEvents.actions.length, 1);
    assert.equal(pagedEvents.actions[0]?.seq, 2);
    assert.equal(pagedEvents.actions[0]?.seatIndex, 1);
    assert.deepEqual(pagedEvents.actions[0]?.action, { type: 'end-turn', turn: 2 });

    const exactBoundaryRes = await fetch(
      `${baseUrl}/api/rooms/smoke-room/events?afterSeq=1&limit=1`,
    );
    assert.equal(exactBoundaryRes.status, 200);
    const exactBoundary = v.parse(roomEventsListSchema, await exactBoundaryRes.json());
    assert.equal(exactBoundary.hasMore, false);
    assert.equal(exactBoundary.actions.length, 1);
    assert.equal(exactBoundary.actions[0]?.seq, 2);

    const unknownSeatRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        type: 'submit-action',
        seatIndex: 9,
        action: { type: 'step-move' },
      }),
    });
    assert.equal(unknownSeatRes.status, 404);

    const oversizeRoomEventRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: 'x'.repeat(16 * 1024 + 64),
    });
    assert.equal(oversizeRoomEventRes.status, 413);

    const oversizeRoomInitRes = await fetch(`${baseUrl}/api/rooms/oversize-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: 'x'.repeat(16 * 1024 + 64),
    });
    assert.equal(oversizeRoomInitRes.status, 413);

    const persistedSnapRes = await fetch(`${baseUrl}/api/rooms/smoke-room`);
    assert.equal(persistedSnapRes.status, 200);
    const persistedSnap = v.parse(roomSnapshotSchema, await persistedSnapRes.json());
    assert.equal(persistedSnap.actionSeq, 2);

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
