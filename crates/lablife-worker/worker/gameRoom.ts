/**
 * SQLite-backed Durable Object (`GameRoom`) managing room metadata, per-seat
 * Bearer-token authentication, append-only action logs, RPC methods, and
 * hibernatable WebSocket broadcasts via Rust WASM.
 */
import { DurableObject } from 'cloudflare:workers';
import { apply_room_meta_event_json, create_room_meta_json } from '../pkg/lablife_worker.js';
import {
  NO_STORE_HEADERS,
  isSendableWebSocketCloseCode,
  jsonResponse,
  parseTrustedJson,
  parseWasmError,
} from './http.js';
import {
  SPECTATOR_ATTACHMENT,
  generateSeatToken,
  hashSeatToken,
  parseBearerToken,
  parseIncomingRoomFrame,
  parseSeatIndexHeader,
  parseWsAttachment,
  toBlobBuffer,
  verifyTokenHash,
  type WsAttachment,
} from './roomAuth.js';

export const MAX_ROOM_BODY_BYTES = 16 * 1024;
export const DEFAULT_ROOM_EVENTS_LIMIT = 500;
export const MAX_ROOM_EVENTS_LIMIT = 2000;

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
  seatIndex?: number;
  seatToken?: string;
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

type SeatTokenRow = {
  token_sha256: ArrayBuffer;
};

type SeatExistsRow = {
  seat_index: number;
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

export class GameRoom extends DurableObject<Env> {
  private readonly pendingAuthSockets = new WeakSet<WebSocket>();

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
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS room_seat_tokens (
          seat_index INTEGER PRIMARY KEY,
          token_sha256 BLOB NOT NULL,
          role TEXT NOT NULL CHECK (role IN ('human', 'bot')),
          created_at TEXT NOT NULL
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

  private snapshotFromMeta(meta: RoomMetaRow): RoomSnapshot {
    return {
      roomId: meta.room_id,
      seed: meta.seed,
      maxPlayers: meta.max_players,
      seats: parseTrustedJson<RoomSeat[]>(meta.seats_json),
      actionSeq: meta.action_seq,
    };
  }

  private verifySeatTokenHash(seatIndex: number, providedHash: Uint8Array): boolean {
    const rows = this.ctx.storage.sql
      .exec<SeatTokenRow>(
        'SELECT token_sha256 FROM room_seat_tokens WHERE seat_index = ?',
        seatIndex,
      )
      .toArray();
    const stored = rows[0]?.token_sha256 ?? null;
    return verifyTokenHash(providedHash, stored);
  }

  private hasSeatToken(seatIndex: number): boolean {
    const rows = this.ctx.storage.sql
      .exec<SeatExistsRow>(
        'SELECT seat_index FROM room_seat_tokens WHERE seat_index = ?',
        seatIndex,
      )
      .toArray();
    return rows.length > 0;
  }

  private sendWsJson(ws: WebSocket, payload: unknown): void {
    try {
      ws.send(JSON.stringify(payload));
    } catch {
      // Ignore already-closed sockets
    }
  }

  private sendWsError(ws: WebSocket, status: number, error: string): void {
    this.sendWsJson(ws, { type: 'room-error', status, error });
  }

  private broadcastSnapshot(snapshot: RoomSnapshot, excludeWs?: WebSocket): void {
    const frame = JSON.stringify({ type: 'room-snapshot', snapshot });
    for (const ws of this.ctx.getWebSockets()) {
      if (excludeWs !== undefined && ws === excludeWs) {
        continue;
      }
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

  private async executeJoin(eventJson: string, joiningWs?: WebSocket): Promise<RoomRpcResult> {
    if (this.loadMeta() === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const { seatToken, tokenSha256 } = await generateSeatToken();
    const tokenBlob = toBlobBuffer(tokenSha256);
    const createdAt = new Date().toISOString();

    // Reload room metadata and socket attachment synchronously AFTER awaiting WebCrypto so
    // concurrent join/auth frames cannot interleave past the already-bound guard.
    const meta = this.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    if (joiningWs !== undefined) {
      const currentAttachment = parseWsAttachment(joiningWs.deserializeAttachment());
      if (currentAttachment.role === 'human') {
        return { ok: false, status: 409, error: 'WebSocket is already authenticated to a seat' };
      }
    }
    try {
      const mutation = parseTrustedJson<RoomMutation>(
        apply_room_meta_event_json(
          meta.room_id,
          meta.seed,
          meta.max_players,
          meta.seats_json,
          BigInt(meta.action_seq),
          eventJson,
        ),
      );
      if (mutation.kind !== 'seats-updated') {
        return { ok: false, status: 500, error: 'Unexpected room mutation for join' };
      }
      const joinedSeat = mutation.snapshot.seats[mutation.snapshot.seats.length - 1];
      if (!joinedSeat) {
        return { ok: false, status: 500, error: 'Join produced no seat' };
      }
      const seatIndex = joinedSeat.seatIndex;

      this.ctx.storage.transactionSync(() => {
        this.ctx.storage.sql.exec(
          'UPDATE room_meta SET seats_json = ? WHERE id = 1',
          mutation.seatsJson,
        );
        this.ctx.storage.sql.exec(
          "INSERT INTO room_seat_tokens (seat_index, token_sha256, role, created_at) VALUES (?, ?, 'human', ?)",
          seatIndex,
          tokenBlob,
          createdAt,
        );
      });

      if (joiningWs !== undefined) {
        joiningWs.serializeAttachment({
          role: 'human',
          seatIndex,
        } satisfies WsAttachment);
      }

      this.broadcastSnapshot(mutation.snapshot, joiningWs);
      return {
        ok: true,
        status: 200,
        snapshot: mutation.snapshot,
        seatIndex,
        seatToken,
      };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  private applyAuthorizedMutation(meta: RoomMetaRow, eventJson: string): RoomRpcResult {
    try {
      const mutation = parseTrustedJson<RoomMutation>(
        apply_room_meta_event_json(
          meta.room_id,
          meta.seed,
          meta.max_players,
          meta.seats_json,
          BigInt(meta.action_seq),
          eventJson,
        ),
      );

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

  initRoom(roomId: string, seed: string, maxPlayers: number): RoomRpcResult {
    if (this.loadMeta() !== null) {
      return { ok: false, status: 409, error: `Room '${roomId}' is already initialized` };
    }
    try {
      const snapshot = parseTrustedJson<RoomSnapshot>(
        create_room_meta_json(roomId, seed, maxPlayers),
      );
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
      return { ok: true, status: 200, snapshot: this.snapshotFromMeta(meta) };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  async applyEvent(
    eventJson: string,
    authorizationHeader: string | null = null,
  ): Promise<RoomRpcResult> {
    if (this.loadMeta() === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const frame = parseIncomingRoomFrame(eventJson);
    if (frame.kind === 'invalid' || frame.kind === 'ws-auth') {
      return {
        ok: false,
        status: 400,
        error: frame.kind === 'invalid' ? frame.error : 'auth frame is only valid over WebSocket',
      };
    }
    if (frame.kind === 'join') {
      return await this.executeJoin(eventJson);
    }

    // Seat-authenticated mutation (`submit-action`, `leave`, `reconnect`).
    const bearerToken = parseBearerToken(authorizationHeader);
    if (bearerToken === null) {
      return { ok: false, status: 401, error: 'Unauthorized: Bearer seat token required' };
    }
    if (frame.seatIndex === null) {
      return { ok: false, status: 400, error: 'seatIndex must be an integer between 0 and 255' };
    }
    const providedHash = await hashSeatToken(bearerToken);

    const meta = this.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    if (!this.verifySeatTokenHash(frame.seatIndex, providedHash)) {
      return { ok: false, status: 403, error: 'Forbidden: invalid seat token' };
    }
    return this.applyAuthorizedMutation(meta, eventJson);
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
      return jsonResponse({ error: 'Expected WebSocket upgrade' }, 426, NO_STORE_HEADERS);
    }
    const url = new URL(request.url);
    for (const key of url.searchParams.keys()) {
      if (key.toLowerCase().includes('token')) {
        return jsonResponse(
          { error: 'Seat tokens must not be passed in URL query parameters' },
          400,
          NO_STORE_HEADERS,
        );
      }
    }
    if (this.loadMeta() === null) {
      return jsonResponse({ error: 'Room not initialized' }, 404, NO_STORE_HEADERS);
    }

    let attachment: WsAttachment = SPECTATOR_ATTACHMENT;
    const authHeader = request.headers.get('authorization');
    const seatIndexHeader = request.headers.get('x-seat-index');
    if (authHeader !== null || seatIndexHeader !== null) {
      const token = parseBearerToken(authHeader);
      const seatIndex = parseSeatIndexHeader(seatIndexHeader);
      if (token === null || seatIndex === null) {
        return jsonResponse(
          {
            error:
              'Unauthorized: WebSocket pre-auth requires Bearer Authorization and X-Seat-Index headers',
          },
          401,
          NO_STORE_HEADERS,
        );
      }
      const providedHash = await hashSeatToken(token);
      if (this.loadMeta() === null || !this.verifySeatTokenHash(seatIndex, providedHash)) {
        return jsonResponse({ error: 'Forbidden: invalid seat token' }, 403, NO_STORE_HEADERS);
      }
      attachment = { role: 'human', seatIndex };
    }

    const pair = new WebSocketPair();
    const client = pair[0];
    const server = pair[1];
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(attachment);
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
      this.sendWsError(
        ws,
        413,
        `Room message exceeds maximum size of ${MAX_ROOM_BODY_BYTES} bytes`,
      );
      return;
    }
    const text = typeof message === 'string' ? message : new TextDecoder().decode(message);
    const frame = parseIncomingRoomFrame(text);

    if (frame.kind === 'invalid') {
      this.sendWsError(ws, 400, frame.error);
      return;
    }

    if (frame.kind === 'ws-auth') {
      if (frame.seatIndex === null || frame.seatToken === null) {
        this.sendWsError(ws, 400, 'auth requires integer seatIndex and string seatToken');
        return;
      }
      const trimmedToken = frame.seatToken.trim();
      if (trimmedToken.length === 0) {
        this.sendWsError(ws, 403, 'Forbidden: invalid seat token');
        return;
      }
      if (this.pendingAuthSockets.has(ws)) {
        this.sendWsError(ws, 409, 'Authentication or join already in progress for this WebSocket');
        return;
      }
      const preAttachment = parseWsAttachment(ws.deserializeAttachment());
      if (preAttachment.role === 'human' && preAttachment.seatIndex !== frame.seatIndex) {
        this.sendWsError(ws, 409, 'WebSocket is already authenticated to another seat');
        return;
      }
      this.pendingAuthSockets.add(ws);
      try {
        const providedHash = await hashSeatToken(trimmedToken);
        const meta = this.loadMeta();
        if (meta === null) {
          this.sendWsError(ws, 404, 'Room not initialized');
          return;
        }
        const postAttachment = parseWsAttachment(ws.deserializeAttachment());
        if (postAttachment.role === 'human' && postAttachment.seatIndex !== frame.seatIndex) {
          this.sendWsError(ws, 409, 'WebSocket is already authenticated to another seat');
          return;
        }
        if (!this.verifySeatTokenHash(frame.seatIndex, providedHash)) {
          this.sendWsError(ws, 403, 'Forbidden: invalid seat token');
          return;
        }
        ws.serializeAttachment({
          role: 'human',
          seatIndex: frame.seatIndex,
        } satisfies WsAttachment);
        this.sendWsJson(ws, {
          type: 'auth-ok',
          seatIndex: frame.seatIndex,
          snapshot: this.snapshotFromMeta(meta),
        });
      } finally {
        this.pendingAuthSockets.delete(ws);
      }
      return;
    }

    const attachment = parseWsAttachment(ws.deserializeAttachment());

    if (frame.kind === 'join') {
      if (this.pendingAuthSockets.has(ws)) {
        this.sendWsError(ws, 409, 'Authentication or join already in progress for this WebSocket');
        return;
      }
      if (attachment.role === 'human') {
        this.sendWsError(ws, 409, 'WebSocket is already authenticated to a seat');
        return;
      }
      this.pendingAuthSockets.add(ws);
      try {
        const joined = await this.executeJoin(text, ws);
        if (!joined.ok || joined.seatIndex === undefined || joined.seatToken === undefined) {
          this.sendWsError(ws, joined.status, joined.error ?? 'Join failed');
          return;
        }
        this.sendWsJson(ws, {
          type: 'seat-joined',
          seatIndex: joined.seatIndex,
          seatToken: joined.seatToken,
          snapshot: joined.snapshot,
        });
      } finally {
        this.pendingAuthSockets.delete(ws);
      }
      return;
    }

    // Seat-authenticated WS mutation (`submit-action`, `leave`, `reconnect`).
    if (attachment.role !== 'human' || attachment.seatIndex === null) {
      this.sendWsError(ws, 401, 'Unauthorized: authenticate as a seat before mutating room state');
      return;
    }
    if (frame.seatIndex === null) {
      this.sendWsError(ws, 400, 'seatIndex must be an integer between 0 and 255');
      return;
    }
    if (attachment.seatIndex !== frame.seatIndex) {
      this.sendWsError(ws, 403, 'Forbidden: cannot act for another seat');
      return;
    }
    const meta = this.loadMeta();
    if (meta === null) {
      this.sendWsError(ws, 404, 'Room not initialized');
      return;
    }
    if (!this.hasSeatToken(attachment.seatIndex)) {
      this.sendWsError(ws, 403, 'Forbidden: seat token not found');
      return;
    }
    const outcome = this.applyAuthorizedMutation(meta, text);
    if (!outcome.ok) {
      this.sendWsError(ws, outcome.status, outcome.error ?? 'Room event failed');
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
