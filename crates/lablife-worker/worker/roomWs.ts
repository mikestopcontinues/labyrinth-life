/**
 * WebSocket frame decoding, snapshot broadcasting, safe-close, and incoming frame dispatch
 * helpers shared by `GameRoom`.
 */
import { isSendableWebSocketCloseCode } from './http.js';
import {
  hashSeatToken,
  parseIncomingRoomFrame,
  parseWsAttachment,
  type WsAttachment,
} from './roomAuth.js';

export interface RoomWsActionOutcome {
  readonly ok: boolean;
  readonly status: number;
  readonly snapshot?: unknown;
  readonly seatIndex?: number;
  readonly seatToken?: string;
  readonly error?: string;
}

export interface RoomWsHost {
  readonly maxBodyBytes: number;
  isRoomInitialized(): boolean;
  getSnapshotOrNull(): unknown;
  verifySeatTokenHash(seatIndex: number, providedHash: Uint8Array): boolean;
  executeJoin(eventJson: string, joiningWs: WebSocket): Promise<RoomWsActionOutcome>;
  applyAuthorizedWsEvent(seatIndex: number, eventJson: string): RoomWsActionOutcome;
}

export function hasTokenQueryParam(url: URL): boolean {
  for (const key of url.searchParams.keys()) {
    if (key.toLowerCase().includes('token')) {
      return true;
    }
  }
  return false;
}

export function decodeBoundedWsMessage(
  message: string | ArrayBuffer,
  maxBytes: number,
): string | null {
  if (typeof message === 'string') {
    if (message.length > maxBytes) return null;
    if (new TextEncoder().encode(message).byteLength > maxBytes) return null;
    return message;
  }
  if (message.byteLength > maxBytes) return null;
  return new TextDecoder().decode(message);
}

export function sendWsJson(ws: WebSocket, payload: unknown): void {
  try {
    ws.send(JSON.stringify(payload));
  } catch {
    // Ignore already-closed sockets
  }
}

export function sendWsError(ws: WebSocket, status: number, error: string): void {
  sendWsJson(ws, { type: 'room-error', status, error });
}

export function sendWsSnapshotOrClose(
  ws: WebSocket,
  snapshot: unknown,
  failureReason: string,
): void {
  try {
    ws.send(JSON.stringify({ type: 'room-snapshot', snapshot }));
  } catch {
    try {
      ws.close(1011, failureReason);
    } catch {
      // Ignore already-closed sockets
    }
  }
}

export function broadcastWsSnapshot(
  sockets: readonly WebSocket[],
  snapshot: unknown,
  excludeWs?: WebSocket,
): void {
  const frame = JSON.stringify({ type: 'room-snapshot', snapshot });
  for (const ws of sockets) {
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

export function closeWsSafely(ws: WebSocket, code: number, reason: string): void {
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

export async function dispatchRoomWsMessage(
  ws: WebSocket,
  message: string | ArrayBuffer,
  pendingAuthSockets: WeakSet<WebSocket>,
  host: RoomWsHost,
): Promise<void> {
  const text = decodeBoundedWsMessage(message, host.maxBodyBytes);
  if (text === null) {
    sendWsError(ws, 413, `Room message exceeds maximum size of ${host.maxBodyBytes} bytes`);
    return;
  }

  const frame = parseIncomingRoomFrame(text);
  if (frame.kind === 'invalid') {
    sendWsError(ws, 400, frame.error);
    return;
  }

  if (frame.kind === 'ws-auth') {
    if (frame.seatIndex === null || frame.seatToken === null) {
      sendWsError(ws, 400, 'auth requires integer seatIndex and string seatToken');
      return;
    }
    const trimmedToken = frame.seatToken.trim();
    if (trimmedToken.length === 0) {
      sendWsError(ws, 403, 'Forbidden: invalid seat token');
      return;
    }
    if (pendingAuthSockets.has(ws)) {
      sendWsError(ws, 409, 'Authentication or join already in progress for this WebSocket');
      return;
    }
    const preAttachment = parseWsAttachment(ws.deserializeAttachment());
    if (preAttachment.role === 'human' && preAttachment.seatIndex !== frame.seatIndex) {
      sendWsError(ws, 409, 'WebSocket is already authenticated to another seat');
      return;
    }
    pendingAuthSockets.add(ws);
    try {
      const providedHash = await hashSeatToken(trimmedToken);
      if (!host.isRoomInitialized()) {
        sendWsError(ws, 404, 'Room not initialized');
        return;
      }
      const postAttachment = parseWsAttachment(ws.deserializeAttachment());
      if (postAttachment.role === 'human' && postAttachment.seatIndex !== frame.seatIndex) {
        sendWsError(ws, 409, 'WebSocket is already authenticated to another seat');
        return;
      }
      if (!host.verifySeatTokenHash(frame.seatIndex, providedHash)) {
        sendWsError(ws, 403, 'Forbidden: invalid seat token');
        return;
      }
      ws.serializeAttachment({
        role: 'human',
        seatIndex: frame.seatIndex,
      } satisfies WsAttachment);
      sendWsJson(ws, {
        type: 'auth-ok',
        seatIndex: frame.seatIndex,
        snapshot: host.getSnapshotOrNull(),
      });
    } finally {
      pendingAuthSockets.delete(ws);
    }
    return;
  }

  const attachment = parseWsAttachment(ws.deserializeAttachment());

  if (frame.kind === 'join') {
    if (pendingAuthSockets.has(ws)) {
      sendWsError(ws, 409, 'Authentication or join already in progress for this WebSocket');
      return;
    }
    if (attachment.role === 'human') {
      sendWsError(ws, 409, 'WebSocket is already authenticated to a seat');
      return;
    }
    pendingAuthSockets.add(ws);
    try {
      const joined = await host.executeJoin(text, ws);
      if (!joined.ok || joined.seatIndex === undefined || joined.seatToken === undefined) {
        sendWsError(ws, joined.status, joined.error ?? 'Join failed');
        return;
      }
      sendWsJson(ws, {
        type: 'seat-joined',
        seatIndex: joined.seatIndex,
        seatToken: joined.seatToken,
        snapshot: joined.snapshot,
      });
    } finally {
      pendingAuthSockets.delete(ws);
    }
    return;
  }

  // Seat-authenticated WS mutation (`submit-action`, `leave`, `reconnect`).
  if (attachment.role !== 'human' || attachment.seatIndex === null) {
    sendWsError(ws, 401, 'Unauthorized: authenticate as a seat before mutating room state');
    return;
  }
  if (frame.seatIndex === null) {
    sendWsError(ws, 400, 'seatIndex must be an integer between 0 and 255');
    return;
  }
  if (attachment.seatIndex !== frame.seatIndex) {
    sendWsError(ws, 403, 'Forbidden: cannot act for another seat');
    return;
  }
  const outcome = host.applyAuthorizedWsEvent(attachment.seatIndex, text);
  if (!outcome.ok) {
    sendWsError(ws, outcome.status, outcome.error ?? 'Room event failed');
  }
}
