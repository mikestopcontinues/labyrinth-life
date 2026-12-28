import assert from 'node:assert/strict';
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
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

const roomSeatSchema = v.object({
  seatIndex: v.number(),
  playerName: v.string(),
  connected: v.boolean(),
});

const roomSnapshotSchema = v.object({
  roomId: v.string(),
  seed: v.string(),
  maxPlayers: v.number(),
  seats: v.array(roomSeatSchema),
  actionSeq: v.number(),
});

const errorBodySchema = v.object({
  error: v.string(),
});

const wsTypeOnlySchema = v.object({
  type: v.string(),
});

const roomJoinResponseSchema = v.object({
  snapshot: roomSnapshotSchema,
  seatIndex: v.number(),
  seatToken: v.pipe(v.string(), v.minLength(32)),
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

const wsAuthOkFrameSchema = v.object({
  type: v.literal('auth-ok'),
  seatIndex: v.number(),
  snapshot: roomSnapshotSchema,
});

const wsSeatJoinedFrameSchema = v.object({
  type: v.literal('seat-joined'),
  seatIndex: v.number(),
  seatToken: v.pipe(v.string(), v.minLength(32)),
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

async function stopChildProcess(proc: ChildProcess, graceMs = 2_000): Promise<void> {
  if (proc.exitCode !== null || proc.signalCode !== null) return;
  await new Promise<void>((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(escalateTimer);
      clearTimeout(fallbackTimer);
      proc.off('exit', finish);
      proc.off('close', finish);
      resolve();
    };
    proc.once('exit', finish);
    proc.once('close', finish);
    const escalateTimer = setTimeout(() => {
      if (proc.exitCode === null && proc.signalCode === null) {
        try {
          proc.kill('SIGKILL');
        } catch {
          // Process may have exited between the status check and SIGKILL.
        }
      }
    }, graceMs);
    const fallbackTimer = setTimeout(finish, graceMs + 2_000);
    escalateTimer.unref();
    fallbackTimer.unref();
    try {
      const signaled = proc.kill('SIGTERM');
      if (!signaled && (proc.exitCode !== null || proc.signalCode !== null)) {
        finish();
      }
    } catch {
      finish();
    }
  });
}

function runWrangler(args: readonly string[]): void {
  execFileSync(wranglerBin, [...args], {
    cwd: repoRoot,
    env: { ...process.env, WRANGLER_HIDE_BANNER: 'true', WRANGLER_SEND_METRICS: 'false' },
    stdio: 'pipe',
  });
}

async function pollUntil<T>(
  check: () => Promise<T | null | undefined | false> | T | null | undefined | false,
  options: { readonly timeoutMs?: number; readonly intervalMs?: number; readonly label: string },
): Promise<T> {
  const timeoutMs = options.timeoutMs ?? 10_000;
  const intervalMs = options.intervalMs ?? 25;
  const deadline = Date.now() + timeoutMs;
  while (true) {
    // Sequential polling awaits until the condition holds or deadline expires.
    // oxlint-disable-next-line no-await-in-loop
    const value = await check();
    if (value !== null && value !== undefined && value !== false) {
      return value;
    }
    if (Date.now() >= deadline) {
      throw new Error(`Timed out after ${String(timeoutMs)}ms waiting for ${options.label}`);
    }
    // oxlint-disable-next-line no-await-in-loop
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
  }
}

async function waitForHealth(
  baseUrl: string,
  proc: ChildProcess,
  logs: readonly string[],
): Promise<void> {
  await pollUntil(
    async () => {
      if (proc.exitCode !== null) {
        throw new Error(
          `wrangler dev exited early (code ${String(proc.exitCode)}):\n${logs.join('')}`,
        );
      }
      try {
        const res = await fetch(`${baseUrl}/api/health`);
        return res.ok;
      } catch {
        return false;
      }
    },
    {
      timeoutMs: 30_000,
      intervalMs: 100,
      label: `wrangler dev health at ${baseUrl}\n${logs.join('')}`,
    },
  );
}

async function waitForRoomAfterWsClose(
  baseUrl: string,
  roomId: string,
  sockets: readonly WebSocket[],
  expectedActionSeq: number,
): Promise<void> {
  await pollUntil(
    async () => {
      if (sockets.some((ws) => ws.readyState !== WebSocket.CLOSED)) {
        return false;
      }
      const res = await fetch(`${baseUrl}/api/rooms/${encodeURIComponent(roomId)}`);
      if (!res.ok) return false;
      const snap = v.parse(roomSnapshotSchema, await res.json());
      return snap.actionSeq === expectedActionSeq ? snap : false;
    },
    {
      timeoutMs: 10_000,
      intervalMs: 25,
      label: `room '${roomId}' DO barrier after WebSocket close (actionSeq=${String(expectedActionSeq)})`,
    },
  );
}

function collectWsUntil(
  ws: WebSocket,
  predicate: (raw: string) => boolean,
  timeoutMs = 10_000,
): Promise<{ readonly matched: string; readonly all: readonly string[] }> {
  return new Promise((resolve, reject) => {
    const received: string[] = [];
    const timer = setTimeout(() => {
      ws.removeEventListener('message', onMsg);
      ws.removeEventListener('error', onErr);
      reject(
        new Error(
          `WebSocket message timeout after ${String(timeoutMs)}ms; received=${JSON.stringify(received)}`,
        ),
      );
    }, timeoutMs);
    const onMsg = (ev: MessageEvent) => {
      const raw = typeof ev.data === 'string' ? ev.data : String(ev.data);
      received.push(raw);
      if (predicate(raw)) {
        clearTimeout(timer);
        ws.removeEventListener('message', onMsg);
        ws.removeEventListener('error', onErr);
        resolve({ matched: raw, all: received });
      }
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
    }, 5_000);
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

function sendWsUpgradeRequest(
  port: number,
  reqPath: string,
  extraHeaders: Record<string, string> = {},
): Promise<{ readonly status: number; readonly upgraded: boolean }> {
  return new Promise((resolve, reject) => {
    const req = http.request({
      host: '127.0.0.1',
      port,
      path: reqPath,
      method: 'GET',
      headers: {
        Connection: 'Upgrade',
        Upgrade: 'websocket',
        'Sec-WebSocket-Key': 'dGhlIHNhbXBsZSBub25jZQ==',
        'Sec-WebSocket-Version': '13',
        ...extraHeaders,
      },
    });
    req.on('upgrade', (_res, socket) => {
      socket.destroy();
      resolve({ status: 101, upgraded: true });
    });
    req.on('response', (res) => {
      res.resume();
      res.on('end', () => {
        resolve({ status: res.statusCode ?? 0, upgraded: false });
      });
    });
    req.on('error', reject);
    req.end();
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

    const oversizeSeed = await fetch(`${baseUrl}/api/decks/${'s'.repeat(129)}`);
    assert.equal(oversizeSeed.status, 400);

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

    // Duplicate POST /api/replays returns identical ID and preserves original createdAt in D1.
    // Wait deterministically for the wall clock to tick past originalCreatedAt so a broken
    // overwrite cannot hide inside the same millisecond.
    await pollUntil(() => Date.now() > Date.parse(originalCreatedAt) + 1, {
      timeoutMs: 5_000,
      intervalMs: 5,
      label: 'wall clock to advance past original replay createdAt',
    });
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

    // Negative replay paths: malformed JSON (400), rulesetSchemaVersion mismatch (400), illegal ruleset (400), oversize (413)
    const malformedReplayRes = await fetch(`${baseUrl}/api/replays`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: '{"rulesetSchemaVersion":',
    });
    assert.equal(malformedReplayRes.status, 400);
    v.parse(errorBodySchema, await malformedReplayRes.json());

    const schemaMismatchResults = await Promise.all(
      [expectedSchemaVersion - 1, expectedSchemaVersion + 1].map(async (badVersion) => {
        const res = await fetch(`${baseUrl}/api/replays`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            rulesetSchemaVersion: badVersion,
            seed: 'workerd-seed-42',
            playerCount: 3,
            targetPoints: 18,
            ruleset: baseWireRuleset,
            actions: [{ type: 'draft-market-card', marketIdx: 0 }],
          }),
        });
        return { badVersion, status: res.status, body: await res.json() };
      }),
    );
    for (const { badVersion, status, body } of schemaMismatchResults) {
      assert.equal(
        status,
        400,
        `Expected 400 for rulesetSchemaVersion=${String(badVersion)}, got ${String(status)}`,
      );
      const parsedErr = v.parse(errorBodySchema, body);
      assert.match(parsedErr.error, /schema|version/i);
    }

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

    // 9. Durable Object GameRoom: per-seat Bearer-token auth + SQLite RPC + 2 concurrent WebSockets + pagination + bounds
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
    assert.equal(join1.headers.get('cache-control'), 'no-store');
    const seat0Auth = v.parse(roomJoinResponseSchema, await join1.json());
    assert.equal(seat0Auth.seatIndex, 0);
    assert.equal(seat0Auth.snapshot.seats.length, 1);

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
    assert.equal(join2.headers.get('cache-control'), 'no-store');
    const seat1Auth = v.parse(roomJoinResponseSchema, await join2.json());
    assert.equal(seat1Auth.seatIndex, 1);
    assert.notEqual(seat1Auth.seatToken, seat0Auth.seatToken);

    const joinFull = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'Extra' }),
    });
    assert.equal(joinFull.status, 409);

    // Zero token leakage on GET /api/rooms/:id
    const snapTextBeforeWs = await (await fetch(`${baseUrl}/api/rooms/smoke-room`)).text();
    assert.ok(
      !snapTextBeforeWs.includes(seat0Auth.seatToken),
      'seat0 token leaked in room snapshot',
    );
    assert.ok(
      !snapTextBeforeWs.includes(seat1Auth.seatToken),
      'seat1 token leaked in room snapshot',
    );

    // Reject seat tokens in WS URL query parameters & bad pre-auth headers (never silently downgrade),
    // and accept valid Bearer + X-Seat-Index header pre-auth with 101 Switching Protocols
    const queryTokenWsRes = await sendWsUpgradeRequest(
      port,
      `/api/rooms/smoke-room/ws?token=${encodeURIComponent(seat0Auth.seatToken)}`,
    );
    assert.equal(queryTokenWsRes.status, 400);
    assert.equal(queryTokenWsRes.upgraded, false);

    const badPreAuthHeaderRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
      Authorization: 'Bearer not-a-valid-token',
    });
    assert.equal(badPreAuthHeaderRes.status, 401);
    assert.equal(badPreAuthHeaderRes.upgraded, false);

    const wrongPreAuthTokenRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
      Authorization: `Bearer ${seat1Auth.seatToken}`,
      'X-Seat-Index': '0',
    });
    assert.equal(wrongPreAuthTokenRes.status, 403);
    assert.equal(wrongPreAuthTokenRes.upgraded, false);

    const validPreAuthRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
      Authorization: `Bearer ${seat0Auth.seatToken}`,
      'X-Seat-Index': '0',
    });
    assert.equal(validPreAuthRes.status, 101);
    assert.equal(validPreAuthRes.upgraded, true);

    // HTTP auth matrix for submit-action, leave, reconnect (401 missing, 403 wrong seat / forged / unknown seat)
    const authMatrixEvents = [
      { type: 'submit-action', seatIndex: 0, action: { type: 'step-move' } },
      { type: 'leave', seatIndex: 0 },
      { type: 'reconnect', seatIndex: 0 },
    ] as const;
    const authMatrixResults = await Promise.all(
      authMatrixEvents.map(async (evt) => {
        const body = JSON.stringify(evt);
        const [noAuth, wrongSeatToken, forgedToken] = await Promise.all([
          fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body,
          }),
          fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
              Authorization: `Bearer ${seat1Auth.seatToken}`,
            },
            body,
          }),
          fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
              Authorization: 'Bearer forged-token-0000000000000000000000000000000',
            },
            body,
          }),
        ]);
        return { eventType: evt.type, noAuth, wrongSeatToken, forgedToken };
      }),
    );
    for (const { eventType, noAuth, wrongSeatToken, forgedToken } of authMatrixResults) {
      assert.equal(noAuth.status, 401, `Expected 401 without Authorization for ${eventType}`);
      assert.equal(wrongSeatToken.status, 403, `Expected 403 for cross-seat token on ${eventType}`);
      assert.equal(forgedToken.status, 403, `Expected 403 for forged token on ${eventType}`);
    }

    // Unknown seat with wrong/other-seat token must return 403 (do not leak seat existence)
    const unknownSeatWithTokenRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${seat0Auth.seatToken}`,
      },
      body: JSON.stringify({
        type: 'submit-action',
        seatIndex: 9,
        action: { type: 'step-move' },
      }),
    });
    assert.equal(unknownSeatWithTokenRes.status, 403);

    // Authenticated leave + reconnect succeed with HTTP 200
    const leaveOk = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${seat1Auth.seatToken}`,
      },
      body: JSON.stringify({ type: 'leave', seatIndex: 1 }),
    });
    assert.equal(leaveOk.status, 200);

    const reconnectOk = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${seat1Auth.seatToken}`,
      },
      body: JSON.stringify({ type: 'reconnect', seatIndex: 1 }),
    });
    assert.equal(reconnectOk.status, 200);

    // Attach 2 concurrent WebSocket clients (both start as read-only spectators)
    const ws1 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
    const ws1InitPromise = nextWsMessage(ws1);
    const ws2 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
    const ws2InitPromise = nextWsMessage(ws2);
    const [ws1InitRaw, ws2InitRaw] = await Promise.all([ws1InitPromise, ws2InitPromise]);

    assert.ok(!ws1InitRaw.includes(seat0Auth.seatToken), 'seat0 token leaked in WS init');
    assert.ok(!ws1InitRaw.includes(seat1Auth.seatToken), 'seat1 token leaked in WS init');
    const firstFrame1 = parseJsonString(wsFrameSchema, ws1InitRaw);
    const firstFrame2 = parseJsonString(wsFrameSchema, ws2InitRaw);
    assert.equal(firstFrame1.type, 'room-snapshot');
    assert.equal(firstFrame1.snapshot.seats.length, 2);
    assert.equal(firstFrame1.snapshot.actionSeq, 0);
    assert.equal(firstFrame2.type, 'room-snapshot');
    assert.equal(firstFrame2.snapshot.seats.length, 2);
    assert.equal(firstFrame2.snapshot.actionSeq, 0);

    // Spectator socket (ws2) attempting submit-action gets 401 room-error
    const spectatorActionPromise = nextWsMessage(ws2);
    ws2.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 0,
        action: { type: 'step-move' },
      }),
    );
    const spectatorErr = parseJsonString(wsErrorFrameSchema, await spectatorActionPromise);
    assert.equal(spectatorErr.status, 401);

    // ws1 bad auth fails with 403 room-error and does NOT grant seat access
    const ws1BadAuthPromise = nextWsMessage(ws1);
    ws1.send(
      JSON.stringify({
        type: 'auth',
        seatIndex: 0,
        seatToken: 'wrong-seat-token-value',
      }),
    );
    const ws1BadAuth = parseJsonString(wsErrorFrameSchema, await ws1BadAuthPromise);
    assert.equal(ws1BadAuth.status, 403);

    // ws1 valid auth upgrades socket to seat 0 with private auth-ok reply
    const ws1AuthOkPromise = nextWsMessage(ws1);
    ws1.send(
      JSON.stringify({
        type: 'auth',
        seatIndex: 0,
        seatToken: seat0Auth.seatToken,
      }),
    );
    const ws1AuthOkRaw = await ws1AuthOkPromise;
    assert.ok(!ws1AuthOkRaw.includes(seat0Auth.seatToken), 'auth-ok should not echo seatToken');
    const ws1AuthOk = parseJsonString(wsAuthOkFrameSchema, ws1AuthOkRaw);
    assert.equal(ws1AuthOk.seatIndex, 0);
    assert.equal(ws1AuthOk.snapshot.actionSeq, 0);

    // Cross-seat action from ws1 (seat 0 attempting seat 1) rejected with 403 room-error
    const ws1CrossSeatPromise = nextWsMessage(ws1);
    ws1.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 1,
        action: { type: 'step-move' },
      }),
    );
    const ws1CrossSeatErr = parseJsonString(wsErrorFrameSchema, await ws1CrossSeatPromise);
    assert.equal(ws1CrossSeatErr.status, 403);

    // Event #1 submitted by authenticated seat 0 via ws1 broadcasts room-snapshot to BOTH ws1 and spectator ws2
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
    assert.ok(!b1Raw.includes(seat0Auth.seatToken) && !b1Raw.includes(seat1Auth.seatToken));
    assert.ok(!b2Raw.includes(seat0Auth.seatToken) && !b2Raw.includes(seat1Auth.seatToken));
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

    // Event #2 submitted via authenticated HTTP POST /api/rooms/:id/events (seat 1) broadcasts to BOTH ws1 and ws2
    const ws1Broadcast2 = nextWsMessage(ws1);
    const ws2Broadcast2 = nextWsMessage(ws2);
    const httpActionRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${seat1Auth.seatToken}`,
      },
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
    assert.ok(!httpB1Raw.includes(seat0Auth.seatToken) && !httpB1Raw.includes(seat1Auth.seatToken));
    assert.ok(!httpB2Raw.includes(seat0Auth.seatToken) && !httpB2Raw.includes(seat1Auth.seatToken));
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

    // Malformed JSON over WebSocket must be rejected cleanly with status 400
    const badJsonWsPromise = nextWsMessage(ws1);
    ws1.send('{malformed-json');
    const badJsonWsFrame = parseJsonString(wsErrorFrameSchema, await badJsonWsPromise);
    assert.equal(badJsonWsFrame.status, 400);

    // Close ws1 with no close code (1005) and ws2 with 1000; webSocketClose must not throw TypeError
    await Promise.all([closeWsAndWait(ws1), closeWsAndWait(ws2, 1000, 'done')]);
    await waitForRoomAfterWsClose(baseUrl, 'smoke-room', [ws1, ws2], 2);

    // Also test WebSocket join flow in a fresh room (private seat-joined to joiner, token-free room-snapshot to spectator)
    const initWsRoom = await fetch(`${baseUrl}/api/rooms/ws-join-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 'ws-join-seed', maxPlayers: 2 }),
    });
    assert.equal(initWsRoom.status, 201);

    const wsJoiner = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
    const wsSpec = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
    await Promise.all([nextWsMessage(wsJoiner), nextWsMessage(wsSpec)]);

    const joinerReplyPromise = nextWsMessage(wsJoiner);
    const specJoinBroadcastPromise = nextWsMessage(wsSpec);
    wsJoiner.send(JSON.stringify({ type: 'join', playerName: 'Nova' }));
    const [joinerReplyRaw, specJoinBroadcastRaw] = await Promise.all([
      joinerReplyPromise,
      specJoinBroadcastPromise,
    ]);
    const joinerReply = parseJsonString(wsSeatJoinedFrameSchema, joinerReplyRaw);
    assert.equal(joinerReply.seatIndex, 0);
    assert.equal(joinerReply.snapshot.seats.length, 1);
    assert.ok(
      !specJoinBroadcastRaw.includes(joinerReply.seatToken),
      'WS join leaked seatToken to spectator broadcast',
    );
    const specJoinFrame = parseJsonString(wsFrameSchema, specJoinBroadcastRaw);
    assert.equal(specJoinFrame.type, 'room-snapshot');
    assert.equal(specJoinFrame.snapshot.seats.length, 1);

    // Already-bound socket cannot join a second seat (409)
    const dupWsJoinPromise = nextWsMessage(wsJoiner);
    wsJoiner.send(JSON.stringify({ type: 'join', playerName: 'SecondSeat' }));
    const dupWsJoinErr = parseJsonString(wsErrorFrameSchema, await dupWsJoinPromise);
    assert.equal(dupWsJoinErr.status, 409);

    // Bound WS joiner can immediately submit-action for seat 0
    const wsJoinAct1 = nextWsMessage(wsJoiner);
    const wsSpecAct1 = nextWsMessage(wsSpec);
    wsJoiner.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 0,
        action: { type: 'step-move' },
      }),
    );
    const [wsJoinAct1Raw, wsSpecAct1Raw] = await Promise.all([wsJoinAct1, wsSpecAct1]);
    assert.equal(parseJsonString(wsFrameSchema, wsJoinAct1Raw).snapshot.actionSeq, 1);
    assert.equal(parseJsonString(wsFrameSchema, wsSpecAct1Raw).snapshot.actionSeq, 1);
    await Promise.all([
      closeWsAndWait(wsJoiner, 1000, 'done'),
      closeWsAndWait(wsSpec, 1000, 'done'),
    ]);
    await waitForRoomAfterWsClose(baseUrl, 'ws-join-room', [wsJoiner, wsSpec], 1);

    const combinedLogs = logs.join('');
    assert.ok(
      !combinedLogs.includes('Invalid WebSocket close code'),
      `Unexpected WebSocket close error in workerd logs:\n${combinedLogs}`,
    );
    assert.ok(
      !combinedLogs.includes(seat0Auth.seatToken) &&
        !combinedLogs.includes(seat1Auth.seatToken) &&
        !combinedLogs.includes(joinerReply.seatToken),
      'Seat token leaked into workerd logs',
    );

    // Room events pagination, blank/invalid afterSeq & limit validation, zero token leakage, and oversized HTTP bodies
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
    const allEventsRaw = await allEventsRes.text();
    assert.ok(!allEventsRaw.includes(seat0Auth.seatToken), 'seat0 token leaked in events list');
    assert.ok(!allEventsRaw.includes(seat1Auth.seatToken), 'seat1 token leaked in events list');
    const allEvents = parseJsonString(roomEventsListSchema, allEventsRaw);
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

    const unauthUnknownSeatRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        type: 'submit-action',
        seatIndex: 9,
        action: { type: 'step-move' },
      }),
    });
    assert.equal(unauthUnknownSeatRes.status, 401);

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
    assert.equal(persistedSnapRes.headers.get('cache-control'), 'no-store');
    const persistedSnapRaw = await persistedSnapRes.text();
    assert.ok(!persistedSnapRaw.includes(seat0Auth.seatToken));
    assert.ok(!persistedSnapRaw.includes(seat1Auth.seatToken));
    const persistedSnap = parseJsonString(roomSnapshotSchema, persistedSnapRaw);
    assert.equal(persistedSnap.actionSeq, 2);

    // Strict afterSeq parsing rejects scientific/hex/signed numbers
    const badAfterSeqResponses = await Promise.all(
      ['1e2', '0x10', '+5'].map((badAfterSeq) =>
        fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=${encodeURIComponent(badAfterSeq)}`),
      ),
    );
    for (const badAfterSeqRes of badAfterSeqResponses) {
      assert.equal(badAfterSeqRes.status, 400);
      assert.equal(badAfterSeqRes.headers.get('cache-control'), 'no-store');
    }

    // Uninitialized room WS upgrade must fail with 404; any *token* query param must fail with 400
    assert.equal((await sendWsUpgradeRequest(port, '/api/rooms/uninit-room/ws')).status, 404);
    assert.equal(
      (await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws?seat_token=leaked')).status,
      400,
    );

    // Concurrent WS join TOCTOU guard: two back-to-back joins on one spectator WS cannot double-join
    const initRaceRes = await fetch(`${baseUrl}/api/rooms/race-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 'race-seed-1', maxPlayers: 2 }),
    });
    assert.equal(initRaceRes.status, 201);
    assert.equal(initRaceRes.headers.get('cache-control'), 'no-store');

    const raceWs = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/race-room/ws`);
    const raceInitRaw = await nextWsMessage(raceWs);
    assert.equal(parseJsonString(wsFrameSchema, raceInitRaw).type, 'room-snapshot');

    const raceReplies: string[] = [];
    const twoReplies = new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('race WS replies timeout')), 5_000);
      const onMsg = (ev: MessageEvent) => {
        raceReplies.push(typeof ev.data === 'string' ? ev.data : String(ev.data));
        if (raceReplies.length === 2) {
          clearTimeout(timer);
          raceWs.removeEventListener('message', onMsg);
          resolve();
        }
      };
      raceWs.addEventListener('message', onMsg);
    });
    raceWs.send(JSON.stringify({ type: 'join', playerName: 'Alice' }));
    raceWs.send(JSON.stringify({ type: 'join', playerName: 'Bob' }));
    await twoReplies;
    await closeWsAndWait(raceWs, 1000, 'race done');

    const raceReplySchema = v.object({
      type: v.string(),
      status: v.optional(v.number()),
    });
    const parsedRaceReplies = raceReplies.map((raw) => parseJsonString(raceReplySchema, raw));
    assert.equal(
      parsedRaceReplies.filter((m) => m.type === 'seat-joined').length,
      1,
      `Expected exactly 1 seat-joined from concurrent WS joins, got ${JSON.stringify(parsedRaceReplies)}`,
    );
    assert.equal(
      parsedRaceReplies.filter((m) => m.type === 'room-error' && m.status === 409).length,
      1,
      `Expected exactly 1 409 room-error from concurrent WS joins, got ${JSON.stringify(parsedRaceReplies)}`,
    );
    const raceSnapRes = await fetch(`${baseUrl}/api/rooms/race-room`);
    assert.equal(raceSnapRes.status, 200);
    const raceSnap = v.parse(roomSnapshotSchema, await raceSnapRes.json());
    assert.equal(raceSnap.seats.length, 1);

    // Two independent WebSockets racing concurrently for the final open seat in a 2P room:
    // exactly 1 succeeds with a seat token and exactly 1 fails cleanly (409) with zero corruption.
    const initFinalRaceRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 'final-seat-race-seed', maxPlayers: 2 }),
    });
    assert.equal(initFinalRaceRes.status, 201);
    assert.equal(initFinalRaceRes.headers.get('cache-control'), 'no-store');

    const hostJoinRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ type: 'join', playerName: 'HostSeat0' }),
    });
    assert.equal(hostJoinRes.status, 200);
    const hostSeat0Auth = v.parse(roomJoinResponseSchema, await hostJoinRes.json());
    assert.equal(hostSeat0Auth.seatIndex, 0);
    assert.equal(hostSeat0Auth.snapshot.seats.length, 1);

    const wsA = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`);
    const wsB = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`);
    const [wsAInitRaw, wsBInitRaw] = await Promise.all([nextWsMessage(wsA), nextWsMessage(wsB)]);
    assert.equal(parseJsonString(wsFrameSchema, wsAInitRaw).snapshot.seats.length, 1);
    assert.equal(parseJsonString(wsFrameSchema, wsBInitRaw).snapshot.seats.length, 1);

    const isTerminalJoinReply = (raw: string): boolean => {
      const msgType = parseJsonString(wsTypeOnlySchema, raw).type;
      return msgType === 'seat-joined' || msgType === 'room-error';
    };
    const replyAPromise = collectWsUntil(wsA, isTerminalJoinReply);
    const replyBPromise = collectWsUntil(wsB, isTerminalJoinReply);

    // Fire both joins simultaneously across two independent WebSockets for the 1 remaining seat
    wsA.send(JSON.stringify({ type: 'join', playerName: 'RacerA' }));
    wsB.send(JSON.stringify({ type: 'join', playerName: 'RacerB' }));

    const [resA, resB] = await Promise.all([replyAPromise, replyBPromise]);
    const contenders = [
      { label: 'RacerA', ws: wsA, result: resA },
      { label: 'RacerB', ws: wsB, result: resB },
    ] as const;

    const winners = contenders.filter(
      (c) => parseJsonString(wsTypeOnlySchema, c.result.matched).type === 'seat-joined',
    );
    const losers = contenders.filter(
      (c) => parseJsonString(wsTypeOnlySchema, c.result.matched).type === 'room-error',
    );
    assert.equal(
      winners.length,
      1,
      `Expected exactly 1 seat-joined winner across concurrent sockets, got A=${resA.matched} B=${resB.matched}`,
    );
    assert.equal(
      losers.length,
      1,
      `Expected exactly 1 room-error loser across concurrent sockets, got A=${resA.matched} B=${resB.matched}`,
    );

    const winner = winners[0];
    const loser = losers[0];
    assert.ok(winner !== undefined && loser !== undefined);
    const winnerFrame = parseJsonString(wsSeatJoinedFrameSchema, winner.result.matched);
    const loserFrame = parseJsonString(wsErrorFrameSchema, loser.result.matched);
    assert.equal(winnerFrame.seatIndex, 1);
    assert.equal(winnerFrame.snapshot.seats.length, 2);
    assert.notEqual(winnerFrame.seatToken, hostSeat0Auth.seatToken);
    assert.equal(loserFrame.status, 409);

    // Loser must never receive winner's or host's seat token in any frame (including snapshots)
    for (const rawFrame of loser.result.all) {
      assert.ok(
        !rawFrame.includes(winnerFrame.seatToken) && !rawFrame.includes(hostSeat0Auth.seatToken),
        'Concurrent WS race leaked seatToken to losing socket',
      );
    }

    // Persisted room state has exactly 2 seats: HostSeat0 (seat 0) + winning racer (seat 1)
    const finalRaceSnapRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room`);
    assert.equal(finalRaceSnapRes.status, 200);
    const finalRaceSnapRaw = await finalRaceSnapRes.text();
    assert.ok(
      !finalRaceSnapRaw.includes(winnerFrame.seatToken) &&
        !finalRaceSnapRaw.includes(hostSeat0Auth.seatToken),
      'Concurrent WS race leaked seatToken into room snapshot',
    );
    const finalRaceSnap = parseJsonString(roomSnapshotSchema, finalRaceSnapRaw);
    assert.equal(finalRaceSnap.seats.length, 2);
    assert.deepEqual(
      finalRaceSnap.seats.map((s) => ({ seatIndex: s.seatIndex, playerName: s.playerName })),
      [
        { seatIndex: 0, playerName: 'HostSeat0' },
        { seatIndex: 1, playerName: winner.label },
      ],
    );

    // Loser socket remains an unauthenticated spectator (401), while winner socket can act as seat 1
    const loserActionPromise = nextWsMessage(loser.ws);
    loser.ws.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 1,
        action: { type: 'step-move' },
      }),
    );
    const loserActionErr = parseJsonString(wsErrorFrameSchema, await loserActionPromise);
    assert.equal(loserActionErr.status, 401);

    const winnerActPromise = nextWsMessage(winner.ws);
    const loserBroadcastPromise = nextWsMessage(loser.ws);
    winner.ws.send(
      JSON.stringify({
        type: 'submit-action',
        seatIndex: 1,
        action: { type: 'step-move' },
      }),
    );
    const [winnerActRaw, loserBroadcastRaw] = await Promise.all([
      winnerActPromise,
      loserBroadcastPromise,
    ]);
    assert.equal(parseJsonString(wsFrameSchema, winnerActRaw).snapshot.actionSeq, 1);
    assert.equal(parseJsonString(wsFrameSchema, loserBroadcastRaw).snapshot.actionSeq, 1);

    await Promise.all([
      closeWsAndWait(wsA, 1000, 'final race done'),
      closeWsAndWait(wsB, 1000, 'final race done'),
    ]);
    await waitForRoomAfterWsClose(baseUrl, 'final-seat-race-room', [wsA, wsB], 1);

    // Negative HTTP room paths: malformed JSON bodies (400) and invalid / path-traversal room IDs (400/404)
    const [badInitJsonRes, badEventJsonRes] = await Promise.all([
      fetch(`${baseUrl}/api/rooms/bad-json-room`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: '{not-valid-json',
      }),
      fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: '{not-valid-json',
      }),
    ]);
    assert.equal(badInitJsonRes.status, 400);
    assert.equal(badInitJsonRes.headers.get('cache-control'), 'no-store');
    v.parse(errorBodySchema, await badInitJsonRes.json());
    assert.equal(badEventJsonRes.status, 400);
    assert.equal(badEventJsonRes.headers.get('cache-control'), 'no-store');
    v.parse(errorBodySchema, await badEventJsonRes.json());

    const invalidRoomIdPaths = [
      '/api/rooms/..%2F..%2Fetc',
      '/api/rooms/a..b',
      '/api/rooms/room%2Fsub',
      '/api/rooms/bad%20room!',
      '/api/rooms/%E0%A4%A',
      `/api/rooms/${'r'.repeat(65)}`,
    ] as const;
    const invalidRoomIdResults = await Promise.all(
      invalidRoomIdPaths.map(async (badPath) => {
        const res = await fetch(`${baseUrl}${badPath}`);
        return {
          badPath,
          status: res.status,
          cacheControl: res.headers.get('cache-control'),
        };
      }),
    );
    for (const { badPath, status, cacheControl } of invalidRoomIdResults) {
      assert.equal(
        status,
        400,
        `Expected 400 for invalid/traversal room path ${badPath}, got ${String(status)}`,
      );
      assert.equal(cacheControl, 'no-store');
    }

    const postTraversalRoomRes = await fetch(`${baseUrl}/api/rooms/..%2Fescape`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ seed: 's1', maxPlayers: 2 }),
    });
    assert.equal(postTraversalRoomRes.status, 400);
    assert.equal(postTraversalRoomRes.headers.get('cache-control'), 'no-store');

    const invalidRoomRouteResults = await Promise.all(
      [
        '/api/rooms/%2e%2e',
        '/api/rooms/',
        '/api/rooms/smoke-room/events/extra',
        '/api/rooms/smoke-room/unknown',
      ].map(async (badPath) => ({
        badPath,
        res: await fetch(`${baseUrl}${badPath}`),
      })),
    );
    for (const { badPath, res } of invalidRoomRouteResults) {
      assert.equal(
        res.status,
        404,
        `Expected 404 for invalid room route ${badPath}, got ${String(res.status)}`,
      );
    }

    const finalLogs = logs.join('');
    assert.ok(
      !finalLogs.includes('Invalid WebSocket close code'),
      `Unexpected WebSocket close error in workerd logs:\n${finalLogs}`,
    );
    assert.ok(
      !finalLogs.includes(hostSeat0Auth.seatToken) && !finalLogs.includes(winnerFrame.seatToken),
      'Concurrent WS race seat token leaked into workerd logs',
    );

    const unknownApi = await fetch(`${baseUrl}/api/does-not-exist`);
    assert.equal(unknownApi.status, 404);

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
