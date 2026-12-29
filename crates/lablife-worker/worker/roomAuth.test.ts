import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import {
  INVITED_ATTACHMENT,
  PENDING_ATTACHMENT,
  SEAT_TOKEN_BYTES,
  SHA256_BYTES,
  extractRoomCredential,
  generateSeatToken,
  hashSeatToken,
  isAllowedOrigin,
  isValidSeatIndex,
  parseBearerToken,
  parseIncomingRoomFrame,
  parseSeatIndexHeader,
  parseSecretHeader,
  parseWsAttachment,
  readOptionalEnvString,
  toBlobBuffer,
  verifyTokenHash,
} from './roomAuth.js';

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

function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

describe('worker/roomAuth token generation, hashing, and constant-time verification', () => {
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

  test('generateSeatToken produces distinct 256-bit unpadded base64url tokens with matching SHA-256 digests', async () => {
    expect(SEAT_TOKEN_BYTES).toBe(32);
    expect(SHA256_BYTES).toBe(32);

    const first = await generateSeatToken();
    const second = await generateSeatToken();

    // 32 random bytes in unpadded base64url is always 43 characters
    expect(first.seatToken).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(second.seatToken).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(first.seatToken).not.toBe(second.seatToken);

    expect(first.tokenSha256.byteLength).toBe(SHA256_BYTES);
    expect(await hashSeatToken(first.seatToken)).toEqual(first.tokenSha256);
    expect(await hashSeatToken(second.seatToken)).toEqual(second.tokenSha256);
    expect(first.tokenSha256).not.toEqual(second.tokenSha256);
  });

  test('hashSeatToken matches standard SHA-256 hex test vectors', async () => {
    expect(bytesToHex(await hashSeatToken(''))).toBe(
      'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    );
    expect(bytesToHex(await hashSeatToken('abc'))).toBe(
      'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
    );
  });

  test('toBlobBuffer copies subviews into a standalone ArrayBuffer', () => {
    const backing = new Uint8Array([9, 1, 2, 3, 4, 8]);
    const subview = backing.subarray(1, 5);
    const copy = toBlobBuffer(subview);
    expect(copy).toBeInstanceOf(ArrayBuffer);
    expect(copy.byteLength).toBe(4);
    expect(Array.from(new Uint8Array(copy))).toEqual([1, 2, 3, 4]);

    // Mutating original buffer does not affect standalone copy
    backing[1] = 99;
    expect(Array.from(new Uint8Array(copy))).toEqual([1, 2, 3, 4]);
  });

  test('verifyTokenHash handles valid, wrong token, empty, wrong length, and missing stored hashes', async () => {
    const { seatToken, tokenSha256 } = await generateSeatToken();
    const storedBlob = toBlobBuffer(tokenSha256);

    // Valid token against Uint8Array and ArrayBuffer
    expect(verifyTokenHash(await hashSeatToken(seatToken), tokenSha256)).toBe(true);
    expect(verifyTokenHash(await hashSeatToken(seatToken), storedBlob)).toBe(true);

    // Wrong token (single bit flip and distinct token)
    const flipped = new Uint8Array(tokenSha256);
    flipped[31] = (flipped[31] ?? 0) ^ 1;
    expect(verifyTokenHash(flipped, storedBlob)).toBe(false);
    expect(verifyTokenHash(await hashSeatToken('different-seat-token'), storedBlob)).toBe(false);

    // Empty token hash does not match a real seat token
    expect(verifyTokenHash(await hashSeatToken(''), storedBlob)).toBe(false);

    // Wrong providedHash lengths (empty, short, long) return false cleanly without calling timingSafeEqual
    timingSafeEqualSpy.mockClear();
    expect(verifyTokenHash(new Uint8Array(0), storedBlob)).toBe(false);
    expect(verifyTokenHash(new Uint8Array(31), storedBlob)).toBe(false);
    expect(verifyTokenHash(new Uint8Array(33), storedBlob)).toBe(false);
    expect(timingSafeEqualSpy).not.toHaveBeenCalled();

    // Missing stored hash (null) performs dummy constant-time compare and returns false
    timingSafeEqualSpy.mockClear();
    expect(verifyTokenHash(tokenSha256, null)).toBe(false);
    expect(timingSafeEqualSpy).toHaveBeenCalledTimes(1);

    // Malformed stored hash lengths perform dummy constant-time compare and return false
    timingSafeEqualSpy.mockClear();
    expect(verifyTokenHash(tokenSha256, new Uint8Array(0))).toBe(false);
    expect(verifyTokenHash(tokenSha256, new ArrayBuffer(16))).toBe(false);
    expect(verifyTokenHash(tokenSha256, new Uint8Array(33))).toBe(false);
    expect(timingSafeEqualSpy).toHaveBeenCalledTimes(3);
  });
});

describe('worker/roomAuth header, attachment, and frame parsers', () => {
  test('parseBearerToken extracts case-insensitive Bearer tokens and rejects malformed headers', () => {
    expect(parseBearerToken('Bearer abc123')).toBe('abc123');
    expect(parseBearerToken('bearer abc123')).toBe('abc123');
    expect(parseBearerToken('  BEARER   tok_A-1.2  ')).toBe('tok_A-1.2');

    expect(parseBearerToken(null)).toBeNull();
    expect(parseBearerToken('')).toBeNull();
    expect(parseBearerToken('   ')).toBeNull();
    expect(parseBearerToken('Bearer')).toBeNull();
    expect(parseBearerToken('Bearer   ')).toBeNull();
    expect(parseBearerToken('Basic abc123')).toBeNull();
    expect(parseBearerToken('Token abc123')).toBeNull();
    expect(parseBearerToken('Bearer two tokens')).toBeNull();
    expect(parseBearerToken('Bearer tab\ttoken')).toBeNull();
  });

  test('parseSeatIndexHeader and isValidSeatIndex accept strict 0..=255 integers only', () => {
    expect(parseSeatIndexHeader('0')).toBe(0);
    expect(parseSeatIndexHeader(' 42 ')).toBe(42);
    expect(parseSeatIndexHeader('255')).toBe(255);

    expect(parseSeatIndexHeader(null)).toBeNull();
    expect(parseSeatIndexHeader('')).toBeNull();
    expect(parseSeatIndexHeader('-1')).toBeNull();
    expect(parseSeatIndexHeader('256')).toBeNull();
    expect(parseSeatIndexHeader('1.5')).toBeNull();
    expect(parseSeatIndexHeader('1e2')).toBeNull();
    expect(parseSeatIndexHeader('0x10')).toBeNull();
    expect(parseSeatIndexHeader('+1')).toBeNull();
    expect(parseSeatIndexHeader('abc')).toBeNull();

    expect(isValidSeatIndex(0)).toBe(true);
    expect(isValidSeatIndex(255)).toBe(true);
    expect(isValidSeatIndex(-1)).toBe(false);
    expect(isValidSeatIndex(256)).toBe(false);
    expect(isValidSeatIndex(1.5)).toBe(false);
    expect(isValidSeatIndex(Number.NaN)).toBe(false);
    expect(isValidSeatIndex('0')).toBe(false);
  });

  test('parseWsAttachment normalizes human and invited attachments and falls back to pending', () => {
    expect(parseWsAttachment({ role: 'human', seatIndex: 0 })).toEqual({
      role: 'human',
      seatIndex: 0,
    });
    expect(parseWsAttachment({ role: 'human', seatIndex: 5 })).toEqual({
      role: 'human',
      seatIndex: 5,
    });
    expect(parseWsAttachment({ role: 'invited', seatIndex: null })).toEqual(INVITED_ATTACHMENT);

    expect(parseWsAttachment(null)).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment(undefined)).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment('human')).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment({ role: 'spectator', seatIndex: null })).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment({ role: 'bot', seatIndex: 0 })).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment({ role: 'human', seatIndex: -1 })).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment({ role: 'human', seatIndex: 256 })).toEqual(PENDING_ATTACHMENT);
    expect(parseWsAttachment({ role: 'human', seatIndex: '0' })).toEqual(PENDING_ATTACHMENT);

    // Inherited prototype properties must not authenticate a socket
    const inherited: unknown = Object.create({ role: 'human', seatIndex: 0 });
    expect(parseWsAttachment(inherited)).toEqual(PENDING_ATTACHMENT);
  });

  test('parseSecretHeader, extractRoomCredential, readOptionalEnvString, and isAllowedOrigin enforce strict boundaries', () => {
    expect(parseSecretHeader('  inv-token_123  ')).toBe('inv-token_123');
    expect(parseSecretHeader(null)).toBeNull();
    expect(parseSecretHeader('   ')).toBeNull();
    expect(parseSecretHeader('two words')).toBeNull();

    expect(extractRoomCredential('Bearer seat-tok', null)).toBe('seat-tok');
    expect(extractRoomCredential('Bearer seat-tok', 'inv-tok')).toBe('inv-tok');
    expect(extractRoomCredential(null, null)).toBeNull();

    expect(readOptionalEnvString({ ALLOWED_ORIGINS: ' https://play.example ' }, 'ALLOWED_ORIGINS')).toBe(
      'https://play.example',
    );
    expect(readOptionalEnvString({ ALLOWED_ORIGINS: '   ' }, 'ALLOWED_ORIGINS')).toBeUndefined();
    expect(readOptionalEnvString(null, 'ALLOWED_ORIGINS')).toBeUndefined();

    const prodUrl = new URL('https://play.labyrinth.life/api/rooms/r1/ws');
    expect(isAllowedOrigin(null, prodUrl)).toBe(true);
    expect(isAllowedOrigin('https://play.labyrinth.life', prodUrl)).toBe(true);
    expect(isAllowedOrigin('https://evil.example', prodUrl)).toBe(false);
    expect(isAllowedOrigin('http://localhost:4173', prodUrl)).toBe(false);
    expect(isAllowedOrigin('null', prodUrl)).toBe(false);
    expect(isAllowedOrigin('', prodUrl)).toBe(false);
    expect(isAllowedOrigin('https://play.labyrinth.life/path', prodUrl)).toBe(false);
    expect(
      isAllowedOrigin(
        'https://staging.labyrinth.life',
        prodUrl,
        'https://staging.labyrinth.life, https://other.labyrinth.life',
      ),
    ).toBe(true);
    expect(
      isAllowedOrigin(
        'https://staging.labyrinth.life.evil.com',
        prodUrl,
        'https://staging.labyrinth.life',
      ),
    ).toBe(false);

    // Local dev loopback host allows loopback dev origins but still rejects external cross-origins
    const devUrl = new URL('http://127.0.0.1:8787/api/rooms/r1/ws');
    expect(isAllowedOrigin('http://127.0.0.1:8787', devUrl)).toBe(true);
    expect(isAllowedOrigin('http://localhost:4173', devUrl)).toBe(true);
    expect(isAllowedOrigin('http://[::1]:4173', devUrl)).toBe(true);
    expect(isAllowedOrigin('https://evil.example', devUrl)).toBe(false);
    expect(isAllowedOrigin('https://user:pass@labyrinth.life', new URL('https://labyrinth.life/api/rooms/r1/ws'))).toBe(false);
    expect(isAllowedOrigin('http://user@127.0.0.1:8787', devUrl)).toBe(false);
  });

  test('parseIncomingRoomFrame classifies join, seat events, ws-auth, ws-auth-invite, and invalid payloads', () => {
    expect(parseIncomingRoomFrame('{not-json')).toEqual({
      kind: 'invalid',
      error: 'Invalid room event JSON',
    });
    expect(parseIncomingRoomFrame('null')).toEqual({
      kind: 'invalid',
      error: 'Room event must be a JSON object',
    });
    expect(parseIncomingRoomFrame('[]')).toEqual({
      kind: 'invalid',
      error: 'Room event must be a JSON object',
    });
    expect(parseIncomingRoomFrame('"join"')).toEqual({
      kind: 'invalid',
      error: 'Room event must be a JSON object',
    });
    expect(parseIncomingRoomFrame('{}')).toEqual({
      kind: 'invalid',
      error: 'Unknown or missing room event type',
    });
    expect(parseIncomingRoomFrame('{"type":"ping"}')).toEqual({
      kind: 'invalid',
      error: 'Unknown or missing room event type',
    });

    expect(parseIncomingRoomFrame('{"type":"join","playerName":"Mike"}')).toEqual({
      kind: 'join',
      inviteToken: null,
    });
    expect(
      parseIncomingRoomFrame('{"type":"join","playerName":"Mike","inviteToken":" inv-1 "}'),
    ).toEqual({
      kind: 'join',
      inviteToken: 'inv-1',
    });
    expect(
      parseIncomingRoomFrame('{"type":"submit-action","seatIndex":1,"action":{"type":"pass"}}'),
    ).toEqual({
      kind: 'seat-event',
      eventType: 'submit-action',
      seatIndex: 1,
    });
    expect(parseIncomingRoomFrame('{"type":"leave","seatIndex":0}')).toEqual({
      kind: 'seat-event',
      eventType: 'leave',
      seatIndex: 0,
    });
    expect(parseIncomingRoomFrame('{"type":"reconnect","seatIndex":999}')).toEqual({
      kind: 'seat-event',
      eventType: 'reconnect',
      seatIndex: null,
    });
    expect(
      parseIncomingRoomFrame('{"type":"auth","seatIndex":2,"seatToken":"tok-abc"}'),
    ).toEqual({
      kind: 'ws-auth',
      seatIndex: 2,
      seatToken: 'tok-abc',
    });
    expect(parseIncomingRoomFrame('{"type":"auth","inviteToken":" inv-xyz "}')).toEqual({
      kind: 'ws-auth-invite',
      inviteToken: 'inv-xyz',
    });
    expect(parseIncomingRoomFrame('{"type":"auth","seatIndex":-1,"seatToken":123}')).toEqual({
      kind: 'ws-auth',
      seatIndex: null,
      seatToken: null,
    });
  });
});
