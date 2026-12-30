import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, beforeEach, describe, expect, test } from 'vitest';
import {
  initSync as initEngineWasmSync,
  WasmSoloSession,
} from '../../../packages/engine/dist-wasm/lablife_wasm.js';
import {
  default_deck_max_tries,
  initSync,
  is_immutable_model_id,
  list_models_json,
  worker_max_replay_bytes,
  worker_ruleset_schema_version,
} from '../pkg/lablife_worker.js';
import { MAX_FEEDBACK_BODY_BYTES, type PlaytestFeedbackRow } from './feedback.js';
import type { RoomEventsRpcResult, RoomRpcResult, RoomSnapshot } from './gameRoom.js';
import {
  IMMUTABLE_CACHE_CONTROL,
  MAX_ROOM_BODY_BYTES,
  REVALIDATE_CACHE_CONTROL,
} from './http.js';
import { handleApiRoute } from './routes.js';

interface StoredDeckRecord {
  readonly seed: string;
  readonly spec_hash: string;
  readonly powers_json: string;
  readonly max_delta: number;
  readonly span_value: number;
  readonly exit_value: number;
  readonly power_value_delta: number;
  readonly cards_json: string;
  readonly created_at: string;
}

interface StoredReplayRow {
  readonly id: string;
  replay_json: string;
  readonly created_at: string;
}

interface FakeR2Entry {
  readonly bytes: Uint8Array;
  readonly contentType?: string;
}

interface FakeRoomStubHandlers {
  getSnapshot: (authHeader: string | null, inviteHeader: string | null) => Promise<RoomRpcResult>;
  initRoom: (
    roomId: string,
    seed: string,
    maxPlayers: number,
    targetPoints?: number,
    rulesetJson?: string,
    hostPlayerName?: string,
  ) => Promise<RoomRpcResult>;
  listEvents: (
    afterSeq: number,
    limit: number,
    authHeader: string | null,
    inviteHeader: string | null,
  ) => Promise<RoomEventsRpcResult>;
  applyEvent: (
    eventJson: string,
    authHeader: string | null,
    inviteHeader: string | null,
  ) => Promise<RoomRpcResult>;
  fetch: (request: Request) => Promise<Response>;
}

function createFakeEnv(extraEnv: Record<string, string> = {}) {
  const decks = new Map<string, StoredDeckRecord>();
  const replays = new Map<string, StoredReplayRow>();
  const feedbacks = new Map<string, PlaytestFeedbackRow>();
  const r2Objects = new Map<string, FakeR2Entry>();
  const defaultSnapshot: RoomSnapshot = {
    roomId: 'room-alpha',
    seed: 'seed-1',
    maxPlayers: 3,
    targetPoints: 7,
    ruleset: {},
    seats: [],
    actionSeq: 0,
  };
  const roomCalls = {
    roomIds: [] as string[],
    getSnapshotAuth: [] as [string | null, string | null][],
    listEventsArgs: [] as [number, number, string | null, string | null][],
    applyEventArgs: [] as [string, string | null, string | null][],
    wsRequests: [] as Request[],
  };
  const roomStub: FakeRoomStubHandlers = {
    getSnapshot: (authHeader, inviteHeader) => {
      roomCalls.getSnapshotAuth.push([authHeader, inviteHeader]);
      return Promise.resolve({ ok: true, status: 200, snapshot: defaultSnapshot });
    },
    initRoom: (roomId, seed, maxPlayers, targetPoints, _rulesetJson, hostPlayerName) =>
      Promise.resolve({
        ok: true,
        status: 201,
        snapshot: {
          roomId,
          seed,
          maxPlayers,
          targetPoints: targetPoints ?? 7,
          ruleset: {},
          seats:
            hostPlayerName !== undefined
              ? [{ seatIndex: 0, playerName: hostPlayerName, connected: true }]
              : [],
          actionSeq: 0,
        },
        inviteToken: 'test-invite',
        ...(hostPlayerName !== undefined ? { seatIndex: 0, seatToken: 'host-seat-tok' } : {}),
      }),
    listEvents: (afterSeq, limit, authHeader, inviteHeader) => {
      roomCalls.listEventsArgs.push([afterSeq, limit, authHeader, inviteHeader]);
      return Promise.resolve({
        ok: true,
        status: 200,
        bodyJson: '{"roomId":"room-alpha","actionSeq":0,"hasMore":false,"actions":[]}',
      });
    },
    applyEvent: (eventJson, authHeader, inviteHeader) => {
      roomCalls.applyEventArgs.push([eventJson, authHeader, inviteHeader]);
      return Promise.resolve({ ok: true, status: 200, snapshot: defaultSnapshot });
    },
    fetch: (request) => {
      roomCalls.wsRequests.push(request);
      return Promise.resolve(new Response('ws-delegated', { status: 200 }));
    },
  };

  const db = {
    prepare(sql: string) {
      let params: unknown[] = [];
      const stmt = {
        bind(...args: unknown[]) {
          params = args;
          return stmt;
        },
        first<T = Record<string, unknown>>(): Promise<T | null> {
          if (sql.includes('FROM engine_deck WHERE seed = ? AND spec_hash = ?')) {
            return Promise.resolve(
              (decks.get(`${String(params[0])}\0${String(params[1])}`) ?? null) as T | null,
            );
          }
          if (sql.includes('FROM game_replay WHERE id = ?')) {
            return Promise.resolve((replays.get(String(params[0])) ?? null) as T | null);
          }
          if (sql.includes('FROM playtest_feedback WHERE replay_id = ?')) {
            return Promise.resolve((feedbacks.get(String(params[0])) ?? null) as T | null);
          }
          return Promise.reject(new Error(`Unexpected D1 first() SQL: ${sql}`));
        },
        run() {
          if (sql.includes('INSERT OR IGNORE INTO engine_deck')) {
            const key = `${String(params[0])}\0${String(params[1])}`;
            if (decks.has(key)) return Promise.resolve({ success: true, meta: { changes: 0 } });
            decks.set(key, {
              seed: String(params[0]),
              spec_hash: String(params[1]),
              powers_json: String(params[2]),
              max_delta: Number(params[3]),
              span_value: Number(params[4]),
              exit_value: Number(params[5]),
              power_value_delta: Number(params[6]),
              cards_json: String(params[7]),
              created_at: String(params[8]),
            });
            return Promise.resolve({ success: true, meta: { changes: 1 } });
          }
          if (sql.includes('INSERT OR IGNORE INTO game_replay')) {
            const replayId = String(params[0]);
            if (replays.has(replayId)) {
              return Promise.resolve({ success: true, meta: { changes: 0 } });
            }
            replays.set(replayId, {
              id: replayId,
              replay_json: String(params[5]),
              created_at: String(params[6]),
            });
            return Promise.resolve({ success: true, meta: { changes: 1 } });
          }
          if (sql.includes('INSERT INTO playtest_feedback')) {
            const replayId = String(params[0]);
            feedbacks.set(replayId, {
              replay_id: replayId,
              fun_rating: Number(params[1]),
              tension_rating: Number(params[2]),
              clarity_rating: Number(params[3]),
              notes: String(params[4]),
              ruleset_summary: String(params[5]),
              url_search: String(params[6]),
              updated_at: String(params[7]),
            });
            return Promise.resolve({ success: true, meta: { changes: 1 } });
          }
          return Promise.reject(new Error(`Unexpected D1 run() SQL: ${sql}`));
        },
        all() {
          const results = [...decks.values()].toReversed().map((row) => ({
            seed: row.seed,
            specHash: row.spec_hash,
            maxDelta: row.max_delta,
            powerValueDelta: row.power_value_delta,
            createdAt: row.created_at,
          }));
          return Promise.resolve({ results });
        },
      };
      return stmt;
    },
  };

  const modelsBucket = {
    head: (key: string) => Promise.resolve(r2Objects.has(key) ? { key } : null),
    get: (key: string) => {
      const entry = r2Objects.get(key);
      if (!entry) return Promise.resolve(null);
      return Promise.resolve({
        body: entry.bytes,
        writeHttpMetadata(headers: Headers) {
          if (entry.contentType) headers.set('Content-Type', entry.contentType);
        },
      });
    },
  };

  const env = {
    DB: db as unknown as D1Database,
    MODELS_BUCKET: modelsBucket as unknown as R2Bucket,
    GAME_ROOM: {
      getByName(name: string) {
        roomCalls.roomIds.push(name);
        return roomStub;
      },
    } as unknown as Env['GAME_ROOM'],
    ASSETS: { fetch: () => Promise.resolve(new Response('asset')) } as unknown as Fetcher,
    ...extraEnv,
  } satisfies Env;

  return { env, decks, replays, r2Objects, roomStub, roomCalls };
}

function callRoute(env: Env, urlPath: string, init?: RequestInit): Promise<Response> {
  const url = new URL(`https://example.test${urlPath}`);
  const request = new Request(url, init);
  return handleApiRoute(request, url, env, url.pathname.replace(/\/$/, '') || '/');
}

function makeValidReplayJson(seed: string): string {
  return JSON.stringify({
    rulesetSchemaVersion: worker_ruleset_schema_version(),
    seed,
    playerCount: 3,
    targetPoints: 18,
    ruleset: {
      id: 'v8-kit1-double-crown',
      name: 'Kit #1',
      description: 'Worker route unit test',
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
    },
    actions: [{ type: 'draft-market-card', marketIdx: 0 }],
  });
}

function workerTimingSafeEqual(a: ArrayBuffer | ArrayBufferView, b: ArrayBuffer | ArrayBufferView): boolean {
  const left = a instanceof ArrayBuffer ? new Uint8Array(a) : new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
  const right = b instanceof ArrayBuffer ? new Uint8Array(b) : new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
  if (left.byteLength !== right.byteLength) throw new TypeError('Input buffers must have the same byte length');
  let diff = 0;
  for (let i = 0; i < left.byteLength; i += 1) diff |= (left[i] ?? 0) ^ (right[i] ?? 0);
  return diff === 0;
}

let originalTimingSafeEqual: PropertyDescriptor | undefined;

beforeAll(() => {
  const wasmBytes = readFileSync(new URL('../pkg/lablife_worker_bg.wasm', import.meta.url));
  initSync({ module: wasmBytes });
  const engineWasmBytes = readFileSync(
    new URL('../../../packages/engine/dist-wasm/lablife_wasm_bg.wasm', import.meta.url),
  );
  initEngineWasmSync({ module: engineWasmBytes });
});

beforeEach(() => {
  originalTimingSafeEqual = Object.getOwnPropertyDescriptor(crypto.subtle, 'timingSafeEqual');
  Object.defineProperty(crypto.subtle, 'timingSafeEqual', {
    value: workerTimingSafeEqual,
    configurable: true,
    writable: true,
  });
});

afterEach(() => {
  if (originalTimingSafeEqual !== undefined) {
    Object.defineProperty(crypto.subtle, 'timingSafeEqual', originalTimingSafeEqual);
  } else {
    Reflect.deleteProperty(crypto.subtle, 'timingSafeEqual');
  }
});

describe('worker Rust WASM policy exports', () => {
  test('is_immutable_model_id accepts only positive non-zero version-pinned model IDs', () => {
    expect(is_immutable_model_id('mp.alphazero.v1')).toBe(true);
    expect(is_immutable_model_id('mp.alphazero.v12')).toBe(true);
    expect(is_immutable_model_id('solo.v999')).toBe(true);

    expect(is_immutable_model_id('mp.alphazero.active')).toBe(false);
    expect(is_immutable_model_id('mp.alphazero.v0')).toBe(false);
    expect(is_immutable_model_id('mp.alphazero.v01')).toBe(false);
    expect(is_immutable_model_id('.v1')).toBe(false);
    expect(is_immutable_model_id('   .v1')).toBe(false);
    expect(is_immutable_model_id('v1')).toBe(false);
    expect(is_immutable_model_id('mp.v1beta')).toBe(false);
    expect(is_immutable_model_id('')).toBe(false);
  });

  test('default_deck_max_tries exports the Rust DeckGenerationConfig default', () => {
    expect(default_deck_max_tries()).toBe(10);
  });
});

describe('worker/routes health, decks, models, and replays', () => {
  test('serves /api/health, unknown routes (404), and 405 Method Not Allowed with Allow headers across all sub-routes', async () => {
    const { env } = createFakeEnv();

    const healthRes = await callRoute(env, '/api/health');
    expect(healthRes.status).toBe(200);
    await expect(healthRes.json()).resolves.toEqual({
      ok: true,
      service: 'lablife-worker',
      rulesetSchemaVersion: worker_ruleset_schema_version(),
    });

    const notFoundRes = await callRoute(env, '/api/does-not-exist');
    expect(notFoundRes.status).toBe(404);

    const methodChecks: readonly [string, string, string][] = [
      ['/api/health', 'POST', 'GET'],
      ['/api/decks', 'POST', 'GET'],
      ['/api/decks/seed-1', 'POST', 'GET'],
      ['/api/models', 'POST', 'GET'],
      ['/api/models/mp.alphazero.active', 'DELETE', 'GET'],
      ['/api/replays', 'GET', 'POST'],
      ['/api/replays/rpl-1', 'POST', 'GET'],
      ['/api/replays/rpl-1/feedback', 'DELETE', 'GET, PUT'],
      ['/api/rooms/room-alpha', 'DELETE', 'GET, POST'],
      ['/api/rooms/room-alpha/events', 'PUT', 'GET, POST'],
      ['/api/rooms/room-alpha/ws', 'POST', 'GET'],
    ];

    const methodResults = await Promise.all(
      methodChecks.map(async ([path, method, expectedAllow]) => ({
        path,
        method,
        expectedAllow,
        res: await callRoute(env, path, { method }),
      })),
    );
    for (const { path, method, expectedAllow, res } of methodResults) {
      expect(res.status, `${method} ${path}`).toBe(405);
      expect(res.headers.get('allow'), `${method} ${path} Allow`).toBe(expectedAllow);
      if (path.startsWith('/api/rooms/')) {
        expect(res.headers.get('cache-control')).toBe('no-store');
      }
    }
  });

  test('generates, stores, recalls with Rust-exported maxTries, lists, and validates /api/decks/*', async () => {
    const { env } = createFakeEnv();

    const malformed = await callRoute(env, '/api/decks/%E0%A4%A');
    expect(malformed.status).toBe(400);

    // If-None-Match: * on an uncached deck consults D1 first, generates & persists (200), then returns 304
    const wildcardMiss = await callRoute(env, '/api/decks/wildcard-first-seed', {
      headers: { 'If-None-Match': '*' },
    });
    expect(wildcardMiss.status).toBe(200);
    await expect(wildcardMiss.json<{ source: string }>()).resolves.toMatchObject({
      source: 'generated',
    });
    const wildcardHit = await callRoute(env, '/api/decks/wildcard-first-seed', {
      headers: { 'If-None-Match': '*' },
    });
    expect(wildcardHit.status).toBe(304);

    const genRes = await callRoute(env, '/api/decks/route-unit-seed');
    expect(genRes.status).toBe(200);
    const etag = genRes.headers.get('etag');
    expect(etag).toBeTruthy();
    expect(genRes.headers.get('cache-control')).toBe(REVALIDATE_CACHE_CONTROL);
    const generated = await genRes.json<{
      seed: string;
      specHash: string;
      source: string;
      config: { maxTries: number };
      cards: unknown[];
    }>();
    expect(generated.seed).toBe('route-unit-seed');
    expect(generated.source).toBe('generated');
    expect(generated.config.maxTries).toBe(default_deck_max_tries());
    expect(generated.cards).toHaveLength(120);

    // Second fetch hits D1 store and formats config.maxTries from Rust WASM default_deck_max_tries()
    const cachedRes = await callRoute(env, '/api/decks/route-unit-seed');
    expect(cachedRes.status).toBe(200);
    const cached = await cachedRes.json<typeof generated>();
    expect(cached.source).toBe('store');
    expect(cached.specHash).toBe(generated.specHash);
    expect(cached.config.maxTries).toBe(default_deck_max_tries());

    // Conditional 304 on matching ETag and wildcard
    const notMod = await callRoute(env, '/api/decks/route-unit-seed', {
      headers: { 'If-None-Match': etag! },
    });
    expect(notMod.status).toBe(304);
    expect(notMod.headers.get('etag')).toBe(etag);
    expect(notMod.headers.get('cache-control')).toBe(REVALIDATE_CACHE_CONTROL);

    const listRes = await callRoute(env, '/api/decks');
    expect(listRes.status).toBe(200);
    const listBody = await listRes.json<{ decks: { seed: string }[] }>();
    expect(listBody.decks.map((d) => d.seed)).toEqual(['route-unit-seed', 'wildcard-first-seed']);
  });

  test('enforces mutable vs immutable Cache-Control, ETag, 304 Not Modified, 400, and 404 on /api/models/*', async () => {
    const { env, r2Objects } = createFakeEnv();

    const badEncoding = await callRoute(env, '/api/models/%');
    expect(badEncoding.status).toBe(400);

    const listRes = await callRoute(env, '/api/models');
    expect(listRes.status).toBe(200);
    const manifest = JSON.parse(list_models_json()) as {
      models: { id: string; r2Key: string; sha256: string }[];
    };
    const mutableEntry = manifest.models.find((m) => !is_immutable_model_id(m.id));
    const immutableEntry = manifest.models.find((m) => is_immutable_model_id(m.id));
    expect(mutableEntry).toBeDefined();
    expect(immutableEntry).toBeDefined();

    // Missing in R2 -> 404 for both normal GET and If-None-Match 304 pre-check
    const missGet = await callRoute(env, `/api/models/${mutableEntry!.id}`);
    expect(missGet.status).toBe(404);
    const miss304 = await callRoute(env, `/api/models/${mutableEntry!.id}`, {
      headers: { 'If-None-Match': `"${mutableEntry!.sha256}"` },
    });
    expect(miss304.status).toBe(404);

    // Seed mutable model without explicit R2 Content-Type (defaults to application/octet-stream)
    r2Objects.set(mutableEntry!.r2Key, { bytes: new TextEncoder().encode('mutable-weights') });
    const mutRes = await callRoute(env, `/api/models/${mutableEntry!.id}`);
    expect(mutRes.status).toBe(200);
    expect(mutRes.headers.get('cache-control')).toBe(REVALIDATE_CACHE_CONTROL);
    expect(mutRes.headers.get('etag')).toBe(`"${mutableEntry!.sha256}"`);
    expect(mutRes.headers.get('x-model-sha256')).toBe(mutableEntry!.sha256);
    expect(mutRes.headers.get('content-type')).toBe('application/octet-stream');
    await expect(mutRes.text()).resolves.toBe('mutable-weights');

    const mut304 = await callRoute(env, `/api/models/${mutableEntry!.id}`, {
      headers: { 'If-None-Match': `"${mutableEntry!.sha256}"` },
    });
    expect(mut304.status).toBe(304);
    expect(mut304.headers.get('cache-control')).toBe(REVALIDATE_CACHE_CONTROL);
    expect(mut304.headers.get('x-model-sha256')).toBe(mutableEntry!.sha256);

    // Seed version-pinned immutable model with explicit Content-Type metadata
    r2Objects.set(immutableEntry!.r2Key, {
      bytes: new TextEncoder().encode('pinned-weights'),
      contentType: 'application/x-lablife-model',
    });
    const immRes = await callRoute(env, `/api/models/${immutableEntry!.id}`);
    expect(immRes.status).toBe(200);
    expect(immRes.headers.get('cache-control')).toBe(IMMUTABLE_CACHE_CONTROL);
    expect(immRes.headers.get('etag')).toBe(`"${immutableEntry!.sha256}"`);
    expect(immRes.headers.get('content-type')).toBe('application/x-lablife-model');

    const imm304 = await callRoute(env, `/api/models/${immutableEntry!.id}`, {
      headers: { 'If-None-Match': '*' },
    });
    expect(imm304.status).toBe(304);
    expect(imm304.headers.get('cache-control')).toBe(IMMUTABLE_CACHE_CONTROL);
    expect(imm304.headers.get('x-model-sha256')).toBe(immutableEntry!.sha256);
  });

  test('handles replay creation, 413 cap, idempotency, D1 409 collision, 400 malformed IDs, 404, and 304', async () => {
    const { env, replays } = createFakeEnv();

    // 413 oversized payload
    const tooBig = await callRoute(env, '/api/replays', {
      method: 'POST',
      body: 'x'.repeat(worker_max_replay_bytes() + 16),
    });
    expect(tooBig.status).toBe(413);

    // Create valid replay -> 201
    const payload = makeValidReplayJson('replay-unit-seed');
    const createdRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    expect(createdRes.status).toBe(201);
    const meta = await createdRes.json<{
      id: string;
      rulesetSchemaVersion: number;
      actionCount: number;
    }>();
    expect(meta.id).toMatch(/^rpl-[0-9a-f]{16}$/);
    expect(meta.actionCount).toBe(1);

    // Identical re-POST is idempotent (changes === 0, canonical JSON matches) -> 201
    const dupRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    expect(dupRes.status).toBe(201);

    // Tamper stored replay_json for the same ID to exercise D1 409 Conflict collision branch
    const stored = replays.get(meta.id);
    expect(stored).toBeDefined();
    const originalJson = stored!.replay_json;
    stored!.replay_json = '{"tampered":true}';

    const collisionRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    expect(collisionRes.status).toBe(409);
    await expect(collisionRes.json()).resolves.toEqual({
      error: `Replay id collision for '${meta.id}'`,
    });

    // Restore valid JSON for GET / 304 tests
    stored!.replay_json = originalJson;

    const getRes = await callRoute(env, `/api/replays/${meta.id}`);
    expect(getRes.status).toBe(200);
    const etag = getRes.headers.get('etag');
    expect(etag).toBe(`"${meta.id}"`);
    expect(getRes.headers.get('cache-control')).toBe(IMMUTABLE_CACHE_CONTROL);
    const record = await getRes.json<{ id: string; replay: { seed: string } }>();
    expect(record.id).toBe(meta.id);
    expect(record.replay.seed).toBe('replay-unit-seed');

    const get304 = await callRoute(env, `/api/replays/${meta.id}`, {
      headers: { 'If-None-Match': etag! },
    });
    expect(get304.status).toBe(304);
    expect(get304.headers.get('cache-control')).toBe(IMMUTABLE_CACHE_CONTROL);

    // Malformed & missing replay IDs
    expect((await callRoute(env, '/api/replays/%E0%A4%A')).status).toBe(400);
    expect((await callRoute(env, '/api/replays/bad%2Fid')).status).toBe(400);
    expect((await callRoute(env, '/api/replays/foo..bar')).status).toBe(400);
    expect((await callRoute(env, '/api/replays/rpl-missing')).status).toBe(404);
    expect(
      (
        await callRoute(env, '/api/replays/rpl-missing', {
          headers: { 'If-None-Match': '*' },
        })
      ).status,
    ).toBe(404);
  });

  test('validates, stores, deduplicates, and rejects solo replays via Worker WASM', async () => {
    const { env, replays } = createFakeEnv();
    const session = new WasmSoloSession('routes-solo-seed', 'the-other-you-cross-twin');
    let soloPayload: string;
    try {
      const legal = JSON.parse(session.legal_actions_json(4)) as unknown[];
      expect(legal.length).toBeGreaterThan(0);
      session.apply_action_json(JSON.stringify(legal[0]));
      soloPayload = session.to_replay_json();
    } finally {
      session.free();
    }

    const createdRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: soloPayload,
    });
    expect(createdRes.status).toBe(201);
    const meta = await createdRes.json<{
      id: string;
      rulesetSchemaVersion: number;
      actionCount: number;
    }>();
    expect(meta.id).toMatch(/^srpl-[0-9a-f]{16}$/);
    expect(meta.actionCount).toBe(1);

    const dupRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: soloPayload,
    });
    expect(dupRes.status).toBe(201);

    const stored = replays.get(meta.id);
    expect(stored).toBeDefined();
    stored!.replay_json = '{"tampered":true}';
    const conflictRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: soloPayload,
    });
    expect(conflictRes.status).toBe(409);

    // Syntactically valid SoloAction that is illegal in ChooseLead/opening state -> WASM 400
    const badObj = JSON.parse(soloPayload) as Record<string, unknown>;
    badObj.actions = ['PassSealedPlacement'];
    await expect(
      callRoute(env, '/api/replays', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(badObj),
      }),
    ).rejects.toMatch(/"status":400.*illegal action|illegal action.*"status":400/i);
  });

  test('validates, persists, upserts, and retrieves /api/replays/:id/feedback cleanly', async () => {
    const { env } = createFakeEnv();
    const createdRes = await callRoute(env, '/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: makeValidReplayJson('feedback-unit-seed'),
    });
    const meta = await createdRes.json<{ id: string }>();

    // Invalid replay IDs
    expect((await callRoute(env, '/api/replays/bad%2Fid/feedback')).status).toBe(400);
    expect((await callRoute(env, '/api/replays/a..b/feedback')).status).toBe(400);

    // Missing replay feedback -> 404
    expect((await callRoute(env, `/api/replays/${meta.id}/feedback`)).status).toBe(404);
    expect(
      (
        await callRoute(env, '/api/replays/rpl-does-not-exist/feedback', {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ funRating: 4, tensionRating: 3, clarityRating: 5 }),
        })
      ).status,
    ).toBe(404);

    // Oversize (413) & malformed (400) feedback payloads
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: 'x'.repeat(MAX_FEEDBACK_BODY_BYTES + 8),
        })
      ).status,
    ).toBe(413);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: '{broken',
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({ funRating: 6, tensionRating: 3, clarityRating: 4 }),
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({
            funRating: 4,
            tensionRating: 3,
            clarityRating: 4,
            notes: 123,
          }),
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({ funRating: 4.5, tensionRating: 3, clarityRating: 4 }),
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({ funRating: '5', tensionRating: 3, clarityRating: 4 }),
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({
            funRating: 4,
            tensionRating: 3,
            clarityRating: 4,
            notes: 'a'.repeat(2001),
          }),
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, `/api/replays/${meta.id}/feedback`, {
          method: 'PUT',
          body: JSON.stringify({
            funRating: 4,
            tensionRating: 3,
            clarityRating: 4,
            urlSearch: 'no-qmark',
          }),
        })
      ).status,
    ).toBe(400);

    // Create & retrieve feedback (200, no-store)
    const putRes = await callRoute(env, `/api/replays/${meta.id}/feedback`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        funRating: 5,
        tensionRating: 4,
        clarityRating: 4,
        notes: 'Great ending tension with Open Market.',
        rulesetSummary: 'Kit 1 · 1 custom',
        urlSearch: '?mk=open-3',
      }),
    });
    expect(putRes.status).toBe(200);
    expect(putRes.headers.get('cache-control')).toBe('no-store');
    await expect(putRes.json()).resolves.toMatchObject({
      replayId: meta.id,
      funRating: 5,
      tensionRating: 4,
      clarityRating: 4,
      notes: 'Great ending tension with Open Market.',
      rulesetSummary: 'Kit 1 · 1 custom',
      urlSearch: '?mk=open-3',
    });

    // Upsert updates existing feedback row
    const upsertRes = await callRoute(env, `/api/replays/${meta.id}/feedback`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        funRating: 4,
        tensionRating: 5,
        clarityRating: 3,
        notes: 'Deviance sanctuary needed a second glance.',
      }),
    });
    expect(upsertRes.status).toBe(200);
    const getRes = await callRoute(env, `/api/replays/${meta.id}/feedback`);
    expect(getRes.status).toBe(200);
    await expect(getRes.json()).resolves.toMatchObject({
      replayId: meta.id,
      funRating: 4,
      tensionRating: 5,
      clarityRating: 3,
      notes: 'Deviance sanctuary needed a second glance.',
      rulesetSummary: '',
      urlSearch: '',
    });
  });
});

describe('worker/routes /api/rooms/*', () => {
  test('validates room path segments, malformed URI encoding, init payload, events query params, and delegates WS', async () => {
    const { env, roomStub, roomCalls } = createFakeEnv();

    // Invalid subpaths & malformed URI encoding
    expect((await callRoute(env, '/api/rooms/')).status).toBe(404);
    expect((await callRoute(env, '/api/rooms/room-alpha/events/extra')).status).toBe(404);
    expect((await callRoute(env, '/api/rooms/room-alpha/unknown')).status).toBe(404);
    expect((await callRoute(env, '/api/rooms/%E0%A4%A')).status).toBe(400);

    // GET /api/rooms/:id forwards Authorization & X-Room-Invite headers (ok & error)
    const snapOk = await callRoute(env, '/api/rooms/room-alpha', {
      headers: { 'X-Room-Invite': 'test-invite' },
    });
    expect(snapOk.status).toBe(200);
    expect(snapOk.headers.get('cache-control')).toBe('no-store');
    expect(roomCalls.getSnapshotAuth.at(-1)).toEqual([null, 'test-invite']);

    roomStub.getSnapshot = () =>
      Promise.resolve({ ok: false, status: 404, error: 'Room not initialized' });
    const snapErr = await callRoute(env, '/api/rooms/room-alpha');
    expect(snapErr.status).toBe(404);

    // POST /api/rooms/:id rejects cross-origin Origin with 403 and enforces optional ROOM_CREATE_SECRET
    const badOriginInit = await callRoute(env, '/api/rooms/room-alpha', {
      method: 'POST',
      headers: { Origin: 'https://evil.example' },
      body: JSON.stringify({ seed: 's1', maxPlayers: 3 }),
    });
    expect(badOriginInit.status).toBe(403);

    const { env: gatedEnv } = createFakeEnv({ ROOM_CREATE_SECRET: 'create-secret-xyz' });
    expect(
      (
        await callRoute(gatedEnv, '/api/rooms/room-alpha', {
          method: 'POST',
          body: JSON.stringify({ seed: 's1', maxPlayers: 3 }),
        })
      ).status,
    ).toBe(401);
    expect(
      (
        await callRoute(gatedEnv, '/api/rooms/room-alpha', {
          method: 'POST',
          headers: { 'X-Room-Create-Secret': 'wrong-secret' },
          body: JSON.stringify({ seed: 's1', maxPlayers: 3 }),
        })
      ).status,
    ).toBe(403);
    const gatedOk = await callRoute(gatedEnv, '/api/rooms/room-alpha', {
      method: 'POST',
      headers: { 'X-Room-Create-Secret': 'create-secret-xyz' },
      body: JSON.stringify({ seed: 's1', maxPlayers: 3, playerName: 'Host' }),
    });
    expect(gatedOk.status).toBe(201);
    await expect(gatedOk.json()).resolves.toMatchObject({
      inviteToken: 'test-invite',
      seatIndex: 0,
      seatToken: 'host-seat-tok',
    });

    // POST /api/rooms/:id validation (413, bad JSON, bad schema, 201 ok, 409 error)
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha', {
          method: 'POST',
          body: 'a'.repeat(MAX_ROOM_BODY_BYTES + 1),
        })
      ).status,
    ).toBe(413);
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha', {
          method: 'POST',
          body: '{broken',
        })
      ).status,
    ).toBe(400);
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha', {
          method: 'POST',
          body: JSON.stringify({ seed: 's1', maxPlayers: 300 }),
        })
      ).status,
    ).toBe(400);

    const initOk = await callRoute(env, '/api/rooms/room-alpha', {
      method: 'POST',
      body: JSON.stringify({ seed: 's1', maxPlayers: 3 }),
    });
    expect(initOk.status).toBe(201);
    await expect(initOk.json()).resolves.toMatchObject({ inviteToken: 'test-invite' });

    roomStub.initRoom = () =>
      Promise.resolve({ ok: false, status: 409, error: 'Already exists' });
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha', {
          method: 'POST',
          body: JSON.stringify({ seed: 's1', maxPlayers: 3 }),
        })
      ).status,
    ).toBe(409);

    // GET /api/rooms/:id/events query validation & header passthrough
    expect((await callRoute(env, '/api/rooms/room-alpha/events?afterSeq=-1')).status).toBe(400);
    expect((await callRoute(env, '/api/rooms/room-alpha/events?afterSeq=abc')).status).toBe(400);
    expect((await callRoute(env, '/api/rooms/room-alpha/events?limit=0')).status).toBe(400);
    expect((await callRoute(env, '/api/rooms/room-alpha/events?limit=99999')).status).toBe(400);

    const eventsOk = await callRoute(env, '/api/rooms/room-alpha/events?afterSeq=5&limit=25', {
      headers: { Authorization: 'Bearer tok-secret-123' },
    });
    expect(eventsOk.status).toBe(200);
    expect(roomCalls.listEventsArgs.at(-1)).toEqual([5, 25, 'Bearer tok-secret-123', null]);

    roomStub.listEvents = () =>
      Promise.resolve({ ok: false, status: 404, error: 'Not initialized' });
    expect((await callRoute(env, '/api/rooms/room-alpha/events')).status).toBe(404);

    // POST /api/rooms/:id/events (413, join response with seatToken, action snapshot, error)
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha/events', {
          method: 'POST',
          body: 'z'.repeat(MAX_ROOM_BODY_BYTES + 1),
        })
      ).status,
    ).toBe(413);

    roomStub.applyEvent = () =>
      Promise.resolve({
        ok: true,
        status: 200,
        snapshot: {
          roomId: 'room-alpha',
          seed: 's1',
          maxPlayers: 3,
          targetPoints: 7,
          ruleset: {},
          seats: [{ seatIndex: 0, playerName: 'Ada', connected: true }],
          actionSeq: 0,
        },
        seatIndex: 0,
        seatToken: 'tok-secret-123',
      });
    const joinRes = await callRoute(env, '/api/rooms/room-alpha/events', {
      method: 'POST',
      headers: { 'X-Room-Invite': 'test-invite' },
      body: JSON.stringify({ type: 'join', playerName: 'Ada' }),
    });
    expect(joinRes.status).toBe(200);
    await expect(joinRes.json()).resolves.toMatchObject({
      seatIndex: 0,
      seatToken: 'tok-secret-123',
    });

    roomStub.applyEvent = () =>
      Promise.resolve({
        ok: true,
        status: 200,
        snapshot: {
          roomId: 'room-alpha',
          seed: 's1',
          maxPlayers: 3,
          targetPoints: 7,
          ruleset: {},
          seats: [],
          actionSeq: 1,
        },
      });
    const actRes = await callRoute(env, '/api/rooms/room-alpha/events', {
      method: 'POST',
      headers: { Authorization: 'Bearer tok-secret-123' },
      body: JSON.stringify({ type: 'submit-action', seatIndex: 0, action: { type: 'step-move' } }),
    });
    expect(actRes.status).toBe(200);
    await expect(actRes.json()).resolves.toMatchObject({ actionSeq: 1 });

    roomStub.applyEvent = () => Promise.resolve({ ok: false, status: 403, error: 'Forbidden' });
    expect(
      (
        await callRoute(env, '/api/rooms/room-alpha/events', {
          method: 'POST',
          body: JSON.stringify({ type: 'submit-action', seatIndex: 0, action: {} }),
        })
      ).status,
    ).toBe(403);

    // GET /api/rooms/:id/ws delegates straight to DO stub.fetch
    const wsRes = await callRoute(env, '/api/rooms/room-alpha/ws');
    expect(wsRes.status).toBe(200);
    await expect(wsRes.text()).resolves.toBe('ws-delegated');
    expect(roomCalls.wsRequests).toHaveLength(1);
  });
});
