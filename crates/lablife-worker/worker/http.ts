/**
 * Pure HTTP helpers for `crates/lablife-worker`: immutable caching headers,
 * RFC 9110 `If-None-Match` evaluation, bounded request body streaming, and
 * structured WASM error decoding.
 */

export const IMMUTABLE_CACHE_CONTROL = 'public, max-age=31536000, immutable';
export const REVALIDATE_CACHE_CONTROL = 'public, max-age=0, must-revalidate';
export const NO_STORE_HEADERS = { 'Cache-Control': 'no-store' } as const;

export function isImmutableModelId(modelId: string): boolean {
  const idx = modelId.lastIndexOf('.v');
  if (idx <= 0) return false;
  if (modelId.slice(0, idx).trim().length === 0) return false;
  const suffix = modelId.slice(idx + 2);
  return /^[1-9]\d*$/.test(suffix);
}

/**
 * Returns `true` only when `code` may legally be passed to `WebSocket.close(code, reason)`
 * without throwing `TypeError` (excluding RFC 6455 reserved/abnormal codes 1004, 1005, 1006,
 * 1015, unassigned 1016..=2999, and out-of-range values `< 1000 || >= 5000`).
 */
export function isSendableWebSocketCloseCode(code: number): boolean {
  if (!Number.isInteger(code)) return false;
  if (code < 1000 || code >= 5000) return false;
  if (code === 1004 || code === 1005 || code === 1006 || code === 1015) return false;
  if (code >= 1016 && code <= 2999) return false;
  return true;
}

export interface StructuredError {
  readonly status: number;
  readonly error: string;
}

export type IfNoneMatchResult = 'none' | 'wildcard' | 'match' | 'no-match';

export function rawJsonResponse(
  body: string,
  status = 200,
  extraHeaders: Record<string, string> = {},
): Response {
  return new Response(body, {
    status,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      ...extraHeaders,
    },
  });
}

export function jsonResponse(
  payload: unknown,
  status = 200,
  extraHeaders: Record<string, string> = {},
): Response {
  return rawJsonResponse(JSON.stringify(payload), status, extraHeaders);
}

export function notModifiedResponse(
  etag: string,
  cacheControl: string = REVALIDATE_CACHE_CONTROL,
  extraHeaders: Record<string, string> = {},
): Response {
  return new Response(null, {
    status: 304,
    headers: {
      ETag: etag,
      'Cache-Control': cacheControl,
      ...extraHeaders,
    },
  });
}

export function methodNotAllowed(
  allow: string,
  extraHeaders: Record<string, string> = {},
): Response {
  return jsonResponse({ error: `Method not allowed; expected ${allow}` }, 405, {
    Allow: allow,
    ...extraHeaders,
  });
}

export function checkIfNoneMatch(header: string | null, etag: string): IfNoneMatchResult {
  if (header === null) return 'none';
  const trimmed = header.trim();
  if (trimmed.length === 0) return 'none';
  if (trimmed === '*') return 'wildcard';
  const target = etag.startsWith('W/') ? etag.slice(2) : etag;
  for (const part of trimmed.split(',')) {
    const candidate = part.trim();
    const norm = candidate.startsWith('W/') ? candidate.slice(2) : candidate;
    if (norm === target) {
      return 'match';
    }
  }
  return 'no-match';
}

export function parseWasmError(err: unknown): StructuredError {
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
export async function readBoundedText(request: Request, maxBytes: number): Promise<string | null> {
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
      // Sequential stream chunks must be read iteratively to avoid recursion amplification.
      // oxlint-disable-next-line no-await-in-loop
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > maxBytes) {
        // oxlint-disable-next-line no-await-in-loop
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

export function decodeSegment(raw: string): string | null {
  try {
    return decodeURIComponent(raw);
  } catch {
    return null;
  }
}

/**
 * Parses trusted JSON produced by our Rust WASM / persisted DO SQLite boundaries.
 */
// oxlint-disable-next-line typescript/no-unnecessary-type-parameters -- typed boundary cast helper
export function parseTrustedJson<T>(raw: string): T {
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion -- trusted Rust/DO boundary payload
  return JSON.parse(raw) as T;
}
