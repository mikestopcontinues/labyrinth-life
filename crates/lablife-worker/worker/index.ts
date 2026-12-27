/**
 * Thin Cloudflare Workers entrypoint delegating deck generation, replay validation,
 * model manifest resolution, and GameRoom state transitions to `crates/lablife-worker`
 * Rust WASM (`wasm-bindgen --target web`) while binding D1 (`DB`), R2 (`MODELS_BUCKET`),
 * SQLite-backed Durable Objects (`GAME_ROOM`), and Playtest SPA Static Assets (`ASSETS`).
 */
import { DurableObject } from 'cloudflare:workers';
import {
  apply_room_meta_event_json,
  compute_canonical_spec_hash,
  compute_deck_etag,
  create_room_meta_json,
  generate_canonical_deck,
  initSync,
  list_models_json,
  resolve_model_entry_json,
  validate_replay,
  validate_room_id_wasm,
  worker_max_replay_bytes,
  worker_ruleset_schema_version,
} from '../pkg/lablife_worker.js';
import wasmModule from '../pkg/lablife_worker_bg.wasm';
import {
  IMMUTABLE_CACHE_CONTROL,
  REVALIDATE_CACHE_CONTROL,
  checkIfNoneMatch,
  decodeSegment,
  isImmutableModelId,
  isSendableWebSocketCloseCode,
  jsonResponse,
  methodNotAllowed,
  notModifiedResponse,
  parseWasmError,
  rawJsonResponse,
  readBoundedText,
  replayEtag,
} from './http.js';

// Instantiate precompiled WebAssembly.Module once at isolate startup (zero per-request cost).
initSync({ module: wasmModule });

const MAX_ROOM_BODY_BYTES = 16 * 1024;
const DEFAULT_ROOM_EVENTS_LIMIT = 500;
const MAX_ROOM_EVENTS_LIMIT = 2000;

export interface RoomSeat {
  seatIndex: number;
  playerName: string;
  connected: boolean;
}

export interface RoomSnapshot {
  roomId: string;
  seed: string;
  maxPlayers: number;
  seats: RoomSeat[];
  actionSeq: number;
}

export interface RoomRpcResult {
  ok: boolean;
  status: number;
  snapshot?: RoomSnapshot;
  error?: string;
}

export interface RoomEventsRpcResult {
  ok: boolean;
  status: number;
  bodyJson?: string;
  error?: string;
}

type RoomMetaRow = {
  room_id: string;
  seed: string;
  max_players: number;
  seats_json: string;
  action_seq: number;
};

type RoomActionRow = {
  seq: number;
  seat_index: number;
  action_json: string;
};

type RoomMutation =
  | {
      readonly kind: 'seats-updated';
      readonly seatsJson: string;
      readonly snapshot: RoomSnapshot;
    }
  | {
      readonly kind: 'action-appended';
      readonly action: {
        readonly seq: number;
        readonly seatIndex: number;
        readonly actionJson: string;
      };
      readonly snapshot: RoomSnapshot;
    };

interface DeckRow {
  readonly seed: string;
  readonly spec_hash: string;
  readonly powers_json: string;
  readonly max_delta: number;
  readonly span_value: number;
  readonly exit_value: number;
  readonly power_value_delta: number;
  readonly cards_json: string;
}

interface ReplayRow {
  readonly id: string;
  readonly replay_json: string;
  readonly created_at: string;
}

interface ReplayIdRow {
  readonly id: string;
}

interface ResolvedModelEntry {
  readonly id: string;
  readonly r2Key: string;
  readonly sha256: string;
  readonly format: string;
  readonly status: string;
}

export class GameRoom extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    void ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS room_meta (
          id INTEGER PRIMARY KEY CHECK (id = 1),
          room_id TEXT NOT NULL,
          seed TEXT NOT NULL,
          max_players INTEGER NOT NULL,
          seats_json TEXT NOT NULL,
          action_seq INTEGER NOT NULL
        )
      `);
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS room_actions (
          seq INTEGER PRIMARY KEY,
          seat_index INTEGER NOT NULL,
          action_json TEXT NOT NULL
        )
      `);
    });
  }

  private loadMeta(): RoomMetaRow | null {
    const rows = this.ctx.storage.sql
      .exec<RoomMetaRow>(
        'SELECT room_id, seed, max_players, seats_json, action_seq FROM room_meta WHERE id = 1',
      )
      .toArray();
    return rows[0] ?? null;
  }

  private broadcastSnapshot(snapshot: RoomSnapshot): void {
    const frame = JSON.stringify({ type: 'room-snapshot', snapshot });
    for (const ws of this.ctx.getWebSockets()) {
      try {
        ws.send(frame);
      } catch {
        try {
          ws.close(1011, 'broadcast failed');
        } catch {
          // Ignore already-closed sockets
        }
      }
    }
  }

  initRoom(roomId: string, seed: string, maxPlayers: number): RoomRpcResult {
    if (this.loadMeta() !== null) {
      return { ok: false, status: 409, error: `Room '${roomId}' is already initialized` };
    }
    try {
      const snapshot = JSON.parse(
        create_room_meta_json(roomId, seed, maxPlayers),
      ) as RoomSnapshot;
      this.ctx.storage.sql.exec(
        'INSERT INTO room_meta (id, room_id, seed, max_players, seats_json, action_seq) VALUES (1, ?, ?, ?, ?, ?)',
        snapshot.roomId,
        snapshot.seed,
        snapshot.maxPlayers,
        '[]',
        0,
      );
      this.broadcastSnapshot(snapshot);
      return { ok: true, status: 201, snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  getSnapshot(): RoomRpcResult {
    const meta = this.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    try {
      const snapshot: RoomSnapshot = {
        roomId: meta.room_id,
        seed: meta.seed,
        maxPlayers: meta.max_players,
        seats: JSON.parse(meta.seats_json) as RoomSeat[],
        actionSeq: meta.action_seq,
      };
      return { ok: true, status: 200, snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  applyEvent(eventJson: string): RoomRpcResult {
    const meta = this.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    try {
      const mutation = JSON.parse(
        apply_room_meta_event_json(
          meta.room_id,
          meta.seed,
          meta.max_players,
          meta.seats_json,
          BigInt(meta.action_seq),
          eventJson,
        ),
      ) as RoomMutation;

      // Persist atomically to SQLite FIRST before broadcasting to connected clients.
      this.ctx.storage.transactionSync(() => {
        if (mutation.kind === 'seats-updated') {
          this.ctx.storage.sql.exec(
            'UPDATE room_meta SET seats_json = ? WHERE id = 1',
            mutation.seatsJson,
          );
        } else {
          this.ctx.storage.sql.exec(
            'INSERT INTO room_actions (seq, seat_index, action_json) VALUES (?, ?, ?)',
            mutation.action.seq,
            mutation.action.seatIndex,
            mutation.action.actionJson,
          );
          this.ctx.storage.sql.exec(
            'UPDATE room_meta SET action_seq = ? WHERE id = 1',
            mutation.action.seq,
          );
        }
      });

      this.broadcastSnapshot(mutation.snapshot);
      return { ok: true, status: 200, snapshot: mutation.snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  listEvents(afterSeq = 0, limit = DEFAULT_ROOM_EVENTS_LIMIT): RoomEventsRpcResult {
    if (!Number.isSafeInteger(afterSeq) || afterSeq < 0) {
      return { ok: false, status: 400, error: 'afterSeq must be a non-negative integer' };
    }
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_ROOM_EVENTS_LIMIT) {
      return {
        ok: false,
        status: 400,
        error: `limit must be an integer between 1 and ${String(MAX_ROOM_EVENTS_LIMIT)}`,
      };
    }
    const meta = this.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const rows = this.ctx.storage.sql
      .exec<RoomActionRow>(
        'SELECT seq, seat_index, action_json FROM room_actions WHERE seq > ? ORDER BY seq ASC LIMIT ?',
        afterSeq,
        limit + 1,
      )
      .toArray();
    const hasMore = rows.length > limit;
    const pageRows = hasMore ? rows.slice(0, limit) : rows;
    const parts = pageRows.map(
      (row) =>
        `{"seq":${String(row.seq)},"seatIndex":${String(row.seat_index)},"action":${row.action_json}}`,
    );
    const bodyJson =
      `{"roomId":${JSON.stringify(meta.room_id)},` +
      `"actionSeq":${String(meta.action_seq)},` +
      `"hasMore":${hasMore ? 'true' : 'false'},` +
      `"actions":[${parts.join(',')}]}`;
    return { ok: true, status: 200, bodyJson };
  }

  override async fetch(request: Request): Promise<Response> {
    if (request.headers.get('Upgrade')?.toLowerCase() !== 'websocket') {
      return jsonResponse({ error: 'Expected WebSocket upgrade' }, 426);
    }
    const pair = new WebSocketPair();
    const client = pair[0];
    const server = pair[1];
    this.ctx.acceptWebSocket(server);
    const snap = this.getSnapshot();
    if (snap.ok) {
      try {
        server.send(JSON.stringify({ type: 'room-snapshot', snapshot: snap.snapshot }));
      } catch {
        try {
          server.close(1011, 'initial snapshot send failed');
        } catch {
          // Ignore already-closed sockets
        }
      }
    }
    return new Response(null, { status: 101, webSocket: client });
  }

  override async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const exceedsCap =
      typeof message === 'string'
        ? message.length > MAX_ROOM_BODY_BYTES ||
          new TextEncoder().encode(message).byteLength > MAX_ROOM_BODY_BYTES
        : message.byteLength > MAX_ROOM_BODY_BYTES;
    if (exceedsCap) {
      try {
        ws.send(
          JSON.stringify({
            type: 'room-error',
            status: 413,
            error: `Room message exceeds maximum size of ${MAX_ROOM_BODY_BYTES} bytes`,
          }),
        );
      } catch {
        // Ignore already-closed sockets
      }
      return;
    }
    const text = typeof message === 'string' ? message : new TextDecoder().decode(message);
    const outcome = this.applyEvent(text);
    if (!outcome.ok) {
      try {
        ws.send(JSON.stringify({ type: 'room-error', status: outcome.status, error: outcome.error }));
      } catch {
        // Ignore already-closed sockets
      }
    }
  }

  override async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    try {
      if (isSendableWebSocketCloseCode(code)) {
        ws.close(code, reason);
      } else {
        ws.close();
      }
    } catch {
      try {
        ws.close();
      } catch {
        // Ignore already-closed sockets
      }
    }
  }
}

async function handleRoomRoute(
  request: Request,
  url: URL,
  env: Env,
  subpath: string,
): Promise<Response> {
  const parts = subpath.split('/').filter((segment) => segment.length > 0);
  const rawRoomId = parts[0];
  if (!rawRoomId || parts.length > 2) {
    return jsonResponse({ error: 'Invalid room route' }, 404);
  }
  const decodedRoomId = decodeSegment(rawRoomId);
  if (decodedRoomId === null) {
    return jsonResponse({ error: 'Malformed room id encoding' }, 400);
  }
  const roomId = validate_room_id_wasm(decodedRoomId);
  const stub = env.GAME_ROOM.getByName(roomId);
  const action = parts[1];

  if (action === undefined) {
    if (request.method === 'GET') {
      const snap = await stub.getSnapshot();
      return snap.ok
        ? jsonResponse(snap.snapshot, snap.status)
        : jsonResponse({ error: snap.error }, snap.status);
    }
    if (request.method === 'POST') {
      const rawBody = await readBoundedText(request, MAX_ROOM_BODY_BYTES);
      if (rawBody === null) {
        return jsonResponse({ error: 'Room init payload exceeds size limit' }, 413);
      }
      let parsed: unknown;
      try {
        parsed = JSON.parse(rawBody);
      } catch {
        return jsonResponse({ error: 'Invalid JSON body for room initialization' }, 400);
      }
      if (
        typeof parsed !== 'object' ||
        parsed === null ||
        !('seed' in parsed) ||
        typeof parsed.seed !== 'string' ||
        !('maxPlayers' in parsed) ||
        typeof parsed.maxPlayers !== 'number' ||
        !Number.isInteger(parsed.maxPlayers) ||
        parsed.maxPlayers < 0 ||
        parsed.maxPlayers > 255
      ) {
        return jsonResponse(
          { error: 'Room init requires { seed: string, maxPlayers: integer }' },
          400,
        );
      }
      const created = await stub.initRoom(roomId, parsed.seed, parsed.maxPlayers);
      return created.ok
        ? jsonResponse(created.snapshot, created.status)
        : jsonResponse({ error: created.error }, created.status);
    }
    return methodNotAllowed('GET, POST');
  }

  if (action === 'events') {
    if (request.method === 'GET') {
      const afterSeqRaw = url.searchParams.get('afterSeq');
      let afterSeq = 0;
      if (afterSeqRaw !== null) {
        const trimmed = afterSeqRaw.trim();
        afterSeq = trimmed.length > 0 ? Number(trimmed) : Number.NaN;
        if (!Number.isSafeInteger(afterSeq) || afterSeq < 0) {
          return jsonResponse({ error: 'afterSeq must be a non-negative integer' }, 400);
        }
      }
      const limitRaw = url.searchParams.get('limit');
      let limit = DEFAULT_ROOM_EVENTS_LIMIT;
      if (limitRaw !== null) {
        const trimmed = limitRaw.trim();
        limit = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
        if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_ROOM_EVENTS_LIMIT) {
          return jsonResponse(
            { error: `limit must be an integer between 1 and ${String(MAX_ROOM_EVENTS_LIMIT)}` },
            400,
          );
        }
      }
      const listed = await stub.listEvents(afterSeq, limit);
      return listed.ok && listed.bodyJson !== undefined
        ? rawJsonResponse(listed.bodyJson, listed.status)
        : jsonResponse({ error: listed.error }, listed.status);
    }
    if (request.method === 'POST') {
      const rawBody = await readBoundedText(request, MAX_ROOM_BODY_BYTES);
      if (rawBody === null) {
        return jsonResponse({ error: 'Room event payload exceeds size limit' }, 413);
      }
      const applied = await stub.applyEvent(rawBody);
      return applied.ok
        ? jsonResponse(applied.snapshot, applied.status)
        : jsonResponse({ error: applied.error }, applied.status);
    }
    return methodNotAllowed('GET, POST');
  }

  if (action === 'ws') {
    if (request.method !== 'GET') {
      return methodNotAllowed('GET');
    }
    return stub.fetch(request);
  }

  return jsonResponse({ error: `Unknown room action: ${action}` }, 404);
}

export default {
  async fetch(request: Request, env: Env, _ctx: ExecutionContext): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname.replace(/\/$/, '') || '/';

    if (!path.startsWith('/api/')) {
      return env.ASSETS.fetch(request);
    }

    try {
      if (path === '/api/health') {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        return jsonResponse({
          ok: true,
          service: 'lablife-worker',
          rulesetSchemaVersion: worker_ruleset_schema_version(),
        });
      }

      if (path === '/api/decks') {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const { results } = await env.DB.prepare(
          'SELECT seed, spec_hash AS specHash, max_delta AS maxDelta, power_value_delta AS powerValueDelta, created_at AS createdAt FROM engine_deck ORDER BY id DESC LIMIT 200',
        ).all();
        return jsonResponse({ decks: results ?? [] });
      }

      if (path.startsWith('/api/decks/')) {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const decoded = decodeSegment(path.slice('/api/decks/'.length));
        if (decoded === null) {
          return jsonResponse({ error: 'Malformed deck seed encoding' }, 400);
        }
        const seed = decoded.trim();
        const specHash = compute_canonical_spec_hash(seed);
        const etag = compute_deck_etag(seed);
        const inm = checkIfNoneMatch(request.headers.get('if-none-match'), etag);
        if (inm === 'match' || inm === 'wildcard') {
          return notModifiedResponse(etag, REVALIDATE_CACHE_CONTROL);
        }

        const existing = await env.DB.prepare(
          'SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1',
        )
          .bind(seed, specHash)
          .first<DeckRow>();

        if (existing) {
          const body =
            `{"seed":${JSON.stringify(existing.seed)},` +
            `"specHash":${JSON.stringify(existing.spec_hash)},` +
            `"powers":${existing.powers_json},` +
            `"config":{"maxDelta":${JSON.stringify(existing.max_delta)},"maxTries":10,"spanValue":${JSON.stringify(existing.span_value)},"exitValue":${JSON.stringify(existing.exit_value)}},` +
            `"cards":${existing.cards_json},` +
            `"powerValueDelta":${JSON.stringify(existing.power_value_delta)},` +
            `"source":"store"}`;
          return rawJsonResponse(body, 200, {
            ETag: etag,
            'Cache-Control': REVALIDATE_CACHE_CONTROL,
          });
        }

        const generated = generate_canonical_deck(seed);
        let responseJson: string;
        try {
          const generatedSeed = generated.seed;
          const generatedSpecHash = generated.specHash;
          const powersJson = generated.takePowersJson();
          const cardsJson = generated.takeCardsJson();
          responseJson = generated.takeResponseJson();
          await env.DB.prepare(
            'INSERT OR IGNORE INTO engine_deck (seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
          )
            .bind(
              generatedSeed,
              generatedSpecHash,
              powersJson,
              generated.maxDelta,
              generated.spanValue,
              generated.exitValue,
              generated.powerValueDelta,
              cardsJson,
              new Date().toISOString(),
            )
            .run();
        } finally {
          generated.free();
        }
        return rawJsonResponse(responseJson, 200, {
          ETag: etag,
          'Cache-Control': REVALIDATE_CACHE_CONTROL,
        });
      }

      if (path === '/api/models') {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        return rawJsonResponse(list_models_json(), 200);
      }

      if (path.startsWith('/api/models/')) {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const modelId = decodeSegment(path.slice('/api/models/'.length));
        if (modelId === null) {
          return jsonResponse({ error: 'Malformed model id encoding' }, 400);
        }
        const entry = JSON.parse(resolve_model_entry_json(modelId)) as ResolvedModelEntry;
        const etag = `"${entry.sha256}"`;
        const cacheControl = isImmutableModelId(modelId)
          ? IMMUTABLE_CACHE_CONTROL
          : REVALIDATE_CACHE_CONTROL;
        const inm = checkIfNoneMatch(request.headers.get('if-none-match'), etag);
        if (inm === 'match' || inm === 'wildcard') {
          const head = await env.MODELS_BUCKET.head(entry.r2Key);
          if (!head) {
            return jsonResponse({ error: `Model weights missing in R2 for '${entry.id}'` }, 404);
          }
          return notModifiedResponse(etag, cacheControl, { 'X-Model-Sha256': entry.sha256 });
        }
        const obj = await env.MODELS_BUCKET.get(entry.r2Key);
        if (!obj) {
          return jsonResponse({ error: `Model weights missing in R2 for '${entry.id}'` }, 404);
        }
        const headers = new Headers();
        obj.writeHttpMetadata(headers);
        headers.set('ETag', etag);
        headers.set('X-Model-Sha256', entry.sha256);
        headers.set('Cache-Control', cacheControl);
        if (!headers.has('Content-Type')) {
          headers.set('Content-Type', 'application/octet-stream');
        }
        return new Response(obj.body, { status: 200, headers });
      }

      if (path === '/api/replays') {
        if (request.method !== 'POST') return methodNotAllowed('POST');
        const maxBytes = worker_max_replay_bytes();
        const rawText = await readBoundedText(request, maxBytes);
        if (rawText === null) {
          return jsonResponse({ error: `Replay exceeds maximum size of ${maxBytes} bytes` }, 413);
        }
        const validated = validate_replay(rawText);
        let id: string;
        let rulesetSchemaVersion: number;
        let actionCount: number;
        try {
          id = validated.id;
          const seed = validated.seed;
          rulesetSchemaVersion = validated.rulesetSchemaVersion;
          const playerCount = validated.playerCount;
          actionCount = validated.actionCount;
          const canonicalJson = validated.takeCanonicalJson();
          await env.DB.prepare(
            'INSERT OR IGNORE INTO game_replay (id, seed, ruleset_schema_version, player_count, action_count, replay_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)',
          )
            .bind(
              id,
              seed,
              rulesetSchemaVersion,
              playerCount,
              actionCount,
              canonicalJson,
              new Date().toISOString(),
            )
            .run();
        } finally {
          validated.free();
        }
        return jsonResponse({ id, rulesetSchemaVersion, actionCount }, 201);
      }

      if (path.startsWith('/api/replays/')) {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const replayId = decodeSegment(path.slice('/api/replays/'.length));
        if (replayId === null || !replayId || replayId.includes('/') || replayId.includes('..')) {
          return jsonResponse({ error: 'Invalid replay id' }, 400);
        }
        const candidateEtag = replayEtag(replayId);
        const inm = checkIfNoneMatch(request.headers.get('if-none-match'), candidateEtag);
        if (inm === 'match' || inm === 'wildcard') {
          const found = await env.DB.prepare('SELECT id FROM game_replay WHERE id = ? LIMIT 1')
            .bind(replayId)
            .first<ReplayIdRow>();
          if (!found) {
            return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
          }
          return notModifiedResponse(replayEtag(found.id), IMMUTABLE_CACHE_CONTROL);
        }

        const row = await env.DB.prepare(
          'SELECT id, replay_json, created_at FROM game_replay WHERE id = ? LIMIT 1',
        )
          .bind(replayId)
          .first<ReplayRow>();
        if (!row) {
          return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
        }
        const body =
          `{"id":${JSON.stringify(row.id)},` +
          `"createdAt":${JSON.stringify(row.created_at)},` +
          `"replay":${row.replay_json}}`;
        return rawJsonResponse(body, 200, {
          ETag: replayEtag(row.id),
          'Cache-Control': IMMUTABLE_CACHE_CONTROL,
        });
      }

      if (path.startsWith('/api/rooms/')) {
        return await handleRoomRoute(request, url, env, path.slice('/api/rooms/'.length));
      }

      return jsonResponse({ error: `Route not found: ${path}` }, 404);
    } catch (err) {
      const { status, error } = parseWasmError(err);
      console.error(
        JSON.stringify({
          event: 'worker_error',
          method: request.method,
          path,
          status,
          error,
        }),
      );
      return jsonResponse({ error }, status);
    }
  },
} satisfies ExportedHandler<Env>;
