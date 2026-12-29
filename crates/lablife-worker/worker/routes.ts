/**
 * HTTP API route handlers for `/api/health`, `/api/decks/*`, `/api/models/*`,
 * `/api/replays/*`, and `/api/rooms/*`.
 */
import {
  compute_canonical_spec_hash,
  compute_deck_etag,
  default_deck_max_tries,
  generate_canonical_deck,
  is_immutable_model_id,
  list_models_json,
  replay_etag_wasm,
  resolve_model_entry_json,
  validate_replay,
  validate_room_id_wasm,
  worker_max_replay_bytes,
  worker_ruleset_schema_version,
} from '../pkg/lablife_worker.js';
import {
  MAX_FEEDBACK_BODY_BYTES,
  formatPlaytestFeedbackResponse,
  parsePlaytestFeedbackBody,
  type PlaytestFeedbackRow,
} from './feedback.js';
import {
  DEFAULT_ROOM_EVENTS_LIMIT,
  IMMUTABLE_CACHE_CONTROL,
  MAX_ROOM_BODY_BYTES,
  MAX_ROOM_EVENTS_LIMIT,
  NO_STORE_HEADERS,
  REVALIDATE_CACHE_CONTROL,
  checkIfNoneMatch,
  decodeSegment,
  jsonResponse,
  methodNotAllowed,
  notModifiedResponse,
  parseTrustedJson,
  rawJsonResponse,
  readBoundedText,
} from './http.js';
import {
  ROOM_CREATE_SECRET_HEADER,
  ROOM_INVITE_HEADER,
  hashSeatToken,
  isAllowedOrigin,
  parseBearerToken,
  parseSecretHeader,
  readOptionalEnvString,
  verifyTokenHash,
} from './roomAuth.js';
import { parseRoomInitPayload } from './roomLifecycle.js';

interface DeckRow {
  readonly seed: string;
  readonly spec_hash: string;
  readonly powers_json: string;
  readonly max_delta: number;
  readonly span_value: number;
  readonly exit_value: number;
  readonly power_value_delta: number;
  readonly cards_json: string;
}

interface DeckSeedRow {
  readonly seed: string;
}

interface ReplayRow {
  readonly id: string;
  readonly replay_json: string;
  readonly created_at: string;
}

interface ReplayIdRow {
  readonly id: string;
}

interface ResolvedModelEntry {
  readonly id: string;
  readonly r2Key: string;
  readonly sha256: string;
  readonly format: string;
  readonly status: string;
}

interface ReplayJsonRow {
  readonly replay_json: string;
}

async function authorizeRoomCreation(request: Request, url: URL, env: Env): Promise<Response | null> {
  const allowedOrigins = readOptionalEnvString(env, 'ALLOWED_ORIGINS');
  if (!isAllowedOrigin(request.headers.get('origin'), url, allowedOrigins)) {
    return jsonResponse(
      { error: 'Forbidden: disallowed Origin for room creation' },
      403,
      NO_STORE_HEADERS,
    );
  }
  const requiredSecret = readOptionalEnvString(env, 'ROOM_CREATE_SECRET');
  if (requiredSecret === undefined) {
    return null;
  }
  const providedSecret =
    parseSecretHeader(request.headers.get(ROOM_CREATE_SECRET_HEADER)) ??
    parseBearerToken(request.headers.get('authorization'));
  if (providedSecret === null) {
    return jsonResponse(
      { error: 'Unauthorized: room creation secret required' },
      401,
      NO_STORE_HEADERS,
    );
  }
  const [providedHash, expectedHash] = await Promise.all([
    hashSeatToken(providedSecret),
    hashSeatToken(requiredSecret),
  ]);
  if (!verifyTokenHash(providedHash, expectedHash)) {
    return jsonResponse(
      { error: 'Forbidden: invalid room creation secret' },
      403,
      NO_STORE_HEADERS,
    );
  }
  return null;
}

async function handleRoomRoute(
  request: Request,
  url: URL,
  env: Env,
  subpath: string,
): Promise<Response> {
  const parts = subpath.split('/').filter((segment) => segment.length > 0);
  const rawRoomId = parts[0];
  if (!rawRoomId || parts.length > 2) {
    return jsonResponse({ error: 'Invalid room route' }, 404, NO_STORE_HEADERS);
  }
  const decodedRoomId = decodeSegment(rawRoomId);
  if (decodedRoomId === null) {
    return jsonResponse({ error: 'Malformed room id encoding' }, 400, NO_STORE_HEADERS);
  }
  const roomId = validate_room_id_wasm(decodedRoomId);
  const stub = env.GAME_ROOM.getByName(roomId);
  const action = parts[1];
  const authHeader = request.headers.get('authorization');
  const inviteHeader = request.headers.get(ROOM_INVITE_HEADER);

  if (action === undefined) {
    if (request.method === 'GET') {
      const snap = await stub.getSnapshot(authHeader, inviteHeader);
      return snap.ok
        ? jsonResponse(snap.snapshot, snap.status, NO_STORE_HEADERS)
        : jsonResponse({ error: snap.error }, snap.status, NO_STORE_HEADERS);
    }
    if (request.method === 'POST') {
      const denied = await authorizeRoomCreation(request, url, env);
      if (denied !== null) return denied;

      const rawBody = await readBoundedText(request, MAX_ROOM_BODY_BYTES);
      if (rawBody === null) {
        return jsonResponse({ error: 'Room init payload exceeds size limit' }, 413, NO_STORE_HEADERS);
      }
      const parsed = parseRoomInitPayload(rawBody);
      if (!parsed.ok) {
        return jsonResponse({ error: parsed.error }, 400, NO_STORE_HEADERS);
      }
      const created = await stub.initRoom(
        roomId,
        parsed.value.seed,
        parsed.value.maxPlayers,
        parsed.value.targetPoints,
        parsed.value.rulesetJson,
        parsed.value.hostPlayerName,
      );
      if (!created.ok) {
        return jsonResponse({ error: created.error }, created.status, NO_STORE_HEADERS);
      }
      return jsonResponse(
        {
          snapshot: created.snapshot,
          inviteToken: created.inviteToken,
          ...(created.seatIndex !== undefined && created.seatToken !== undefined
            ? { seatIndex: created.seatIndex, seatToken: created.seatToken }
            : {}),
        },
        created.status,
        NO_STORE_HEADERS,
      );
    }
    return methodNotAllowed('GET, POST', NO_STORE_HEADERS);
  }

  if (action === 'events') {
    if (request.method === 'GET') {
      const afterSeqRaw = url.searchParams.get('afterSeq');
      let afterSeq = 0;
      if (afterSeqRaw !== null) {
        const trimmed = afterSeqRaw.trim();
        afterSeq = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
        if (!Number.isSafeInteger(afterSeq) || afterSeq < 0) {
          return jsonResponse(
            { error: 'afterSeq must be a non-negative integer' },
            400,
            NO_STORE_HEADERS,
          );
        }
      }
      const limitRaw = url.searchParams.get('limit');
      let limit = DEFAULT_ROOM_EVENTS_LIMIT;
      if (limitRaw !== null) {
        const trimmed = limitRaw.trim();
        limit = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
        if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_ROOM_EVENTS_LIMIT) {
          return jsonResponse(
            { error: `limit must be an integer between 1 and ${String(MAX_ROOM_EVENTS_LIMIT)}` },
            400,
            NO_STORE_HEADERS,
          );
        }
      }
      const listed = await stub.listEvents(afterSeq, limit, authHeader, inviteHeader);
      return listed.ok && listed.bodyJson !== undefined
        ? rawJsonResponse(listed.bodyJson, listed.status, NO_STORE_HEADERS)
        : jsonResponse({ error: listed.error }, listed.status, NO_STORE_HEADERS);
    }
    if (request.method === 'POST') {
      const rawBody = await readBoundedText(request, MAX_ROOM_BODY_BYTES);
      if (rawBody === null) {
        return jsonResponse({ error: 'Room event payload exceeds size limit' }, 413, NO_STORE_HEADERS);
      }
      const applied = await stub.applyEvent(rawBody, authHeader, inviteHeader);
      if (!applied.ok) {
        return jsonResponse({ error: applied.error }, applied.status, NO_STORE_HEADERS);
      }
      if (applied.seatToken !== undefined && applied.seatIndex !== undefined) {
        return jsonResponse(
          {
            snapshot: applied.snapshot,
            seatIndex: applied.seatIndex,
            seatToken: applied.seatToken,
          },
          applied.status,
          NO_STORE_HEADERS,
        );
      }
      return jsonResponse(applied.snapshot, applied.status, NO_STORE_HEADERS);
    }
    return methodNotAllowed('GET, POST', NO_STORE_HEADERS);
  }

  if (action === 'ws') {
    if (request.method !== 'GET') {
      return methodNotAllowed('GET', NO_STORE_HEADERS);
    }
    return stub.fetch(request);
  }

  return jsonResponse({ error: `Unknown room action: ${action}` }, 404, NO_STORE_HEADERS);
}

async function handleGetDeck(request: Request, env: Env, rawSeed: string): Promise<Response> {
  if (request.method !== 'GET') return methodNotAllowed('GET');
  const decoded = decodeSegment(rawSeed);
  if (decoded === null) {
    return jsonResponse({ error: 'Malformed deck seed encoding' }, 400);
  }
  const seed = decoded.trim();
  const specHash = compute_canonical_spec_hash(seed);
  const etag = compute_deck_etag(seed);
  const inm = checkIfNoneMatch(request.headers.get('if-none-match'), etag);
  if (inm === 'match' || inm === 'wildcard') {
    const found = await env.DB.prepare(
      'SELECT seed FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1',
    )
      .bind(seed, specHash)
      .first<DeckSeedRow>();
    if (found) {
      return notModifiedResponse(etag, REVALIDATE_CACHE_CONTROL);
    }
  } else {
    const existing = await env.DB.prepare(
      'SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1',
    )
      .bind(seed, specHash)
      .first<DeckRow>();

    if (existing) {
      const body =
        `{"seed":${JSON.stringify(existing.seed)},` +
        `"specHash":${JSON.stringify(existing.spec_hash)},` +
        `"powers":${existing.powers_json},` +
        `"config":{"maxDelta":${JSON.stringify(existing.max_delta)},"maxTries":${JSON.stringify(default_deck_max_tries())},"spanValue":${JSON.stringify(existing.span_value)},"exitValue":${JSON.stringify(existing.exit_value)}},` +
        `"cards":${existing.cards_json},` +
        `"powerValueDelta":${JSON.stringify(existing.power_value_delta)},` +
        `"source":"store"}`;
      return rawJsonResponse(body, 200, {
        ETag: etag,
        'Cache-Control': REVALIDATE_CACHE_CONTROL,
      });
    }
  }

  const generated = generate_canonical_deck(seed);
  let responseJson: string;
  try {
    const generatedSeed = generated.seed;
    const generatedSpecHash = generated.specHash;
    const powersJson = generated.takePowersJson();
    const cardsJson = generated.takeCardsJson();
    responseJson = generated.takeResponseJson();
    await env.DB.prepare(
      'INSERT OR IGNORE INTO engine_deck (seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
    )
      .bind(
        generatedSeed,
        generatedSpecHash,
        powersJson,
        generated.maxDelta,
        generated.spanValue,
        generated.exitValue,
        generated.powerValueDelta,
        cardsJson,
        new Date().toISOString(),
      )
      .run();
  } finally {
    generated.free();
  }
  return rawJsonResponse(responseJson, 200, {
    ETag: etag,
    'Cache-Control': REVALIDATE_CACHE_CONTROL,
  });
}

async function handleGetModel(request: Request, env: Env, rawModelId: string): Promise<Response> {
  if (request.method !== 'GET') return methodNotAllowed('GET');
  const modelId = decodeSegment(rawModelId);
  if (modelId === null) {
    return jsonResponse({ error: 'Malformed model id encoding' }, 400);
  }
  const entry = parseTrustedJson<ResolvedModelEntry>(resolve_model_entry_json(modelId));
  const etag = `"${entry.sha256}"`;
  const cacheControl = is_immutable_model_id(modelId)
    ? IMMUTABLE_CACHE_CONTROL
    : REVALIDATE_CACHE_CONTROL;
  const inm = checkIfNoneMatch(request.headers.get('if-none-match'), etag);
  if (inm === 'match' || inm === 'wildcard') {
    const head = await env.MODELS_BUCKET.head(entry.r2Key);
    if (!head) {
      return jsonResponse({ error: `Model weights missing in R2 for '${entry.id}'` }, 404);
    }
    return notModifiedResponse(etag, cacheControl, { 'X-Model-Sha256': entry.sha256 });
  }
  const obj = await env.MODELS_BUCKET.get(entry.r2Key);
  if (!obj) {
    return jsonResponse({ error: `Model weights missing in R2 for '${entry.id}'` }, 404);
  }
  const headers = new Headers();
  obj.writeHttpMetadata(headers);
  headers.set('ETag', etag);
  headers.set('X-Model-Sha256', entry.sha256);
  headers.set('Cache-Control', cacheControl);
  if (!headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/octet-stream');
  }
  return new Response(obj.body, { status: 200, headers });
}

async function handleCreateReplay(request: Request, env: Env): Promise<Response> {
  if (request.method !== 'POST') return methodNotAllowed('POST');
  const maxBytes = worker_max_replay_bytes();
  const rawText = await readBoundedText(request, maxBytes);
  if (rawText === null) {
    return jsonResponse({ error: `Replay exceeds maximum size of ${maxBytes} bytes` }, 413);
  }
  const validated = validate_replay(rawText);
  let id: string;
  let rulesetSchemaVersion: number;
  let actionCount: number;
  try {
    id = validated.id;
    const seed = validated.seed;
    rulesetSchemaVersion = validated.rulesetSchemaVersion;
    const playerCount = validated.playerCount;
    actionCount = validated.actionCount;
    const canonicalJson = validated.takeCanonicalJson();
    const insertRes = await env.DB.prepare(
      'INSERT OR IGNORE INTO game_replay (id, seed, ruleset_schema_version, player_count, action_count, replay_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)',
    )
      .bind(
        id,
        seed,
        rulesetSchemaVersion,
        playerCount,
        actionCount,
        canonicalJson,
        new Date().toISOString(),
      )
      .run();
    if ((insertRes.meta?.changes ?? 0) === 0) {
      const existing = await env.DB.prepare(
        'SELECT replay_json FROM game_replay WHERE id = ? LIMIT 1',
      )
        .bind(id)
        .first<ReplayJsonRow>();
      if (existing && existing.replay_json !== canonicalJson) {
        return jsonResponse({ error: `Replay id collision for '${id}'` }, 409);
      }
    }
  } finally {
    validated.free();
  }
  return jsonResponse({ id, rulesetSchemaVersion, actionCount }, 201);
}

async function handleReplayFeedback(
  request: Request,
  env: Env,
  replayId: string,
): Promise<Response> {
  if (request.method === 'GET') {
    const row = await env.DB.prepare(
      'SELECT replay_id, fun_rating, tension_rating, clarity_rating, notes, ruleset_summary, url_search, updated_at FROM playtest_feedback WHERE replay_id = ? LIMIT 1',
    )
      .bind(replayId)
      .first<PlaytestFeedbackRow>();
    if (!row) {
      return jsonResponse({ error: `Feedback not found for replay: ${replayId}` }, 404, NO_STORE_HEADERS);
    }
    return jsonResponse(formatPlaytestFeedbackResponse(row), 200, NO_STORE_HEADERS);
  }

  if (request.method === 'PUT') {
    const rawBody = await readBoundedText(request, MAX_FEEDBACK_BODY_BYTES);
    if (rawBody === null) {
      return jsonResponse(
        { error: `Feedback exceeds maximum size of ${MAX_FEEDBACK_BODY_BYTES} bytes` },
        413,
        NO_STORE_HEADERS,
      );
    }
    const parsed = parsePlaytestFeedbackBody(rawBody);
    if (!parsed.ok) {
      return jsonResponse({ error: parsed.error }, 400, NO_STORE_HEADERS);
    }
    const exists = await env.DB.prepare('SELECT id FROM game_replay WHERE id = ? LIMIT 1')
      .bind(replayId)
      .first<ReplayIdRow>();
    if (!exists) {
      return jsonResponse({ error: `Replay not found: ${replayId}` }, 404, NO_STORE_HEADERS);
    }
    const updatedAt = new Date().toISOString();
    const { funRating, tensionRating, clarityRating, notes, rulesetSummary, urlSearch } =
      parsed.value;
    await env.DB.prepare(
      `INSERT INTO playtest_feedback (
        replay_id, fun_rating, tension_rating, clarity_rating, notes, ruleset_summary, url_search, updated_at
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
      ON CONFLICT(replay_id) DO UPDATE SET
        fun_rating = excluded.fun_rating,
        tension_rating = excluded.tension_rating,
        clarity_rating = excluded.clarity_rating,
        notes = excluded.notes,
        ruleset_summary = excluded.ruleset_summary,
        url_search = excluded.url_search,
        updated_at = excluded.updated_at`,
    )
      .bind(
        replayId,
        funRating,
        tensionRating,
        clarityRating,
        notes,
        rulesetSummary,
        urlSearch,
        updatedAt,
      )
      .run();
    return jsonResponse(
      formatPlaytestFeedbackResponse({
        replay_id: replayId,
        fun_rating: funRating,
        tension_rating: tensionRating,
        clarity_rating: clarityRating,
        notes,
        ruleset_summary: rulesetSummary,
        url_search: urlSearch,
        updated_at: updatedAt,
      }),
      200,
      NO_STORE_HEADERS,
    );
  }

  return methodNotAllowed('GET, PUT', NO_STORE_HEADERS);
}

async function handleGetReplay(request: Request, env: Env, rawReplayId: string): Promise<Response> {
  if (request.method !== 'GET') return methodNotAllowed('GET');
  const replayId = decodeSegment(rawReplayId);
  if (replayId === null || !replayId || replayId.includes('/') || replayId.includes('..')) {
    return jsonResponse({ error: 'Invalid replay id' }, 400);
  }
  const candidateEtag = replay_etag_wasm(replayId);
  const inm = checkIfNoneMatch(request.headers.get('if-none-match'), candidateEtag);
  if (inm === 'match' || inm === 'wildcard') {
    const found = await env.DB.prepare('SELECT id FROM game_replay WHERE id = ? LIMIT 1')
      .bind(replayId)
      .first<ReplayIdRow>();
    if (!found) {
      return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
    }
    return notModifiedResponse(replay_etag_wasm(found.id), IMMUTABLE_CACHE_CONTROL);
  }

  const row = await env.DB.prepare(
    'SELECT id, replay_json, created_at FROM game_replay WHERE id = ? LIMIT 1',
  )
    .bind(replayId)
    .first<ReplayRow>();
  if (!row) {
    return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
  }
  const body =
    `{"id":${JSON.stringify(row.id)},` +
    `"createdAt":${JSON.stringify(row.created_at)},` +
    `"replay":${row.replay_json}}`;
  return rawJsonResponse(body, 200, {
    ETag: replay_etag_wasm(row.id),
    'Cache-Control': IMMUTABLE_CACHE_CONTROL,
  });
}

export async function handleApiRoute(
  request: Request,
  url: URL,
  env: Env,
  path: string,
): Promise<Response> {
  if (path === '/api/health') {
    if (request.method !== 'GET') return methodNotAllowed('GET');
    return jsonResponse({
      ok: true,
      service: 'lablife-worker',
      rulesetSchemaVersion: worker_ruleset_schema_version(),
    });
  }

  if (path === '/api/decks') {
    if (request.method !== 'GET') return methodNotAllowed('GET');
    const { results } = await env.DB.prepare(
      'SELECT seed, spec_hash AS specHash, max_delta AS maxDelta, power_value_delta AS powerValueDelta, created_at AS createdAt FROM engine_deck ORDER BY id DESC LIMIT 200',
    ).all();
    return jsonResponse({ decks: results ?? [] });
  }

  if (path.startsWith('/api/decks/')) {
    return handleGetDeck(request, env, path.slice('/api/decks/'.length));
  }

  if (path === '/api/models') {
    if (request.method !== 'GET') return methodNotAllowed('GET');
    return rawJsonResponse(list_models_json(), 200);
  }

  if (path.startsWith('/api/models/')) {
    return handleGetModel(request, env, path.slice('/api/models/'.length));
  }

  if (path === '/api/replays') {
    return handleCreateReplay(request, env);
  }

  if (path.startsWith('/api/replays/')) {
    const subpath = path.slice('/api/replays/'.length);
    const feedbackSuffix = '/feedback';
    if (subpath.endsWith(feedbackSuffix)) {
      const rawReplayId = subpath.slice(0, -feedbackSuffix.length);
      const replayId = decodeSegment(rawReplayId);
      if (replayId === null || !replayId || replayId.includes('/') || replayId.includes('..')) {
        return jsonResponse({ error: 'Invalid replay id' }, 400, NO_STORE_HEADERS);
      }
      return handleReplayFeedback(request, env, replayId);
    }
    return handleGetReplay(request, env, subpath);
  }

  if (path.startsWith('/api/rooms/')) {
    return handleRoomRoute(request, url, env, path.slice('/api/rooms/'.length));
  }

  return jsonResponse({ error: `Route not found: ${path}` }, 404);
}
