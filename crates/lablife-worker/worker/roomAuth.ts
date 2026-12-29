/**
 * Pure WebCrypto, Origin-validation, and header/frame helpers for `GameRoom`
 * room-invite and per-seat Bearer-token authentication.
 *
 * Security invariants:
 * - Room invite secrets and seat tokens are 32 cryptographically random bytes encoded
 *   as unpadded base64url (43 chars).
 * - Only fixed-length 32-byte SHA-256 digests are persisted in SQLite (`room_meta`,
 *   `room_seat_tokens`).
 * - Verification always uses constant-time `crypto.subtle.timingSafeEqual` on equal-length
 *   32-byte buffers (including a dummy comparison when no row exists).
 */

export const SEAT_TOKEN_BYTES = 32;
export const SHA256_BYTES = 32;
export const ROOM_INVITE_HEADER = 'x-room-invite';
export const ROOM_CREATE_SECRET_HEADER = 'x-room-create-secret';

const ZERO_SHA256 = new Uint8Array(SHA256_BYTES);

export type WsAttachment =
  | { readonly role: 'pending'; readonly seatIndex: null }
  | { readonly role: 'invited'; readonly seatIndex: null }
  | { readonly role: 'human'; readonly seatIndex: number };

export const PENDING_ATTACHMENT: WsAttachment = {
  role: 'pending',
  seatIndex: null,
};

export const INVITED_ATTACHMENT: WsAttachment = {
  role: 'invited',
  seatIndex: null,
};

export interface GeneratedSeatToken {
  readonly seatToken: string;
  readonly tokenSha256: Uint8Array;
}

type SeatAuthEventKind = 'submit-action' | 'leave' | 'reconnect';

export type ParsedIncomingRoomFrame =
  | { readonly kind: 'join'; readonly inviteToken: string | null }
  | {
      readonly kind: 'seat-event';
      readonly eventType: SeatAuthEventKind;
      readonly seatIndex: number | null;
    }
  | {
      readonly kind: 'ws-auth';
      readonly seatIndex: number | null;
      readonly seatToken: string | null;
    }
  | { readonly kind: 'ws-auth-invite'; readonly inviteToken: string }
  | { readonly kind: 'invalid'; readonly error: string };

function encodeBase64Url(bytes: Uint8Array): string {
  let binary = '';
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

/**
 * Generates a fresh 256-bit random secret token and its 32-byte SHA-256 digest.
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
 * Computes the fixed 32-byte SHA-256 digest of a raw secret token.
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
 * Parses a raw secret token from a dedicated header (e.g. `X-Room-Invite`, `X-Room-Create-Secret`).
 * Rejects missing, blank, or whitespace-containing values.
 */
export function parseSecretHeader(headerValue: string | null): string | null {
  if (headerValue === null) return null;
  const trimmed = headerValue.trim();
  if (trimmed.length === 0 || /\s/.test(trimmed)) return null;
  return trimmed;
}

/**
 * Extracts a room credential from `X-Room-Invite` or `Authorization: Bearer <token>`.
 */
export function extractRoomCredential(
  authorizationHeader: string | null,
  inviteHeader: string | null,
): string | null {
  return parseSecretHeader(inviteHeader) ?? parseBearerToken(authorizationHeader);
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
 * Safely reads a non-empty optional string binding/secret from Cloudflare Worker `env`.
 */
export function readOptionalEnvString(env: unknown, key: string): string | undefined {
  if (typeof env !== 'object' || env === null || !Object.hasOwn(env, key)) {
    return undefined;
  }
  const value = Reflect.get(env, key);
  if (typeof value !== 'string') return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

function isLoopbackHostname(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  return lower === 'localhost' || lower === '127.0.0.1' || lower === '[::1]' || lower === '::1';
}

function parseExactOrigin(raw: string): URL | null {
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.toLowerCase() === 'null') return null;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
    if (parsed.origin === 'null') return null;
    // Reject Origins carrying userinfo, paths, queries, or fragments (RFC 6454 serialized origins have none).
    if (
      parsed.username !== '' ||
      parsed.password !== '' ||
      parsed.pathname !== '/' ||
      parsed.search !== '' ||
      parsed.hash !== ''
    ) {
      return null;
    }
    if (trimmed.endsWith('/')) return null;
    return parsed;
  } catch {
    return null;
  }
}

/**
 * Validates an HTTP/WebSocket `Origin` header against same-origin, configured `ALLOWED_ORIGINS`
 * (comma-separated exact origins), and local dev loopback origins (only when the Worker request
 * itself targets a loopback host).
 *
 * Non-browser clients that omit `Origin` (`originHeader === null`) are permitted; any present
 * malformed, `null`, or cross-origin value is rejected (`false`).
 */
export function isAllowedOrigin(
  originHeader: string | null,
  requestUrl: URL,
  configuredOriginsRaw?: string,
): boolean {
  if (originHeader === null) return true;
  const originUrl = parseExactOrigin(originHeader);
  if (originUrl === null) return false;
  if (originUrl.origin === requestUrl.origin) return true;

  if (configuredOriginsRaw) {
    for (const candidate of configuredOriginsRaw.split(',')) {
      const allowedUrl = parseExactOrigin(candidate);
      if (allowedUrl !== null && allowedUrl.origin === originUrl.origin) {
        return true;
      }
    }
  }

  if (isLoopbackHostname(requestUrl.hostname) && isLoopbackHostname(originUrl.hostname)) {
    return true;
  }

  return false;
}

/**
 * Validates and normalizes a deserialized DO WebSocket attachment (hibernation-safe).
 */
export function parseWsAttachment(raw: unknown): WsAttachment {
  if (typeof raw !== 'object' || raw === null) {
    return PENDING_ATTACHMENT;
  }
  const role = readObjectProp(raw, 'role');
  const seatIndex = readObjectProp(raw, 'seatIndex');
  if (role === 'human' && isValidSeatIndex(seatIndex)) {
    return { role: 'human', seatIndex };
  }
  if (role === 'invited') {
    return INVITED_ATTACHMENT;
  }
  return PENDING_ATTACHMENT;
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
    const rawInvite = readObjectProp(parsed, 'inviteToken');
    const inviteToken =
      typeof rawInvite === 'string' && rawInvite.trim().length > 0 ? rawInvite.trim() : null;
    return { kind: 'join', inviteToken };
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
    const inviteToken = readObjectProp(parsed, 'inviteToken');
    if (
      seatIndex === undefined &&
      seatToken === undefined &&
      typeof inviteToken === 'string' &&
      inviteToken.trim().length > 0
    ) {
      return { kind: 'ws-auth-invite', inviteToken: inviteToken.trim() };
    }
    return {
      kind: 'ws-auth',
      seatIndex: isValidSeatIndex(seatIndex) ? seatIndex : null,
      seatToken: typeof seatToken === 'string' ? seatToken : null,
    };
  }
  return { kind: 'invalid', error: 'Unknown or missing room event type' };
}
