/**
 * SQLite-backed Durable Object (`GameRoom`) managing room metadata, invite-secret & per-seat
 * Bearer-token authentication, `lablife-rules` action authority, append-only action logs,
 * WebSocket `Origin` + disconnect presence tracking, and idle TTL cleanup via `alarm()`.
 */
import { DurableObject } from 'cloudflare:workers';
import {
  WasmRoomValidator,
  apply_room_meta_event_json,
  create_room_meta_json,
} from '../pkg/lablife_worker.js';
import {
  DEFAULT_ROOM_EVENTS_LIMIT,
  MAX_ROOM_BODY_BYTES,
  MAX_ROOM_EVENTS_LIMIT,
  parseTrustedJson,
  parseWasmError,
} from './http.js';
import {
  extractRoomCredential,
  generateSeatToken,
  hashSeatToken,
  parseBearerToken,
  parseIncomingRoomFrame,
  parseWsAttachment,
  readOptionalEnvString,
  toBlobBuffer,
  type WsAttachment,
} from './roomAuth.js';
import {
  buildRoomEventsListJson,
  computeIdleExpiryMs,
  evaluateAlarmExpiration,
  hasOtherSocketForSeat,
  resolveIdleTtlMs,
  shouldRefreshAlarm,
  stripInviteTokenFromJoinJson,
} from './roomLifecycle.js';
import {
  RoomStore,
  type RoomMetaRow,
  type RoomMutation,
  type RoomSeat,
  type RoomSnapshot,
} from './roomStore.js';
import {
  broadcastWsSnapshot,
  closeWsSafely,
  dispatchRoomWsMessage,
  resolveWsUpgradeAttachment,
  sendWsSnapshotOrClose,
} from './roomWs.js';

export type { RoomSeat, RoomSnapshot } from './roomStore.js';

export interface RoomRpcResult {
  ok: boolean;
  status: number;
  snapshot?: RoomSnapshot;
  inviteToken?: string;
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

export class GameRoom extends DurableObject<Env> {
  private readonly store: RoomStore;
  private readonly pendingAuthSockets = new WeakSet<WebSocket>();
  private validator: WasmRoomValidator | null = null;
  private lastAlarmScheduledAtMs = 0;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.store = new RoomStore(ctx.storage);
    void ctx.blockConcurrencyWhile(() => {
      this.store.ensureSchema();
      return Promise.resolve();
    });
  }

  private idleTtlMs(): number {
    return resolveIdleTtlMs(readOptionalEnvString(this.env, 'ROOM_IDLE_TTL_MS'));
  }

  private resetValidator(): void {
    if (this.validator !== null) {
      this.validator.free();
      this.validator = null;
    }
  }

  private scheduleIdleAlarm(nowMs: number, force = false): void {
    if (!force && !shouldRefreshAlarm(nowMs, this.lastAlarmScheduledAtMs)) {
      return;
    }
    this.lastAlarmScheduledAtMs = nowMs;
    void this.ctx.storage.setAlarm(computeIdleExpiryMs(nowMs, this.idleTtlMs()));
  }

  private touchActivity(nowMs = Date.now(), forceAlarm = false): void {
    this.store.touchActivity(nowMs);
    this.scheduleIdleAlarm(nowMs, forceAlarm);
  }

  private computeSeatMutation(meta: RoomMetaRow, eventJson: string): RoomMutation {
    return parseTrustedJson<RoomMutation>(
      apply_room_meta_event_json(
        meta.room_id,
        meta.seed,
        meta.max_players,
        meta.target_points,
        meta.ruleset_json,
        meta.seats_json,
        BigInt(meta.action_seq),
        eventJson,
      ),
    );
  }

  private ensureValidator(meta: RoomMetaRow): WasmRoomValidator {
    if (this.validator !== null && this.validator.actionSeq === BigInt(meta.action_seq)) {
      return this.validator;
    }
    this.resetValidator();
    const committedJson = `[${this.store.loadAllActionJson().join(',')}]`;
    this.validator = new WasmRoomValidator(
      meta.seed,
      meta.max_players,
      meta.target_points,
      meta.ruleset_json,
      committedJson,
    );
    return this.validator;
  }

  private broadcastSnapshot(snapshot: RoomSnapshot, excludeWs?: WebSocket): void {
    broadcastWsSnapshot(this.ctx.getWebSockets(), snapshot, excludeWs);
  }

  private markSeatPresence(seatIndex: number, connected: boolean, excludeWs?: WebSocket): void {
    const meta = this.store.loadMeta();
    if (meta === null) return;
    const seats = parseTrustedJson<RoomSeat[]>(meta.seats_json);
    const seat = seats.find((s) => s.seatIndex === seatIndex);
    if (!seat || seat.connected === connected) return;

    const mutation = this.computeSeatMutation(
      meta,
      JSON.stringify({ type: connected ? 'reconnect' : 'leave', seatIndex }),
    );
    if (mutation.kind !== 'seats-updated') return;

    const nowMs = Date.now();
    this.store.updateSeats(mutation.seatsJson, nowMs);
    this.scheduleIdleAlarm(nowMs);
    this.broadcastSnapshot(mutation.snapshot, excludeWs);
  }

  private handleSocketDisconnected(ws: WebSocket): void {
    const attachment = parseWsAttachment(ws.deserializeAttachment());
    if (attachment.role !== 'human') return;
    if (hasOtherSocketForSeat(this.ctx.getWebSockets(), ws, attachment.seatIndex)) {
      return;
    }
    this.markSeatPresence(attachment.seatIndex, false, ws);
  }

  private async executeJoin(eventJson: string, joiningWs?: WebSocket): Promise<RoomRpcResult> {
    if (this.store.loadMeta() === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const { seatToken, tokenSha256 } = await generateSeatToken();
    const tokenBlob = toBlobBuffer(tokenSha256);
    const createdAt = new Date().toISOString();

    const meta = this.store.loadMeta();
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
      const mutation = this.computeSeatMutation(meta, eventJson);
      if (mutation.kind !== 'seats-updated') {
        return { ok: false, status: 500, error: 'Unexpected room mutation for join' };
      }
      const joinedSeat = mutation.snapshot.seats[mutation.snapshot.seats.length - 1];
      if (!joinedSeat) {
        return { ok: false, status: 500, error: 'Join produced no seat' };
      }
      const seatIndex = joinedSeat.seatIndex;
      const nowMs = Date.now();

      this.store.commitJoinSeat(mutation.seatsJson, seatIndex, tokenBlob, createdAt, nowMs);
      this.scheduleIdleAlarm(nowMs);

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

  private applyAuthorizedMutation(
    meta: RoomMetaRow,
    eventType: 'submit-action' | 'leave' | 'reconnect',
    eventJson: string,
  ): RoomRpcResult {
    const nowMs = Date.now();
    if (eventType === 'submit-action') {
      let validator: WasmRoomValidator;
      try {
        validator = this.ensureValidator(meta);
      } catch (err) {
        this.resetValidator();
        const parsed = parseWasmError(err);
        return { ok: false, status: parsed.status, error: parsed.error };
      }
      let mutation: RoomMutation;
      try {
        mutation = parseTrustedJson<RoomMutation>(
          validator.stageSubmitActionJson(
            meta.room_id,
            meta.seed,
            meta.max_players,
            meta.target_points,
            meta.ruleset_json,
            meta.seats_json,
            BigInt(meta.action_seq),
            eventJson,
          ),
        );
      } catch (err) {
        validator.discardStaged();
        const parsed = parseWasmError(err);
        return { ok: false, status: parsed.status, error: parsed.error };
      }
      if (mutation.kind !== 'action-appended') {
        validator.discardStaged();
        return { ok: false, status: 500, error: 'Unexpected room mutation for submit-action' };
      }
      try {
        this.store.commitAction(
          mutation.action.seq,
          mutation.action.seatIndex,
          mutation.action.actionJson,
          nowMs,
        );
        validator.commitStaged();
      } catch (err) {
        validator.discardStaged();
        this.resetValidator();
        const parsed = parseWasmError(err);
        return { ok: false, status: parsed.status, error: parsed.error };
      }
      this.scheduleIdleAlarm(nowMs);
      this.broadcastSnapshot(mutation.snapshot);
      return { ok: true, status: 200, snapshot: mutation.snapshot };
    }

    try {
      const mutation = this.computeSeatMutation(meta, eventJson);
      if (mutation.kind !== 'seats-updated') {
        return { ok: false, status: 500, error: 'Unexpected room mutation for seat event' };
      }
      this.store.updateSeats(mutation.seatsJson, nowMs);
      this.scheduleIdleAlarm(nowMs);
      this.broadcastSnapshot(mutation.snapshot);
      return { ok: true, status: 200, snapshot: mutation.snapshot };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  private async authorizeRoomRead(
    authorizationHeader: string | null,
    inviteHeader: string | null,
  ): Promise<
    | { readonly ok: true; readonly meta: RoomMetaRow }
    | { readonly ok: false; readonly status: number; readonly error: string }
  > {
    if (this.store.loadMeta() === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const credential = extractRoomCredential(authorizationHeader, inviteHeader);
    if (credential === null) {
      return {
        ok: false,
        status: 401,
        error: 'Unauthorized: room invite secret or seat Bearer token required',
      };
    }
    const providedHash = await hashSeatToken(credential);
    const meta = this.store.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    if (!this.store.verifyRoomReadHash(meta, providedHash)) {
      return { ok: false, status: 403, error: 'Forbidden: invalid room credential' };
    }
    return { ok: true, meta };
  }

  async initRoom(
    roomId: string,
    seed: string,
    maxPlayers: number,
    targetPoints?: number,
    rulesetJson?: string,
    hostPlayerName?: string,
  ): Promise<RoomRpcResult> {
    if (this.store.loadMeta() !== null) {
      return { ok: false, status: 409, error: `Room '${roomId}' is already initialized` };
    }
    const invite = await generateSeatToken();
    const hostSeatCreds = hostPlayerName !== undefined ? await generateSeatToken() : null;

    if (this.store.loadMeta() !== null) {
      return { ok: false, status: 409, error: `Room '${roomId}' is already initialized` };
    }

    try {
      let snapshot = parseTrustedJson<RoomSnapshot>(
        create_room_meta_json(roomId, seed, maxPlayers, targetPoints, rulesetJson),
      );
      const canonicalRulesetJson = JSON.stringify(snapshot.ruleset);
      let seatsJson = '[]';
      let hostSeatIndex: number | undefined;

      if (hostPlayerName !== undefined && hostSeatCreds !== null) {
        const joinMutation = parseTrustedJson<RoomMutation>(
          apply_room_meta_event_json(
            snapshot.roomId,
            snapshot.seed,
            snapshot.maxPlayers,
            snapshot.targetPoints,
            canonicalRulesetJson,
            seatsJson,
            0n,
            JSON.stringify({ type: 'join', playerName: hostPlayerName }),
          ),
        );
        if (joinMutation.kind !== 'seats-updated') {
          return { ok: false, status: 500, error: 'Unexpected room mutation for host join' };
        }
        seatsJson = joinMutation.seatsJson;
        snapshot = joinMutation.snapshot;
        hostSeatIndex = 0;
      }

      const nowMs = Date.now();
      const createdAt = new Date(nowMs).toISOString();
      this.store.insertRoomInit({
        snapshot,
        canonicalRulesetJson,
        seatsJson,
        inviteBlob: toBlobBuffer(invite.tokenSha256),
        nowMs,
        ...(hostSeatIndex !== undefined && hostSeatCreds !== null
          ? {
              hostSeat: {
                seatIndex: hostSeatIndex,
                tokenBlob: toBlobBuffer(hostSeatCreds.tokenSha256),
                createdAt,
              },
            }
          : {}),
      });

      this.resetValidator();
      this.scheduleIdleAlarm(nowMs, true);
      return {
        ok: true,
        status: 201,
        snapshot,
        inviteToken: invite.seatToken,
        ...(hostSeatIndex !== undefined && hostSeatCreds !== null
          ? { seatIndex: hostSeatIndex, seatToken: hostSeatCreds.seatToken }
          : {}),
      };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  async getSnapshot(
    authorizationHeader: string | null = null,
    inviteHeader: string | null = null,
  ): Promise<RoomRpcResult> {
    const auth = await this.authorizeRoomRead(authorizationHeader, inviteHeader);
    if (!auth.ok) return auth;
    try {
      this.touchActivity();
      return { ok: true, status: 200, snapshot: this.store.snapshotFromMeta(auth.meta) };
    } catch (err) {
      const parsed = parseWasmError(err);
      return { ok: false, status: parsed.status, error: parsed.error };
    }
  }

  async applyEvent(
    eventJson: string,
    authorizationHeader: string | null = null,
    inviteHeader: string | null = null,
  ): Promise<RoomRpcResult> {
    if (this.store.loadMeta() === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    const frame = parseIncomingRoomFrame(eventJson);
    if (frame.kind === 'invalid' || frame.kind === 'ws-auth' || frame.kind === 'ws-auth-invite') {
      return {
        ok: false,
        status: 400,
        error: frame.kind === 'invalid' ? frame.error : 'auth frame is only valid over WebSocket',
      };
    }
    if (frame.kind === 'join') {
      const inviteToken =
        extractRoomCredential(authorizationHeader, inviteHeader) ?? frame.inviteToken;
      if (inviteToken === null) {
        return {
          ok: false,
          status: 401,
          error: 'Unauthorized: room invite secret required to join',
        };
      }
      const providedHash = await hashSeatToken(inviteToken);
      if (this.store.loadMeta() === null) {
        return { ok: false, status: 404, error: 'Room not initialized' };
      }
      if (!this.store.verifyInviteTokenHash(providedHash)) {
        return { ok: false, status: 403, error: 'Forbidden: invalid room invite secret' };
      }
      return this.executeJoin(stripInviteTokenFromJoinJson(eventJson));
    }

    const bearerToken = parseBearerToken(authorizationHeader);
    if (bearerToken === null) {
      return { ok: false, status: 401, error: 'Unauthorized: Bearer seat token required' };
    }
    if (frame.seatIndex === null) {
      return { ok: false, status: 400, error: 'seatIndex must be an integer between 0 and 255' };
    }
    const providedHash = await hashSeatToken(bearerToken);

    const meta = this.store.loadMeta();
    if (meta === null) {
      return { ok: false, status: 404, error: 'Room not initialized' };
    }
    if (!this.store.verifySeatTokenHash(frame.seatIndex, providedHash)) {
      return { ok: false, status: 403, error: 'Forbidden: invalid seat token' };
    }
    return this.applyAuthorizedMutation(meta, frame.eventType, eventJson);
  }

  async listEvents(
    afterSeq = 0,
    limit = DEFAULT_ROOM_EVENTS_LIMIT,
    authorizationHeader: string | null = null,
    inviteHeader: string | null = null,
  ): Promise<RoomEventsRpcResult> {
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
    const auth = await this.authorizeRoomRead(authorizationHeader, inviteHeader);
    if (!auth.ok) return { ok: false, status: auth.status, error: auth.error };

    this.touchActivity();
    const rows = this.store.listActions(afterSeq, limit + 1);
    const bodyJson = buildRoomEventsListJson(auth.meta.room_id, auth.meta.action_seq, rows, limit);
    return { ok: true, status: 200, bodyJson };
  }

  override async fetch(request: Request): Promise<Response> {
    const allowedOrigins = readOptionalEnvString(this.env, 'ALLOWED_ORIGINS');
    const auth = await resolveWsUpgradeAttachment(request, allowedOrigins, {
      isRoomInitialized: () => this.store.loadMeta() !== null,
      verifyInviteTokenHash: (providedHash) => this.store.verifyInviteTokenHash(providedHash),
      verifySeatTokenHash: (seatIndex, providedHash) =>
        this.store.verifySeatTokenHash(seatIndex, providedHash),
    });
    if (!auth.ok) {
      return auth.response;
    }

    const pair = new WebSocketPair();
    const client = pair[0];
    const server = pair[1];
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(auth.attachment);

    if (auth.attachment.role === 'human') {
      this.markSeatPresence(auth.attachment.seatIndex, true, server);
    }
    const meta = this.store.loadMeta();
    if (meta !== null) {
      this.touchActivity();
      if (auth.attachment.role !== 'pending') {
        sendWsSnapshotOrClose(
          server,
          this.store.snapshotFromMeta(meta),
          'initial snapshot send failed',
        );
      }
    }
    return new Response(null, { status: 101, webSocket: client });
  }

  override async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    await dispatchRoomWsMessage(ws, message, this.pendingAuthSockets, {
      maxBodyBytes: MAX_ROOM_BODY_BYTES,
      isRoomInitialized: () => this.store.loadMeta() !== null,
      getSnapshotOrNull: () => {
        const meta = this.store.loadMeta();
        return meta === null ? null : this.store.snapshotFromMeta(meta);
      },
      verifyInviteTokenHash: (providedHash) => this.store.verifyInviteTokenHash(providedHash),
      verifySeatTokenHash: (seatIndex, providedHash) =>
        this.store.verifySeatTokenHash(seatIndex, providedHash),
      onSeatAuthenticated: (seatIndex, authWs) => {
        this.markSeatPresence(seatIndex, true, authWs);
      },
      executeJoin: (eventJson, joiningWs) => this.executeJoin(eventJson, joiningWs),
      applyAuthorizedWsEvent: (seatIndex, eventJson) => {
        const meta = this.store.loadMeta();
        if (meta === null) {
          return { ok: false, status: 404, error: 'Room not initialized' };
        }
        if (!this.store.hasSeatToken(seatIndex)) {
          return { ok: false, status: 403, error: 'Forbidden: seat token not found' };
        }
        const frame = parseIncomingRoomFrame(eventJson);
        if (frame.kind !== 'seat-event') {
          return { ok: false, status: 400, error: 'Expected seat room event' };
        }
        return this.applyAuthorizedMutation(meta, frame.eventType, eventJson);
      },
    });
  }

  override webSocketClose(ws: WebSocket, code: number, reason: string): void {
    closeWsSafely(ws, code, reason);
    this.handleSocketDisconnected(ws);
  }

  override webSocketError(ws: WebSocket): void {
    closeWsSafely(ws, 1011, 'websocket error');
    this.handleSocketDisconnected(ws);
  }

  override async alarm(): Promise<void> {
    await this.ctx.blockConcurrencyWhile(async () => {
      const meta = this.store.loadMeta();
      const nowMs = Date.now();
      const decision = evaluateAlarmExpiration(
        meta?.last_active_ms ?? null,
        nowMs,
        this.idleTtlMs(),
      );
      if (decision.action === 'reschedule') {
        this.lastAlarmScheduledAtMs = nowMs;
        await this.ctx.storage.setAlarm(decision.nextAlarmMs);
        return;
      }

      for (const ws of this.ctx.getWebSockets()) {
        closeWsSafely(ws, 1001, 'room expired');
      }
      this.resetValidator();
      this.store.resetSchemaFlag();
      await this.ctx.storage.deleteAll();
      this.lastAlarmScheduledAtMs = 0;
    });
  }
}
