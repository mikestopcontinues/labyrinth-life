/**
 * Thin Cloudflare Workers entrypoint delegating deck generation, replay validation,
 * model manifest resolution, and GameRoom state transitions to `crates/lablife-worker`
 * Rust WASM (`wasm-bindgen --target web`) while binding D1 (`DB`), R2 (`MODELS_BUCKET`),
 * SQLite-backed Durable Objects (`GAME_ROOM`), and Playtest SPA Static Assets (`ASSETS`).
 */
import { DurableObject } from 'cloudflare:workers';
import {
  apply_room_event_json,
  compute_canonical_spec_hash,
  create_room_state_json,
  generate_canonical_deck_json,
  initSync,
  list_models_json,
  resolve_model_entry_json,
  snapshot_room_state_json,
  validate_replay_json,
  validate_room_id_wasm,
  worker_max_replay_bytes,
  worker_ruleset_schema_version,
} from '../pkg/lablife_worker.js';
import wasmModule from '../pkg/lablife_worker_bg.wasm';

// Instantiate precompiled WebAssembly.Module once at isolate startup (zero per-request cost).
initSync({ module: wasmModule });

const MAX_ROOM_BODY_BYTES = 16 * 1024;

interface StructuredError {
  readonly status: number;
  readonly error: string;
}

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

interface GeneratedDeckPayload {
  readonly seed: string;
  readonly specHash: string;
  readonly powers: readonly string[];
  readonly config: {
    readonly maxDelta: number;
    readonly maxTries: number;
    readonly spanValue: number;
    readonly exitValue: number;
  };
  readonly cards: readonly unknown[];
  readonly powerValueDelta: number;
  readonly source: string;
}

interface ValidatedReplayMeta {
  readonly id: string;
  readonly seed: string;
  readonly rulesetSchemaVersion: number;
  readonly playerCount: number;
  readonly actionCount: number;
  readonly canonicalJson: string;
}

interface ResolvedModelEntry {
  readonly id: string;
  readonly r2Key: string;
  readonly sha256: string;
  readonly format: string;
  readonly status: string;
}

interface RoomMutationEnvelope {
  readonly stateJson: string;
  readonly snapshot: RoomSnapshot;
}

function jsonResponse(
  payload: unknown,
  status = 200,
  extraHeaders: Record<string, string> = {},
): Response {
  return new Response(JSON.stringify(payload), {
    status,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      ...extraHeaders,
    },
  });
}

function methodNotAllowed(allow: string): Response {
  return jsonResponse({ error: `Method not allowed; expected ${allow}` }, 405, { Allow: allow });
}

function parseWasmError(err: unknown): StructuredError {
  const raw = typeof err === 'string' ? err : err instanceof Error ? err.message : String(err);
  try {
    const parsed: unknown = JSON.parse(raw);
    if (
      typeof parsed === 'object' &&
      parsed !== null &&
      'status' in parsed &&
      'error' in parsed &&
      typeof parsed.status === 'number' &&
      typeof parsed.error === 'string'
    ) {
      return { status: parsed.status, error: parsed.error };
    }
  } catch {
    // Non-JSON exception message from runtime or bindings
  }
  return { status: 500, error: raw };
}

/**
 * Streams a request body up to `maxBytes` without buffering unbounded payloads into Worker memory.
 * Returns `null` when the payload exceeds `maxBytes`.
 */
async function readBoundedText(request: Request, maxBytes: number): Promise<string | null> {
  const contentLength = request.headers.get('content-length');
  if (contentLength !== null) {
    const declared = Number(contentLength);
    if (Number.isFinite(declared) && declared > maxBytes) {
      return null;
    }
  }
  if (!request.body) {
    return '';
  }
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > maxBytes) {
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(merged);
}

function decodeSegment(raw: string): string | null {
  try {
    return decodeURIComponent(raw);
  } catch {
    return null;
  }
}

export class GameRoom extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    void ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS room_state (
          id INTEGER PRIMARY KEY CHECK (id = 1),
          state_json TEXT NOT NULL,
          updated_at TEXT NOT NULL
        )
      `);
    });
  }

  private loadStateJson(): string | null {
    const rows = this.ctx.storage.sql
      .exec<{ state_json: string }>('SELECT state_json FROM room_state WHERE id = 1')
      .toArray();
    return rows[0]?.state_json ?? null;
  }

  private saveStateJson(stateJson: string): void {
    this.ctx.storage.sql.exec(
      `INSERT INTO room_state (id, state_json, updated_at)
       VALUES (1, ?, ?)
       ON CONFLICT(id) DO UPDATE SET state_json = excluded.state_json, updated_at = excluded.updated_at`,
      stateJson,
      new Date().toISOString(),
    );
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
    if (this.loadStateJson() !== null) {
      return { ok: false, status: 409, error: `Room '${roomId}' is already initialized` };
    }
    try {
      const result = JSON.parse(
        create_room_state_json(roomId, seed, maxPlayers),
      ) as RoomMutationEnvelope;
      this.saveStateJson(result.stateJson);
      this.broadcastSnapshot(result.snapshot);
      return { ok: true, status: 201, snapshot: result.snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  getSnapshot(): RoomRpcResult {
    const stateJson = this.loadStateJson();
    if (stateJson === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    try {
      const snapshot = JSON.parse(snapshot_room_state_json(stateJson)) as RoomSnapshot;
      return { ok: true, status: 200, snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  applyEvent(eventJson: string): RoomRpcResult {
    const stateJson = this.loadStateJson();
    if (stateJson === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    try {
      const result = JSON.parse(
        apply_room_event_json(stateJson, eventJson),
      ) as RoomMutationEnvelope;
      // Persist to SQLite FIRST before broadcasting to connected clients.
      this.saveStateJson(result.stateJson);
      this.broadcastSnapshot(result.snapshot);
      return { ok: true, status: 200, snapshot: result.snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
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
      server.send(JSON.stringify({ type: 'room-snapshot', snapshot: snap.snapshot }));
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
      ws.send(
        JSON.stringify({
          type: 'room-error',
          status: 413,
          error: `Room message exceeds maximum size of ${MAX_ROOM_BODY_BYTES} bytes`,
        }),
      );
      return;
    }
    const text = typeof message === 'string' ? message : new TextDecoder().decode(message);
    const outcome = this.applyEvent(text);
    if (!outcome.ok) {
      ws.send(JSON.stringify({ type: 'room-error', status: outcome.status, error: outcome.error }));
    }
  }

  override async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    ws.close(code, reason);
  }
}

async function handleRoomRoute(
  request: Request,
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
    if (request.method !== 'POST') {
      return methodNotAllowed('POST');
    }
    const rawBody = await readBoundedText(request, MAX_ROOM_BODY_BYTES);
    if (rawBody === null) {
      return jsonResponse({ error: 'Room event payload exceeds size limit' }, 413);
    }
    const applied = await stub.applyEvent(rawBody);
    return applied.ok
      ? jsonResponse(applied.snapshot, applied.status)
      : jsonResponse({ error: applied.error }, applied.status);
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
        const existing = await env.DB.prepare(
          'SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1',
        )
          .bind(seed, specHash)
          .first<DeckRow>();

        if (existing) {
          return jsonResponse({
            seed: existing.seed,
            specHash: existing.spec_hash,
            powers: JSON.parse(existing.powers_json) as readonly string[],
            config: {
              maxDelta: existing.max_delta,
              maxTries: 10,
              spanValue: existing.span_value,
              exitValue: existing.exit_value,
            },
            cards: JSON.parse(existing.cards_json) as readonly unknown[],
            powerValueDelta: existing.power_value_delta,
            source: 'store',
          });
        }

        const generated = JSON.parse(generate_canonical_deck_json(seed)) as GeneratedDeckPayload;
        await env.DB.prepare(
          'INSERT OR IGNORE INTO engine_deck (seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
        )
          .bind(
            generated.seed,
            generated.specHash,
            JSON.stringify(generated.powers),
            generated.config.maxDelta,
            generated.config.spanValue,
            generated.config.exitValue,
            generated.powerValueDelta,
            JSON.stringify(generated.cards),
            new Date().toISOString(),
          )
          .run();
        return jsonResponse(generated);
      }

      if (path === '/api/models') {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        return new Response(list_models_json(), {
          status: 200,
          headers: { 'Content-Type': 'application/json; charset=utf-8' },
        });
      }

      if (path.startsWith('/api/models/')) {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const modelId = decodeSegment(path.slice('/api/models/'.length));
        if (modelId === null) {
          return jsonResponse({ error: 'Malformed model id encoding' }, 400);
        }
        const entry = JSON.parse(resolve_model_entry_json(modelId)) as ResolvedModelEntry;
        const obj = await env.MODELS_BUCKET.get(entry.r2Key);
        if (!obj) {
          return jsonResponse({ error: `Model weights missing in R2 for '${entry.id}'` }, 404);
        }
        const headers = new Headers();
        obj.writeHttpMetadata(headers);
        headers.set('etag', `"${entry.sha256}"`);
        headers.set('X-Model-Sha256', entry.sha256);
        headers.set('Cache-Control', 'public, max-age=31536000, immutable');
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
        const meta = JSON.parse(validate_replay_json(rawText)) as ValidatedReplayMeta;
        await env.DB.prepare(
          'INSERT OR REPLACE INTO game_replay (id, seed, ruleset_schema_version, player_count, action_count, replay_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)',
        )
          .bind(
            meta.id,
            meta.seed,
            meta.rulesetSchemaVersion,
            meta.playerCount,
            meta.actionCount,
            meta.canonicalJson,
            new Date().toISOString(),
          )
          .run();
        return jsonResponse(
          {
            id: meta.id,
            rulesetSchemaVersion: meta.rulesetSchemaVersion,
            actionCount: meta.actionCount,
          },
          201,
        );
      }

      if (path.startsWith('/api/replays/')) {
        if (request.method !== 'GET') return methodNotAllowed('GET');
        const replayId = decodeSegment(path.slice('/api/replays/'.length));
        if (replayId === null || !replayId || replayId.includes('/') || replayId.includes('..')) {
          return jsonResponse({ error: 'Invalid replay id' }, 400);
        }
        const row = await env.DB.prepare(
          'SELECT id, replay_json, created_at FROM game_replay WHERE id = ? LIMIT 1',
        )
          .bind(replayId)
          .first<ReplayRow>();
        if (!row) {
          return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
        }
        return jsonResponse({
          id: row.id,
          createdAt: row.created_at,
          replay: JSON.parse(row.replay_json) as unknown,
        });
      }

      if (path.startsWith('/api/rooms/')) {
        return await handleRoomRoute(request, env, path.slice('/api/rooms/'.length));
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
