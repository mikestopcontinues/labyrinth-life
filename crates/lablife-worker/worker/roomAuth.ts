/**
 * Pure WebCrypto and header/frame helpers for `GameRoom` per-seat Bearer-token authentication.
 *
 * Security invariants:
 * - Seat tokens are 32 cryptographically random bytes encoded as unpadded base64url (43 chars).
 * - Only fixed-length 32-byte SHA-256 digests are persisted in SQLite (`room_seat_tokens`).
 * - Verification always uses constant-time `crypto.subtle.timingSafeEqual` on equal-length
 *   32-byte buffers (including a dummy comparison when no row exists).
 */

export const SEAT_TOKEN_BYTES = 32;
export const SHA256_BYTES = 32;

const ZERO_SHA256 = new Uint8Array(SHA256_BYTES);

export type SeatRole = 'human' | 'bot';

export type WsAttachment =
  | { readonly role: 'spectator'; readonly seatIndex: null }
  | { readonly role: 'human'; readonly seatIndex: number };

export const SPECTATOR_ATTACHMENT: WsAttachment = {
  role: 'spectator',
  seatIndex: null,
};

export interface GeneratedSeatToken {
  readonly seatToken: string;
  readonly tokenSha256: Uint8Array;
}

export type SeatAuthEventKind = 'submit-action' | 'leave' | 'reconnect';

export type ParsedIncomingRoomFrame =
  | { readonly kind: 'join' }
  | { readonly kind: 'seat-event'; readonly eventType: SeatAuthEventKind; readonly seatIndex: number | null }
  | { readonly kind: 'ws-auth'; readonly seatIndex: number | null; readonly seatToken: string | null }
  | { readonly kind: 'invalid'; readonly error: string };

function encodeBase64Url(bytes: Uint8Array): string {
  let binary = '';
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

/**
 * Generates a fresh 256-bit random seat token and its 32-byte SHA-256 digest.
 * Must be awaited OUTSIDE synchronous `storage.transactionSync`.
 */
export async function generateSeatToken(): Promise<GeneratedSeatToken> {
  const randomBytes = new Uint8Array(SEAT_TOKEN_BYTES);
  crypto.getRandomValues(randomBytes);
  const seatToken = encodeBase64Url(randomBytes);
  const tokenSha256 = await hashSeatToken(seatToken);
  return { seatToken, tokenSha256 };
}

/**
 * Computes the fixed 32-byte SHA-256 digest of a raw seat token.
 * Must be awaited OUTSIDE synchronous `storage.transactionSync`.
 */
export async function hashSeatToken(token: string): Promise<Uint8Array> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(token));
  return new Uint8Array(digest);
}

/**
 * Returns a standalone `ArrayBuffer` copy suitable for SQLite `BLOB` binding.
 */
export function toBlobBuffer(bytes: Uint8Array): ArrayBuffer {
  const copy = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(copy).set(bytes);
  return copy;
}

/**
 * Constant-time comparison of a 32-byte candidate SHA-256 digest against a stored SQLite BLOB.
 * Performs a dummy constant-time compare when `stored` is missing or malformed.
 */
export function verifyTokenHash(
  providedHash: Uint8Array,
  stored: ArrayBuffer | Uint8Array | null,
): boolean {
  if (providedHash.byteLength !== SHA256_BYTES) {
    return false;
  }
  if (stored === null) {
    crypto.subtle.timingSafeEqual(providedHash, ZERO_SHA256);
    return false;
  }
  const storedBytes = stored instanceof Uint8Array ? stored : new Uint8Array(stored);
  if (storedBytes.byteLength !== SHA256_BYTES) {
    crypto.subtle.timingSafeEqual(providedHash, ZERO_SHA256);
    return false;
  }
  return crypto.subtle.timingSafeEqual(providedHash, storedBytes);
}

/**
 * Extracts `<token>` from `Authorization: Bearer <token>` (case-insensitive scheme).
 * Returns `null` if missing, malformed, blank, or containing whitespace inside the token.
 */
export function parseBearerToken(authorizationHeader: string | null): string | null {
  if (authorizationHeader === null) return null;
  const trimmed = authorizationHeader.trim();
  const spaceIdx = trimmed.indexOf(' ');
  if (spaceIdx <= 0) return null;
  const scheme = trimmed.slice(0, spaceIdx);
  if (scheme.toLowerCase() !== 'bearer') return null;
  const token = trimmed.slice(spaceIdx + 1).trim();
  if (token.length === 0 || /\s/.test(token)) return null;
  return token;
}

/**
 * Parses a strict seat index integer (`0..=255`) from an HTTP header value (e.g. `X-Seat-Index`).
 */
export function parseSeatIndexHeader(headerValue: string | null): number | null {
  if (headerValue === null) return null;
  const trimmed = headerValue.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const n = Number(trimmed);
  return Number.isInteger(n) && n >= 0 && n <= 255 ? n : null;
}

export function isValidSeatIndex(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 255;
}

function readObjectProp(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

/**
 * Validates and normalizes a deserialized DO WebSocket attachment (hibernation-safe).
 */
export function parseWsAttachment(raw: unknown): WsAttachment {
  if (typeof raw !== 'object' || raw === null) {
    return SPECTATOR_ATTACHMENT;
  }
  const role = readObjectProp(raw, 'role');
  const seatIndex = readObjectProp(raw, 'seatIndex');
  if (role === 'human' && isValidSeatIndex(seatIndex)) {
    return { role: 'human', seatIndex };
  }
  return SPECTATOR_ATTACHMENT;
}

/**
 * Inspects a raw JSON room event/WebSocket message to classify its auth requirements
 * BEFORE passing mutations into Rust WASM.
 */
export function parseIncomingRoomFrame(rawJson: string): ParsedIncomingRoomFrame {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    return { kind: 'invalid', error: 'Invalid room event JSON' };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { kind: 'invalid', error: 'Room event must be a JSON object' };
  }
  const eventType = readObjectProp(parsed, 'type');
  if (eventType === 'join') {
    return { kind: 'join' };
  }
  if (eventType === 'submit-action' || eventType === 'leave' || eventType === 'reconnect') {
    const seatIndex = readObjectProp(parsed, 'seatIndex');
    return {
      kind: 'seat-event',
      eventType,
      seatIndex: isValidSeatIndex(seatIndex) ? seatIndex : null,
    };
  }
  if (eventType === 'auth') {
    const seatIndex = readObjectProp(parsed, 'seatIndex');
    const seatToken = readObjectProp(parsed, 'seatToken');
    return {
      kind: 'ws-auth',
      seatIndex: isValidSeatIndex(seatIndex) ? seatIndex : null,
      seatToken: typeof seatToken === 'string' ? seatToken : null,
    };
  }
  return { kind: 'invalid', error: 'Unknown or missing room event type' };
}
