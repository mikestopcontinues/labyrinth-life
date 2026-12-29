/**
 * Pure lifecycle, payload-validation, presence, alarm-TTL, and credential-verification
 * helpers extracted from `GameRoom` so every branch is unit-testable without a live DO runtime.
 */
import { parseWsAttachment, verifyTokenHash, type WsAttachment } from './roomAuth.js';

/** Default idle TTL (24 hours) after which an abandoned `GameRoom` wipes SQLite storage via `alarm()`. */
export const DEFAULT_ROOM_IDLE_TTL_MS = 24 * 60 * 60 * 1000;
/** Minimum elapsed interval before rewriting a DO alarm timestamp during active gameplay. */
export const ALARM_REFRESH_INTERVAL_MS = 5 * 60 * 1000;

/**
 * Parses an optional `ROOM_IDLE_TTL_MS` env override, clamping to at least 1 second and falling
 * back to `DEFAULT_ROOM_IDLE_TTL_MS` when unset or invalid.
 */
export function resolveIdleTtlMs(rawValue: string | undefined): number {
  if (rawValue !== undefined) {
    const parsed = Number(rawValue);
    if (Number.isFinite(parsed) && parsed >= 1000) {
      return Math.floor(parsed);
    }
  }
  return DEFAULT_ROOM_IDLE_TTL_MS;
}

interface ParsedRoomInitPayload {
  readonly seed: string;
  readonly maxPlayers: number;
  readonly targetPoints?: number;
  readonly rulesetJson?: string;
  readonly hostPlayerName?: string;
}

export type RoomInitParseResult =
  | { readonly ok: true; readonly value: ParsedRoomInitPayload }
  | { readonly ok: false; readonly error: string };

export type AlarmDecision =
  | { readonly action: 'expire' }
  | { readonly action: 'reschedule'; readonly nextAlarmMs: number };

export interface RoomActionRowLike {
  readonly seq: number;
  readonly seat_index: number;
  readonly action_json: string;
}

function readOwn(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

/**
 * Validates and parses the `POST /api/rooms/:id` initialization body.
 */
export function parseRoomInitPayload(rawBody: string): RoomInitParseResult {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return { ok: false, error: 'Invalid JSON body for room initialization' };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { ok: false, error: 'Room init requires { seed: string, maxPlayers: integer }' };
  }

  const seed = readOwn(parsed, 'seed');
  const maxPlayers = readOwn(parsed, 'maxPlayers');
  if (
    typeof seed !== 'string' ||
    typeof maxPlayers !== 'number' ||
    !Number.isInteger(maxPlayers) ||
    maxPlayers < 0 ||
    maxPlayers > 255
  ) {
    return { ok: false, error: 'Room init requires { seed: string, maxPlayers: integer }' };
  }

  const rawTargetPoints = readOwn(parsed, 'targetPoints');
  let targetPoints: number | undefined;
  if (rawTargetPoints !== undefined) {
    if (
      typeof rawTargetPoints !== 'number' ||
      !Number.isInteger(rawTargetPoints) ||
      rawTargetPoints < -32768 ||
      rawTargetPoints > 32767
    ) {
      return { ok: false, error: 'targetPoints must be a 16-bit integer when provided' };
    }
    targetPoints = rawTargetPoints;
  }

  const rawRuleset = readOwn(parsed, 'ruleset');
  let rulesetJson: string | undefined;
  if (rawRuleset !== undefined) {
    if (typeof rawRuleset !== 'object' || rawRuleset === null || Array.isArray(rawRuleset)) {
      return { ok: false, error: 'ruleset must be a JSON object when provided' };
    }
    rulesetJson = JSON.stringify(rawRuleset);
  }

  const rawHostName = readOwn(parsed, 'playerName') ?? readOwn(parsed, 'hostPlayerName');
  let hostPlayerName: string | undefined;
  if (rawHostName !== undefined) {
    if (typeof rawHostName !== 'string') {
      return { ok: false, error: 'playerName must be a string when provided' };
    }
    hostPlayerName = rawHostName;
  }

  return {
    ok: true,
    value: {
      seed,
      maxPlayers,
      ...(targetPoints !== undefined ? { targetPoints } : {}),
      ...(rulesetJson !== undefined ? { rulesetJson } : {}),
      ...(hostPlayerName !== undefined ? { hostPlayerName } : {}),
    },
  };
}

/**
 * Strips client-only `inviteToken` from a WS/HTTP `join` JSON frame before handing the pure
 * `RoomEvent::Join` payload to Rust WASM.
 */
export function stripInviteTokenFromJoinJson(rawJson: string): string {
  try {
    const parsed: unknown = JSON.parse(rawJson);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      return rawJson;
    }
    if (!Object.hasOwn(parsed, 'inviteToken')) {
      return rawJson;
    }
    const cleaned: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(parsed)) {
      if (key !== 'inviteToken') {
        cleaned[key] = value;
      }
    }
    return JSON.stringify(cleaned);
  } catch {
    return rawJson;
  }
}

/**
 * Returns `true` iff a WebSocket attachment has proved room membership (either as an invited
 * observer or an authenticated player seat) and is permitted to receive room snapshots.
 */
export function isAuthorizedWsRecipient(attachment: WsAttachment): boolean {
  return attachment.role === 'human' || attachment.role === 'invited';
}

/**
 * Returns `true` iff another distinct WebSocket in `sockets` is currently authenticated to `seatIndex`.
 * Prevents a closing/stale socket from marking a seat disconnected after a reconnect succeeded.
 */
export function hasOtherSocketForSeat(
  sockets: readonly WebSocket[],
  closingWs: WebSocket,
  seatIndex: number,
): boolean {
  for (const sock of sockets) {
    if (sock === closingWs) continue;
    const attachment = parseWsAttachment(sock.deserializeAttachment());
    if (attachment.role === 'human' && attachment.seatIndex === seatIndex) {
      return true;
    }
  }
  return false;
}

/**
 * Constant-time check verifying whether `providedHash` matches EITHER the room's invite digest
 * OR any persisted seat token digest (scans all rows without short-circuiting).
 */
export function verifyRoomAccessCredentials(
  providedHash: Uint8Array,
  inviteHash: ArrayBuffer | Uint8Array | null,
  seatHashes: readonly (ArrayBuffer | Uint8Array)[],
): boolean {
  let matched = verifyTokenHash(providedHash, inviteHash);
  for (const seatHash of seatHashes) {
    const seatMatch = verifyTokenHash(providedHash, seatHash);
    matched = matched || seatMatch;
  }
  return matched;
}

/**
 * Computes the next idle-expiration timestamp for `storage.setAlarm(...)`.
 */
export function computeIdleExpiryMs(nowMs: number, ttlMs = DEFAULT_ROOM_IDLE_TTL_MS): number {
  return nowMs + Math.max(1, ttlMs);
}

/**
 * Returns `true` when the DO alarm should be refreshed to extend idle expiration without
 * redundantly rewriting the alarm on every burst frame.
 */
export function shouldRefreshAlarm(
  nowMs: number,
  lastAlarmScheduledAtMs: number,
  refreshIntervalMs = ALARM_REFRESH_INTERVAL_MS,
): boolean {
  if (lastAlarmScheduledAtMs <= 0) return true;
  return nowMs - lastAlarmScheduledAtMs >= refreshIntervalMs;
}

/**
 * Evaluates whether a fired DO `alarm()` should wipe abandoned room storage or reschedule
 * because recent traffic extended `lastActiveMs`.
 */
export function evaluateAlarmExpiration(
  lastActiveMs: number | null,
  nowMs: number,
  ttlMs = DEFAULT_ROOM_IDLE_TTL_MS,
): AlarmDecision {
  if (lastActiveMs === null || !Number.isFinite(lastActiveMs)) {
    return { action: 'expire' };
  }
  const expiresAt = lastActiveMs + Math.max(1, ttlMs);
  if (nowMs >= expiresAt) {
    return { action: 'expire' };
  }
  return { action: 'reschedule', nextAlarmMs: expiresAt };
}

/**
 * Serializes a paginated `GET /api/rooms/:id/events` payload without re-parsing stored action JSON.
 */
export function buildRoomEventsListJson(
  roomId: string,
  actionSeq: number,
  rows: readonly RoomActionRowLike[],
  limit: number,
): string {
  const hasMore = rows.length > limit;
  const pageRows = hasMore ? rows.slice(0, limit) : rows;
  const parts = pageRows.map(
    (row) =>
      `{"seq":${String(row.seq)},"seatIndex":${String(row.seat_index)},"action":${row.action_json}}`,
  );
  return (
    `{"roomId":${JSON.stringify(roomId)},` +
    `"actionSeq":${String(actionSeq)},` +
    `"hasMore":${hasMore ? 'true' : 'false'},` +
    `"actions":[${parts.join(',')}]}`
  );
}
