import { describe, expect, test, vi } from 'vitest';
import {
  INVITED_ATTACHMENT,
  PENDING_ATTACHMENT,
  hashSeatToken,
  type WsAttachment,
} from './roomAuth.js';
import {
  broadcastWsSnapshot,
  closeWsSafely,
  decodeBoundedWsMessage,
  dispatchRoomWsMessage,
  hasTokenQueryParam,
  sendWsError,
  sendWsJson,
  sendWsSnapshotOrClose,
  type RoomWsActionOutcome,
  type RoomWsHost,
} from './roomWs.js';

interface MockWsOptions {
  readonly initialAttachment?: unknown;
  readonly throwOnSend?: boolean;
  readonly throwOnCloseWithArgs?: boolean;
  readonly throwOnClose?: boolean;
}

interface MockWsHandle {
  readonly ws: WebSocket;
  readonly sent: string[];
  readonly closeCalls: Array<{
    readonly code: number | undefined;
    readonly reason: string | undefined;
  }>;
  readonly sentJson: () => unknown[];
  readonly getAttachment: () => unknown;
  readonly setAttachment: (value: unknown) => void;
}

function createMockWs(options: MockWsOptions = {}): MockWsHandle {
  const sent: string[] = [];
  const closeCalls: Array<{
    readonly code: number | undefined;
    readonly reason: string | undefined;
  }> = [];
  let attachment: unknown = options.initialAttachment ?? PENDING_ATTACHMENT;

  const mock = {
    send(data: string) {
      if (options.throwOnSend) {
        throw new Error('socket closed');
      }
      sent.push(data);
    },
    close(code?: number, reason?: string) {
      closeCalls.push({ code, reason });
      if (options.throwOnClose) {
        throw new Error('close failed');
      }
      if (options.throwOnCloseWithArgs && code !== undefined) {
        throw new TypeError('invalid close arguments');
      }
    },
    serializeAttachment(value: unknown) {
      attachment = value;
    },
    deserializeAttachment() {
      return attachment;
    },
  };

  return {
    ws: mock as unknown as WebSocket,
    sent,
    closeCalls,
    sentJson: () => sent.map((raw) => JSON.parse(raw) as unknown),
    getAttachment: () => attachment,
    setAttachment: (value: unknown) => {
      attachment = value;
    },
  };
}

function createMockHost(overrides: Partial<RoomWsHost> = {}): RoomWsHost {
  return {
    maxBodyBytes: 1024,
    isRoomInitialized: () => true,
    getSnapshotOrNull: () => ({ roomId: 'test-room', actionSeq: 0 }),
    verifyInviteTokenHash: () => true,
    verifySeatTokenHash: () => true,
    onSeatAuthenticated: () => {},
    executeJoin: () =>
      Promise.resolve({
        ok: true,
        status: 200,
        seatIndex: 0,
        seatToken: 'seat-token-0',
        snapshot: { roomId: 'test-room', seats: [{ seatIndex: 0 }], actionSeq: 0 },
      }),
    applyAuthorizedWsEvent: () => ({ ok: true, status: 200 }),
    ...overrides,
  };
}

function createDeferred<T>(): {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
  readonly reject: (err: unknown) => void;
} {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('worker/roomWs URL & frame decoding helpers', () => {
  test('hasTokenQueryParam matches *token*, *secret*, and *invite* keys case-insensitively', () => {
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws'))).toBe(false);
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?seat=0&mode=obs'))).toBe(
      false,
    );
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?token=abc'))).toBe(true);
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?seatToken=abc'))).toBe(
      true,
    );
    expect(
      hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?SEAT_TOKEN=abc')),
    ).toBe(true);
    expect(
      hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?foo=1&my-Token-id=')),
    ).toBe(true);
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?invite=xyz'))).toBe(
      true,
    );
    expect(hasTokenQueryParam(new URL('https://example.test/api/rooms/r1/ws?roomSecret=xyz'))).toBe(
      true,
    );
  });

  test('decodeBoundedWsMessage enforces UTF-8 byte bounds for both string and ArrayBuffer frames', () => {
    expect(decodeBoundedWsMessage('hello', 5)).toBe('hello');
    expect(decodeBoundedWsMessage('hello!', 5)).toBeNull();

    // Multi-byte UTF-8: '🚀' has .length === 2 but 4 UTF-8 bytes
    expect(decodeBoundedWsMessage('🚀', 4)).toBe('🚀');
    expect(decodeBoundedWsMessage('🚀', 3)).toBeNull();

    const encoded = new TextEncoder().encode('café'); // 5 bytes
    expect(encoded.byteLength).toBe(5);
    const exactBuf = encoded.buffer.slice(encoded.byteOffset, encoded.byteOffset + encoded.byteLength);
    expect(decodeBoundedWsMessage(exactBuf, 5)).toBe('café');
    expect(decodeBoundedWsMessage(exactBuf, 4)).toBeNull();
  });

  test('sendWsJson, sendWsError, sendWsSnapshotOrClose, broadcastWsSnapshot, and closeWsSafely handle failures safely', () => {
    const okSock = createMockWs();
    sendWsJson(okSock.ws, { hello: 'world' });
    sendWsError(okSock.ws, 403, 'denied');
    sendWsSnapshotOrClose(okSock.ws, { actionSeq: 1 }, 'init failed');
    expect(okSock.sentJson()).toEqual([
      { hello: 'world' },
      { type: 'room-error', status: 403, error: 'denied' },
      { type: 'room-snapshot', snapshot: { actionSeq: 1 } },
    ]);

    const brokenSend = createMockWs({ throwOnSend: true });
    expect(() => sendWsJson(brokenSend.ws, { ignored: true })).not.toThrow();
    sendWsSnapshotOrClose(brokenSend.ws, { actionSeq: 1 }, 'snapshot failed');
    expect(brokenSend.closeCalls).toEqual([{ code: 1011, reason: 'snapshot failed' }]);

    const brokenSendAndClose = createMockWs({ throwOnSend: true, throwOnClose: true });
    expect(() => sendWsSnapshotOrClose(brokenSendAndClose.ws, { actionSeq: 1 }, 'boom')).not.toThrow();

    // broadcastWsSnapshot excludes target socket & unauthenticated pending sockets, and closes broken peers
    const recipient = createMockWs({ initialAttachment: INVITED_ATTACHMENT });
    const pendingSock = createMockWs({ initialAttachment: PENDING_ATTACHMENT });
    const excluded = createMockWs({ initialAttachment: INVITED_ATTACHMENT });
    const deadPeer = createMockWs({ initialAttachment: INVITED_ATTACHMENT, throwOnSend: true });
    const deadClosePeer = createMockWs({
      initialAttachment: INVITED_ATTACHMENT,
      throwOnSend: true,
      throwOnClose: true,
    });
    broadcastWsSnapshot(
      [recipient.ws, pendingSock.ws, excluded.ws, deadPeer.ws, deadClosePeer.ws],
      { actionSeq: 2 },
      excluded.ws,
    );
    expect(recipient.sentJson()).toEqual([{ type: 'room-snapshot', snapshot: { actionSeq: 2 } }]);
    expect(pendingSock.sent).toEqual([]);
    expect(excluded.sent).toEqual([]);
    expect(deadPeer.closeCalls).toEqual([{ code: 1011, reason: 'broadcast failed' }]);

    // closeWsSafely validates close codes and falls back to argumentless close()
    const s1 = createMockWs();
    closeWsSafely(s1.ws, 1000, 'normal');
    expect(s1.closeCalls).toEqual([{ code: 1000, reason: 'normal' }]);

    const s2 = createMockWs();
    closeWsSafely(s2.ws, 1005, 'no-status');
    expect(s2.closeCalls).toEqual([{ code: undefined, reason: undefined }]);

    const s3 = createMockWs({ throwOnCloseWithArgs: true });
    closeWsSafely(s3.ws, 1000, 'fallback');
    expect(s3.closeCalls).toEqual([
      { code: 1000, reason: 'fallback' },
      { code: undefined, reason: undefined },
    ]);

    const s4 = createMockWs({ throwOnClose: true });
    expect(() => closeWsSafely(s4.ws, 1000, 'swallow')).not.toThrow();
  });
});

describe('worker/roomWs dispatchRoomWsMessage', () => {
  test('rejects oversized frames with 413 and malformed JSON / unknown frames with 400', async () => {
    const sock = createMockWs();
    const pending = new WeakSet<WebSocket>();
    const host = createMockHost({ maxBodyBytes: 32 });

    await dispatchRoomWsMessage(sock.ws, 'x'.repeat(33), pending, host);
    await dispatchRoomWsMessage(sock.ws, new ArrayBuffer(33), pending, host);
    await dispatchRoomWsMessage(sock.ws, '{bad-json', pending, host);
    await dispatchRoomWsMessage(sock.ws, '[]', pending, host);
    await dispatchRoomWsMessage(sock.ws, '{"type":"unknown"}', pending, host);

    expect(sock.sentJson()).toEqual([
      { type: 'room-error', status: 413, error: 'Room message exceeds maximum size of 32 bytes' },
      { type: 'room-error', status: 413, error: 'Room message exceeds maximum size of 32 bytes' },
      { type: 'room-error', status: 400, error: 'Invalid room event JSON' },
      { type: 'room-error', status: 400, error: 'Room event must be a JSON object' },
      { type: 'room-error', status: 400, error: 'Unknown or missing room event type' },
    ]);
  });

  test('blocks spectator mutations with 401, invalid seatIndex with 400, and cross-seat mutations with 403', async () => {
    const applySpy = vi.fn<RoomWsHost['applyAuthorizedWsEvent']>(() => ({ ok: true, status: 200 }));
    const host = createMockHost({ applyAuthorizedWsEvent: applySpy });
    const pending = new WeakSet<WebSocket>();

    // Spectator blocked from submit-action
    const spectator = createMockWs();
    await dispatchRoomWsMessage(
      spectator.ws,
      JSON.stringify({ type: 'submit-action', seatIndex: 0, action: { type: 'step-move' } }),
      pending,
      host,
    );
    expect(spectator.sentJson()).toEqual([
      {
        type: 'room-error',
        status: 401,
        error: 'Unauthorized: authenticate as a seat before mutating room state',
      },
    ]);
    expect(applySpy).not.toHaveBeenCalled();

    // Authenticated seat 0 attempting invalid seatIndex (400) and cross-seat 1 (403)
    const seat0 = createMockWs({
      initialAttachment: { role: 'human', seatIndex: 0 } satisfies WsAttachment,
    });
    await dispatchRoomWsMessage(
      seat0.ws,
      JSON.stringify({ type: 'submit-action', seatIndex: -1, action: { type: 'step-move' } }),
      pending,
      host,
    );
    await dispatchRoomWsMessage(
      seat0.ws,
      JSON.stringify({ type: 'submit-action', seatIndex: 1, action: { type: 'step-move' } }),
      pending,
      host,
    );
    expect(seat0.sentJson()).toEqual([
      { type: 'room-error', status: 400, error: 'seatIndex must be an integer between 0 and 255' },
      { type: 'room-error', status: 403, error: 'Forbidden: cannot act for another seat' },
    ]);
    expect(applySpy).not.toHaveBeenCalled();

    // Matching seat 0 succeeds without sending an error frame
    const validMsg = JSON.stringify({
      type: 'submit-action',
      seatIndex: 0,
      action: { type: 'step-move' },
    });
    await dispatchRoomWsMessage(seat0.ws, validMsg, pending, host);
    expect(applySpy).toHaveBeenCalledWith(0, validMsg);
    expect(seat0.sent).toHaveLength(2);

    // Host failure propagates room-error with fallback message
    const failHost = createMockHost({
      applyAuthorizedWsEvent: () => ({ ok: false, status: 409 }),
    });
    await dispatchRoomWsMessage(seat0.ws, validMsg, pending, failHost);
    expect(seat0.sentJson()[2]).toEqual({
      type: 'room-error',
      status: 409,
      error: 'Room event failed',
    });
  });

  test('handles ws-auth validation, post-await checks, and finally cleanup of pendingAuthSockets', async () => {
    const pending = new WeakSet<WebSocket>();
    const sock = createMockWs();

    const expectedHash = await hashSeatToken('valid-token');
    let verifyResult = true;
    const host = createMockHost({
      verifySeatTokenHash: (seatIndex, providedHash) =>
        verifyResult &&
        seatIndex === 1 &&
        providedHash.byteLength === expectedHash.byteLength &&
        providedHash.every((b, idx) => b === expectedHash[idx]),
    });

    // Missing fields -> 400; blank token -> 403
    await dispatchRoomWsMessage(sock.ws, JSON.stringify({ type: 'auth', seatIndex: 1 }), pending, host);
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 1, seatToken: '   ' }),
      pending,
      host,
    );
    expect(sock.sentJson()).toEqual([
      { type: 'room-error', status: 400, error: 'auth requires integer seatIndex and string seatToken' },
      { type: 'room-error', status: 403, error: 'Forbidden: invalid seat token' },
    ]);

    // Uninitialized room -> 404 and clears pendingAuthSockets
    const uninitHost = createMockHost({ isRoomInitialized: () => false });
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 1, seatToken: 'valid-token' }),
      pending,
      uninitHost,
    );
    expect(sock.sentJson()[2]).toEqual({
      type: 'room-error',
      status: 404,
      error: 'Room not initialized',
    });
    expect(pending.has(sock.ws)).toBe(false);

    // Invalid token -> 403 and clears pendingAuthSockets
    verifyResult = false;
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 1, seatToken: 'valid-token' }),
      pending,
      host,
    );
    expect(sock.sentJson()[3]).toEqual({
      type: 'room-error',
      status: 403,
      error: 'Forbidden: invalid seat token',
    });
    expect(pending.has(sock.ws)).toBe(false);

    // Valid token upgrades attachment and returns auth-ok
    verifyResult = true;
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 1, seatToken: 'valid-token' }),
      pending,
      host,
    );
    expect(sock.getAttachment()).toEqual({ role: 'human', seatIndex: 1 });
    expect(sock.sentJson()[4]).toEqual({
      type: 'auth-ok',
      seatIndex: 1,
      snapshot: { roomId: 'test-room', actionSeq: 0 },
    });
    expect(pending.has(sock.ws)).toBe(false);

    // Authenticated seat 1 cannot auth as seat 0 (409)
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'valid-token' }),
      pending,
      host,
    );
    expect(sock.sentJson()[5]).toEqual({
      type: 'room-error',
      status: 409,
      error: 'WebSocket is already authenticated to another seat',
    });

    // Post-await attachment change while hashSeatToken was pending triggers 409 and cleans up
    const racingAuthSock = createMockWs();
    const postRaceHost = createMockHost({
      isRoomInitialized: () => {
        // Simulate another path binding the socket to seat 2 while hashSeatToken awaited
        racingAuthSock.setAttachment({ role: 'human', seatIndex: 2 } satisfies WsAttachment);
        return true;
      },
    });
    await dispatchRoomWsMessage(
      racingAuthSock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'tok' }),
      pending,
      postRaceHost,
    );
    expect(racingAuthSock.sentJson()).toEqual([
      { type: 'room-error', status: 409, error: 'WebSocket is already authenticated to another seat' },
    ]);
    expect(pending.has(racingAuthSock.ws)).toBe(false);
  });

  test('rejects concurrent join/auth via pendingAuthSockets and always cleans up in finally', async () => {
    const pending = new WeakSet<WebSocket>();
    // Uninvited pending socket attempting join without inviteToken gets 401
    const uninvitedSock = createMockWs();
    await dispatchRoomWsMessage(
      uninvitedSock.ws,
      JSON.stringify({ type: 'join', playerName: 'NoInvite' }),
      pending,
      createMockHost(),
    );
    expect(uninvitedSock.sentJson()).toEqual([
      {
        type: 'room-error',
        status: 401,
        error: 'Unauthorized: room invite secret required to join',
      },
    ]);

    // Wrong inviteToken in WS join gets 403
    const badInviteJoinSock = createMockWs();
    await dispatchRoomWsMessage(
      badInviteJoinSock.ws,
      JSON.stringify({ type: 'join', playerName: 'WrongInvite', inviteToken: 'bad-inv' }),
      pending,
      createMockHost({ verifyInviteTokenHash: () => false }),
    );
    expect(badInviteJoinSock.sentJson()).toEqual([
      { type: 'room-error', status: 403, error: 'Forbidden: invalid room invite secret' },
    ]);

    // ws-auth-invite upgrades pending socket to invited and sends snapshot
    const inviteAuthSock = createMockWs();
    await dispatchRoomWsMessage(
      inviteAuthSock.ws,
      JSON.stringify({ type: 'auth', inviteToken: 'good-inv' }),
      pending,
      createMockHost(),
    );
    expect(inviteAuthSock.getAttachment()).toEqual(INVITED_ATTACHMENT);
    expect(inviteAuthSock.sentJson()).toEqual([
      { type: 'auth-ok', seatIndex: null, snapshot: { roomId: 'test-room', actionSeq: 0 } },
    ]);

    const sock = createMockWs({ initialAttachment: INVITED_ATTACHMENT });
    const deferredJoin = createDeferred<RoomWsActionOutcome>();

    const host = createMockHost({
      executeJoin: () => deferredJoin.promise,
    });

    // Start first join (stalls at executeJoin with sock in pendingAuthSockets)
    const join1Promise = dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'join', playerName: 'Alice' }),
      pending,
      host,
    );
    expect(pending.has(sock.ws)).toBe(true);

    // Concurrent second join AND concurrent auth while first join is in-flight both get 409
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'join', playerName: 'Bob' }),
      pending,
      host,
    );
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'tok' }),
      pending,
      host,
    );
    expect(sock.sentJson()).toEqual([
      {
        type: 'room-error',
        status: 409,
        error: 'Authentication or join already in progress for this WebSocket',
      },
      {
        type: 'room-error',
        status: 409,
        error: 'Authentication or join already in progress for this WebSocket',
      },
    ]);

    // Resolve first join -> receives seat-joined and cleans up pendingAuthSockets
    deferredJoin.resolve({
      ok: true,
      status: 200,
      seatIndex: 0,
      seatToken: 'tok-alice',
      snapshot: { roomId: 'test-room', seats: [{ seatIndex: 0 }], actionSeq: 0 },
    });
    await join1Promise;
    expect(pending.has(sock.ws)).toBe(false);
    expect(sock.sentJson()[2]).toEqual({
      type: 'seat-joined',
      seatIndex: 0,
      seatToken: 'tok-alice',
      snapshot: { roomId: 'test-room', seats: [{ seatIndex: 0 }], actionSeq: 0 },
    });

    // Already-bound socket attempting join gets 409 immediately
    sock.setAttachment({ role: 'human', seatIndex: 0 } satisfies WsAttachment);
    await dispatchRoomWsMessage(
      sock.ws,
      JSON.stringify({ type: 'join', playerName: 'Extra' }),
      pending,
      host,
    );
    expect(sock.sentJson()[3]).toEqual({
      type: 'room-error',
      status: 409,
      error: 'WebSocket is already authenticated to a seat',
    });

    // Failed join (ok: false without error string) uses fallback error and cleans up pending
    const failSock = createMockWs({ initialAttachment: INVITED_ATTACHMENT });
    const failJoinHost = createMockHost({
      executeJoin: () => Promise.resolve({ ok: false, status: 409 }),
    });
    await dispatchRoomWsMessage(
      failSock.ws,
      JSON.stringify({ type: 'join', playerName: 'Late' }),
      pending,
      failJoinHost,
    );
    expect(failSock.sentJson()).toEqual([
      { type: 'room-error', status: 409, error: 'Join failed' },
    ]);
    expect(pending.has(failSock.ws)).toBe(false);

    // Rejected executeJoin still releases pendingAuthSockets via finally!
    const throwingSock = createMockWs({ initialAttachment: INVITED_ATTACHMENT });
    const throwingHost = createMockHost({
      executeJoin: () => Promise.reject(new Error('storage boom')),
    });
    await expect(
      dispatchRoomWsMessage(
        throwingSock.ws,
        JSON.stringify({ type: 'join', playerName: 'Crash' }),
        pending,
        throwingHost,
      ),
    ).rejects.toThrow('storage boom');
    expect(pending.has(throwingSock.ws)).toBe(false);

    // Concurrent auth + join while an auth frame is already in-flight both get 409, and
    // throwing verifySeatTokenHash still releases pendingAuthSockets via finally!
    const authRaceSock = createMockWs();
    const authRaceHost = createMockHost({
      verifySeatTokenHash: () => true,
    });
    const authInFlight = dispatchRoomWsMessage(
      authRaceSock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'tok-0' }),
      pending,
      authRaceHost,
    );
    expect(pending.has(authRaceSock.ws)).toBe(true);
    await dispatchRoomWsMessage(
      authRaceSock.ws,
      JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'tok-0' }),
      pending,
      authRaceHost,
    );
    await dispatchRoomWsMessage(
      authRaceSock.ws,
      JSON.stringify({ type: 'join', playerName: 'Sneaky' }),
      pending,
      authRaceHost,
    );
    await authInFlight;
    expect(pending.has(authRaceSock.ws)).toBe(false);
    expect(authRaceSock.sentJson()).toEqual([
      {
        type: 'room-error',
        status: 409,
        error: 'Authentication or join already in progress for this WebSocket',
      },
      {
        type: 'room-error',
        status: 409,
        error: 'Authentication or join already in progress for this WebSocket',
      },
      {
        type: 'auth-ok',
        seatIndex: 0,
        snapshot: { roomId: 'test-room', actionSeq: 0 },
      },
    ]);

    const throwingAuthSock = createMockWs();
    const throwingAuthHost = createMockHost({
      verifySeatTokenHash: () => {
        throw new Error('verify boom');
      },
    });
    await expect(
      dispatchRoomWsMessage(
        throwingAuthSock.ws,
        JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'tok-0' }),
        pending,
        throwingAuthHost,
      ),
    ).rejects.toThrow('verify boom');
    expect(pending.has(throwingAuthSock.ws)).toBe(false);
  });
});
