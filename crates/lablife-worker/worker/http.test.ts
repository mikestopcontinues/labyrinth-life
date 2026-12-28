import { describe, expect, test } from 'vitest';
import {
  IMMUTABLE_CACHE_CONTROL,
  NO_STORE_HEADERS,
  REVALIDATE_CACHE_CONTROL,
  checkIfNoneMatch,
  decodeSegment,
  isImmutableModelId,
  isSendableWebSocketCloseCode,
  jsonResponse,
  methodNotAllowed,
  notModifiedResponse,
  parseTrustedJson,
  parseWasmError,
  rawJsonResponse,
  readBoundedText,
} from './http.js';

function makeStreamingRequest(
  chunks: readonly Uint8Array[],
  headers: Record<string, string> = {},
): {
  readonly request: Request;
  readonly stats: { pulls: number; cancelled: boolean };
} {
  let index = 0;
  const stats = { pulls: 0, cancelled: false };
  const stream = new ReadableStream<Uint8Array>(
    {
      pull(controller) {
        stats.pulls += 1;
        const next = chunks[index];
        if (next === undefined) {
          controller.close();
          return;
        }
        index += 1;
        controller.enqueue(next);
      },
      cancel() {
        stats.cancelled = true;
      },
    },
    { highWaterMark: 0 },
  );
  const init: RequestInit & { duplex?: 'half' } = {
    method: 'POST',
    headers,
    body: stream,
    duplex: 'half',
  };
  return {
    request: new Request('https://example.test/api/test', init),
    stats,
  };
}

describe('worker/http readBoundedText', () => {
  test('returns empty string for bodyless requests', async () => {
    const req = new Request('https://example.test/api/health', { method: 'GET' });
    await expect(readBoundedText(req, 16)).resolves.toBe('');
  });

  test('accepts payloads at the exact UTF-8 byte limit and rejects one byte over', async () => {
    const exactBytes = new TextEncoder().encode('hello');
    const exact = makeStreamingRequest([exactBytes]);
    await expect(readBoundedText(exact.request, 5)).resolves.toBe('hello');
    expect(exact.stats.cancelled).toBe(false);

    const overBytes = new TextEncoder().encode('hello!');
    const over = makeStreamingRequest([overBytes]);
    await expect(readBoundedText(over.request, 5)).resolves.toBeNull();
    expect(over.stats.cancelled).toBe(true);
  });

  test('short-circuits on Content-Length over limit without reading body stream', async () => {
    const chunk = new TextEncoder().encode('abcdefghij');
    const { request, stats } = makeStreamingRequest([chunk], { 'Content-Length': '10' });
    await expect(readBoundedText(request, 9)).resolves.toBeNull();
    expect(stats.pulls).toBe(0);
  });

  test('falls back to bounded streaming when Content-Length is non-numeric or under limit', async () => {
    const chunk = new TextEncoder().encode('ok');
    const badHeader = makeStreamingRequest([chunk], { 'Content-Length': 'not-a-number' });
    await expect(readBoundedText(badHeader.request, 8)).resolves.toBe('ok');

    // Lying small Content-Length header still gets enforced on streamed bytes (413 path)
    const lyingHeader = makeStreamingRequest(
      [new TextEncoder().encode('1234'), new TextEncoder().encode('5678'), new TextEncoder().encode('9')],
      { 'Content-Length': '4' },
    );
    await expect(readBoundedText(lyingHeader.request, 6)).resolves.toBeNull();
    expect(lyingHeader.stats.cancelled).toBe(true);
    expect(lyingHeader.stats.pulls).toBe(2);
  });

  test('enforces byte limits on multi-byte UTF-8 characters and merges split sequences cleanly', async () => {
    // '🚀' is 2 UTF-16 code units but 4 UTF-8 bytes
    const rocketBytes = new TextEncoder().encode('🚀');
    expect(rocketBytes.byteLength).toBe(4);

    const exact = makeStreamingRequest([rocketBytes]);
    await expect(readBoundedText(exact.request, 4)).resolves.toBe('🚀');

    const over = makeStreamingRequest([rocketBytes]);
    await expect(readBoundedText(over.request, 3)).resolves.toBeNull();
    expect(over.stats.cancelled).toBe(true);

    // Split 4-byte UTF-8 sequence across two chunks at byte boundary 2+2
    const split = makeStreamingRequest([rocketBytes.slice(0, 2), rocketBytes.slice(2)]);
    await expect(readBoundedText(split.request, 4)).resolves.toBe('🚀');

    // Mixed ASCII + 2-byte UTF-8 ('é' = 2 bytes): 'aé' = 3 bytes
    const cafeBytes = new TextEncoder().encode('aé');
    expect(cafeBytes.byteLength).toBe(3);
    const exactMixed = makeStreamingRequest([cafeBytes]);
    await expect(readBoundedText(exactMixed.request, 3)).resolves.toBe('aé');
    const overMixed = makeStreamingRequest([cafeBytes]);
    await expect(readBoundedText(overMixed.request, 2)).resolves.toBeNull();
  });
});

describe('worker/http responses & headers', () => {
  test('jsonResponse and rawJsonResponse serialize JSON with status and NO_STORE_HEADERS', async () => {
    const okRes = jsonResponse({ ok: true, count: 2 });
    expect(okRes.status).toBe(200);
    expect(okRes.headers.get('content-type')).toBe('application/json; charset=utf-8');
    expect(okRes.headers.get('cache-control')).toBeNull();
    await expect(okRes.json()).resolves.toEqual({ ok: true, count: 2 });

    const errRes = jsonResponse({ error: 'Room payload too large' }, 413, NO_STORE_HEADERS);
    expect(errRes.status).toBe(413);
    expect(errRes.headers.get('content-type')).toBe('application/json; charset=utf-8');
    expect(errRes.headers.get('cache-control')).toBe('no-store');
    await expect(errRes.json()).resolves.toEqual({ error: 'Room payload too large' });

    const rawRes = rawJsonResponse('{"raw":1}', 201, { 'X-Custom': 'yes' });
    expect(rawRes.status).toBe(201);
    expect(rawRes.headers.get('x-custom')).toBe('yes');
    await expect(rawRes.text()).resolves.toBe('{"raw":1}');
  });

  test('notModifiedResponse sets 304, ETag, Cache-Control, and extra headers with empty body', async () => {
    const defaultRes = notModifiedResponse('"etag-1"');
    expect(defaultRes.status).toBe(304);
    expect(defaultRes.headers.get('etag')).toBe('"etag-1"');
    expect(defaultRes.headers.get('cache-control')).toBe(REVALIDATE_CACHE_CONTROL);
    await expect(defaultRes.text()).resolves.toBe('');

    const immutableRes = notModifiedResponse('"sha-123"', IMMUTABLE_CACHE_CONTROL, {
      'X-Model-Sha256': 'sha-123',
    });
    expect(immutableRes.status).toBe(304);
    expect(immutableRes.headers.get('cache-control')).toBe(IMMUTABLE_CACHE_CONTROL);
    expect(immutableRes.headers.get('x-model-sha256')).toBe('sha-123');
  });

  test('methodNotAllowed returns 405 with Allow header and optional NO_STORE_HEADERS', async () => {
    const res = methodNotAllowed('GET, POST', NO_STORE_HEADERS);
    expect(res.status).toBe(405);
    expect(res.headers.get('allow')).toBe('GET, POST');
    expect(res.headers.get('cache-control')).toBe('no-store');
    await expect(res.json()).resolves.toEqual({
      error: 'Method not allowed; expected GET, POST',
    });
  });
});

describe('worker/http parsing & validators', () => {
  test('parseWasmError extracts structured JSON errors and falls back to 500 on malformed inputs', () => {
    expect(parseWasmError('{"status":400,"error":"invalid seed"}')).toEqual({
      status: 400,
      error: 'invalid seed',
    });
    expect(parseWasmError(new Error('{"status":409,"error":"room is full"}'))).toEqual({
      status: 409,
      error: 'room is full',
    });

    // Malformed / non-matching JSON shapes fall back to 500
    expect(parseWasmError('not-json')).toEqual({ status: 500, error: 'not-json' });
    expect(parseWasmError('{"status":"400","error":"bad type"}')).toEqual({
      status: 500,
      error: '{"status":"400","error":"bad type"}',
    });
    expect(parseWasmError('{"status":400}')).toEqual({ status: 500, error: '{"status":400}' });
    expect(parseWasmError('null')).toEqual({ status: 500, error: 'null' });
    expect(parseWasmError(new Error('boom'))).toEqual({ status: 500, error: 'boom' });
    expect(parseWasmError(42)).toEqual({ status: 500, error: '42' });
  });

  test('parseTrustedJson parses valid JSON and throws SyntaxError on invalid JSON', () => {
    expect(parseTrustedJson<{ readonly ok: boolean }>('{"ok":true}')).toEqual({ ok: true });
    expect(() => parseTrustedJson('{broken')).toThrow(SyntaxError);
  });

  test('checkIfNoneMatch evaluates RFC 9110 none, wildcard, strong/weak match, and no-match', () => {
    expect(checkIfNoneMatch(null, '"abc"')).toBe('none');
    expect(checkIfNoneMatch('', '"abc"')).toBe('none');
    expect(checkIfNoneMatch('   ', '"abc"')).toBe('none');
    expect(checkIfNoneMatch('*', '"abc"')).toBe('wildcard');
    expect(checkIfNoneMatch('  *  ', '"abc"')).toBe('wildcard');
    expect(checkIfNoneMatch('"abc"', '"abc"')).toBe('match');
    expect(checkIfNoneMatch('W/"abc"', '"abc"')).toBe('match');
    expect(checkIfNoneMatch('"abc"', 'W/"abc"')).toBe('match');
    expect(checkIfNoneMatch('"other", W/"abc", "third"', '"abc"')).toBe('match');
    expect(checkIfNoneMatch('"other", "third"', '"abc"')).toBe('no-match');
  });

  test('isImmutableModelId accepts only positive non-zero version-pinned model IDs', () => {
    expect(isImmutableModelId('mp.alphazero.v1')).toBe(true);
    expect(isImmutableModelId('mp.alphazero.v12')).toBe(true);
    expect(isImmutableModelId('solo.v999')).toBe(true);

    expect(isImmutableModelId('mp.alphazero.active')).toBe(false);
    expect(isImmutableModelId('mp.alphazero.v0')).toBe(false);
    expect(isImmutableModelId('mp.alphazero.v01')).toBe(false);
    expect(isImmutableModelId('.v1')).toBe(false);
    expect(isImmutableModelId('   .v1')).toBe(false);
    expect(isImmutableModelId('v1')).toBe(false);
    expect(isImmutableModelId('mp.v1beta')).toBe(false);
    expect(isImmutableModelId('')).toBe(false);
  });

  test('isSendableWebSocketCloseCode excludes reserved, unassigned, and out-of-range codes', () => {
    expect(isSendableWebSocketCloseCode(1000)).toBe(true);
    expect(isSendableWebSocketCloseCode(1001)).toBe(true);
    expect(isSendableWebSocketCloseCode(1011)).toBe(true);
    expect(isSendableWebSocketCloseCode(3000)).toBe(true);
    expect(isSendableWebSocketCloseCode(4999)).toBe(true);

    expect(isSendableWebSocketCloseCode(999)).toBe(false);
    expect(isSendableWebSocketCloseCode(1004)).toBe(false);
    expect(isSendableWebSocketCloseCode(1005)).toBe(false);
    expect(isSendableWebSocketCloseCode(1006)).toBe(false);
    expect(isSendableWebSocketCloseCode(1015)).toBe(false);
    expect(isSendableWebSocketCloseCode(1016)).toBe(false);
    expect(isSendableWebSocketCloseCode(2999)).toBe(false);
    expect(isSendableWebSocketCloseCode(5000)).toBe(false);
    expect(isSendableWebSocketCloseCode(1000.5)).toBe(false);
    expect(isSendableWebSocketCloseCode(Number.NaN)).toBe(false);
  });

  test('decodeSegment decodes valid percent-encoding and returns null on malformed sequences', () => {
    expect(decodeSegment('smoke-room')).toBe('smoke-room');
    expect(decodeSegment('hello%20world')).toBe('hello world');
    expect(decodeSegment('%E0%A4%A')).toBeNull();
    expect(decodeSegment('%')).toBeNull();
  });
});
