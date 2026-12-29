import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import {
  INVITED_ATTACHMENT,
  PENDING_ATTACHMENT,
  generateSeatToken,
  hashSeatToken,
  toBlobBuffer,
  type WsAttachment,
} from './roomAuth.js';
import {
  ALARM_REFRESH_INTERVAL_MS,
  DEFAULT_ROOM_IDLE_TTL_MS,
  buildRoomEventsListJson,
  computeIdleExpiryMs,
  evaluateAlarmExpiration,
  hasOtherSocketForSeat,
  isAuthorizedWsRecipient,
  parseRoomInitPayload,
  shouldRefreshAlarm,
  stripInviteTokenFromJoinJson,
  verifyRoomAccessCredentials,
} from './roomLifecycle.js';

function toUint8View(input: ArrayBuffer | ArrayBufferView): Uint8Array {
  if (input instanceof ArrayBuffer) {
    return new Uint8Array(input);
  }
  return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
}

function workerTimingSafeEqual(
  a: ArrayBuffer | ArrayBufferView,
  b: ArrayBuffer | ArrayBufferView,
): boolean {
  const left = toUint8View(a);
  const right = toUint8View(b);
  if (left.byteLength !== right.byteLength) {
    throw new TypeError('Input buffers must have the same byte length');
  }
  let diff = 0;
  for (let i = 0; i < left.byteLength; i += 1) {
    diff |= (left[i] ?? 0) ^ (right[i] ?? 0);
  }
  return diff === 0;
}

function makeAttachedSocket(attachment: unknown): WebSocket {
  return {
    deserializeAttachment: () => attachment,
  } as unknown as WebSocket;
}

describe('worker/roomLifecycle room init & join payload helpers', () => {
  test('parseRoomInitPayload validates required and optional fields cleanly', () => {
    expect(parseRoomInitPayload('{bad-json')).toEqual({
      ok: false,
      error: 'Invalid JSON body for room initialization',
    });
    expect(parseRoomInitPayload('null')).toEqual({
      ok: false,
      error: 'Room init requires { seed: string, maxPlayers: integer }',
    });
    expect(parseRoomInitPayload('[]')).toEqual({
      ok: false,
      error: 'Room init requires { seed: string, maxPlayers: integer }',
    });
    expect(parseRoomInitPayload(JSON.stringify({ seed: 's1', maxPlayers: 300 }))).toEqual({
      ok: false,
      error: 'Room init requires { seed: string, maxPlayers: integer }',
    });
    expect(
      parseRoomInitPayload(JSON.stringify({ seed: 's1', maxPlayers: 2, targetPoints: 1.5 })),
    ).toEqual({
      ok: false,
      error: 'targetPoints must be a 16-bit integer when provided',
    });
    expect(
      parseRoomInitPayload(JSON.stringify({ seed: 's1', maxPlayers: 2, targetPoints: 40_000 })),
    ).toEqual({
      ok: false,
      error: 'targetPoints must be a 16-bit integer when provided',
    });
    expect(
      parseRoomInitPayload(JSON.stringify({ seed: 's1', maxPlayers: 2, ruleset: 'invalid' })),
    ).toEqual({
      ok: false,
      error: 'ruleset must be a JSON object when provided',
    });
    expect(
      parseRoomInitPayload(JSON.stringify({ seed: 's1', maxPlayers: 2, playerName: 123 })),
    ).toEqual({
      ok: false,
      error: 'playerName must be a string when provided',
    });

    expect(parseRoomInitPayload(JSON.stringify({ seed: 'seed-a', maxPlayers: 3 }))).toEqual({
      ok: true,
      value: { seed: 'seed-a', maxPlayers: 3 },
    });

    expect(
      parseRoomInitPayload(
        JSON.stringify({
          seed: 'seed-b',
          maxPlayers: 4,
          targetPoints: 18,
          ruleset: { marketMode: 'open2' },
          playerName: 'Mike',
        }),
      ),
    ).toEqual({
      ok: true,
      value: {
        seed: 'seed-b',
        maxPlayers: 4,
        targetPoints: 18,
        rulesetJson: '{"marketMode":"open2"}',
        hostPlayerName: 'Mike',
      },
    });

    expect(
      parseRoomInitPayload(
        JSON.stringify({
          seed: 'seed-c',
          maxPlayers: 2,
          hostPlayerName: 'Aria',
        }),
      ),
    ).toEqual({
      ok: true,
      value: {
        seed: 'seed-c',
        maxPlayers: 2,
        hostPlayerName: 'Aria',
      },
    });
  });

  test('stripInviteTokenFromJoinJson removes inviteToken while leaving non-objects/clean frames untouched', () => {
    expect(
      stripInviteTokenFromJoinJson(
        JSON.stringify({ type: 'join', playerName: 'Mike', inviteToken: 'secret-123' }),
      ),
    ).toBe('{"type":"join","playerName":"Mike"}');
    expect(stripInviteTokenFromJoinJson('{"type":"join","playerName":"Mike"}')).toBe(
      '{"type":"join","playerName":"Mike"}',
    );
    expect(stripInviteTokenFromJoinJson('[]')).toBe('[]');
    expect(stripInviteTokenFromJoinJson('{invalid')).toBe('{invalid');
  });
});

describe('worker/roomLifecycle presence, alarm TTL, and credential scanning', () => {
  let originalDescriptor: PropertyDescriptor | undefined;
  let timingSafeEqualSpy: ReturnType<typeof vi.fn<typeof workerTimingSafeEqual>>;

  beforeEach(() => {
    originalDescriptor = Object.getOwnPropertyDescriptor(crypto.subtle, 'timingSafeEqual');
    timingSafeEqualSpy = vi.fn(workerTimingSafeEqual);
    Object.defineProperty(crypto.subtle, 'timingSafeEqual', {
      value: timingSafeEqualSpy,
      configurable: true,
      writable: true,
    });
  });

  afterEach(() => {
    if (originalDescriptor !== undefined) {
      Object.defineProperty(crypto.subtle, 'timingSafeEqual', originalDescriptor);
    } else {
      Reflect.deleteProperty(crypto.subtle, 'timingSafeEqual');
    }
  });

  test('isAuthorizedWsRecipient blocks pending sockets and permits invited & human sockets', () => {
    expect(isAuthorizedWsRecipient(PENDING_ATTACHMENT)).toBe(false);
    expect(isAuthorizedWsRecipient(INVITED_ATTACHMENT)).toBe(true);
    expect(isAuthorizedWsRecipient({ role: 'human', seatIndex: 0 })).toBe(true);
  });

  test('hasOtherSocketForSeat distinguishes active sibling sockets from the closing socket', () => {
    const s0a = makeAttachedSocket({ role: 'human', seatIndex: 0 } satisfies WsAttachment);
    const s0b = makeAttachedSocket({ role: 'human', seatIndex: 0 } satisfies WsAttachment);
    const s1 = makeAttachedSocket({ role: 'human', seatIndex: 1 } satisfies WsAttachment);
    const invited = makeAttachedSocket(INVITED_ATTACHMENT);

    expect(hasOtherSocketForSeat([s0a, s1, invited], s0a, 0)).toBe(false);
    expect(hasOtherSocketForSeat([s0a, s0b, s1], s0a, 0)).toBe(true);
    expect(hasOtherSocketForSeat([s0a, s1], s1, 1)).toBe(false);
  });

  test('verifyRoomAccessCredentials scans invite and all seat hashes in constant time without short-circuiting', async () => {
    const invite = await generateSeatToken();
    const seat0 = await generateSeatToken();
    const seat1 = await generateSeatToken();
    const inviteBlob = toBlobBuffer(invite.tokenSha256);
    const seatBlobs = [toBlobBuffer(seat0.tokenSha256), toBlobBuffer(seat1.tokenSha256)];

    // Matching invite still scans every seat blob (1 + 2 = 3 constant-time comparisons)
    timingSafeEqualSpy.mockClear();
    expect(verifyRoomAccessCredentials(invite.tokenSha256, inviteBlob, seatBlobs)).toBe(true);
    expect(timingSafeEqualSpy).toHaveBeenCalledTimes(3);

    // Matching seat1 succeeds and scans all 3 hashes
    timingSafeEqualSpy.mockClear();
    expect(verifyRoomAccessCredentials(seat1.tokenSha256, inviteBlob, seatBlobs)).toBe(true);
    expect(timingSafeEqualSpy).toHaveBeenCalledTimes(3);

    // Wrong token fails after scanning all 3 hashes
    timingSafeEqualSpy.mockClear();
    expect(
      verifyRoomAccessCredentials(await hashSeatToken('wrong-token'), inviteBlob, seatBlobs),
    ).toBe(false);
    expect(timingSafeEqualSpy).toHaveBeenCalledTimes(3);
  });

  test('alarm TTL helpers schedule, debounce, reschedule active rooms, and expire abandoned rooms', () => {
    expect(computeIdleExpiryMs(1_000)).toBe(1_000 + DEFAULT_ROOM_IDLE_TTL_MS);
    expect(computeIdleExpiryMs(1_000, 5_000)).toBe(6_000);
    expect(computeIdleExpiryMs(1_000, 0)).toBe(1_001);

    expect(shouldRefreshAlarm(10_000, 0)).toBe(true);
    expect(shouldRefreshAlarm(10_000 + ALARM_REFRESH_INTERVAL_MS - 1, 10_000)).toBe(false);
    expect(shouldRefreshAlarm(10_000 + ALARM_REFRESH_INTERVAL_MS, 10_000)).toBe(true);

    // Uninitialized / invalid lastActiveMs expires immediately
    expect(evaluateAlarmExpiration(null, 50_000, 10_000)).toEqual({ action: 'expire' });
    expect(evaluateAlarmExpiration(Number.NaN, 50_000, 10_000)).toEqual({ action: 'expire' });

    // Active room reschedules to exact lastActiveMs + ttlMs
    expect(evaluateAlarmExpiration(45_000, 50_000, 10_000)).toEqual({
      action: 'reschedule',
      nextAlarmMs: 55_000,
    });

    // Abandoned room at or past expiry triggers deleteAll cleanup
    expect(evaluateAlarmExpiration(40_000, 50_000, 10_000)).toEqual({ action: 'expire' });
    expect(evaluateAlarmExpiration(30_000, 50_000, 10_000)).toEqual({ action: 'expire' });
  });

  test('buildRoomEventsListJson paginates rows and preserves raw action JSON without re-parsing', () => {
    const rows = [
      { seq: 1, seat_index: 0, action_json: '{"SetupGoal":{"card_id":12}}' },
      { seq: 2, seat_index: 1, action_json: '{"SetupGoal":{"card_id":24}}' },
    ];
    expect(JSON.parse(buildRoomEventsListJson('room-1', 2, rows, 1))).toEqual({
      roomId: 'room-1',
      actionSeq: 2,
      hasMore: true,
      actions: [{ seq: 1, seatIndex: 0, action: { SetupGoal: { card_id: 12 } } }],
    });
    expect(JSON.parse(buildRoomEventsListJson('room-1', 2, rows, 2))).toEqual({
      roomId: 'room-1',
      actionSeq: 2,
      hasMore: false,
      actions: [
        { seq: 1, seatIndex: 0, action: { SetupGoal: { card_id: 12 } } },
        { seq: 2, seatIndex: 1, action: { SetupGoal: { card_id: 24 } } },
      ],
    });
  });
});
