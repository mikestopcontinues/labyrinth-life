/**
 * Thin Cloudflare Workers entrypoint delegating deck generation and replay validation to
 * `crates/lablife-worker` WASM (`wasm-bindgen`) while binding D1 (`DB`), R2 (`MODELS_BUCKET`),
 * Durable Objects (`GAME_ROOM`), and Playtest SPA Static Assets (`ASSETS`).
 */
import { DurableObject } from 'cloudflare:workers';
import {
  compute_canonical_spec_hash,
  generate_canonical_deck_json,
  validate_replay_json,
  worker_ruleset_schema_version,
} from '../pkg/lablife_worker.js';

function jsonResponse(payload, status = 200, extraHeaders = {}) {
  return new Response(JSON.stringify(payload), {
    status,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      ...extraHeaders,
    },
  });
}

export class GameRoom extends DurableObject {
  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname.endsWith('/status')) {
      return jsonResponse({ ok: true, room: this.ctx.id.toString(), status: 'ready' });
    }
    return jsonResponse({ error: 'Multiplayer room WebSocket transport lands in Phase 5.' }, 501);
  }
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const path = url.pathname.replace(/\/$/, '') || '/';

    if (!path.startsWith('/api/')) {
      return env.ASSETS.fetch(request);
    }

    try {
      if (path === '/api/health' && request.method === 'GET') {
        return jsonResponse({
          ok: true,
          service: 'lablife-worker',
          rulesetSchemaVersion: worker_ruleset_schema_version(),
        });
      }

      if (path === '/api/decks' && request.method === 'GET') {
        const { results } = await env.DB.prepare(
          'SELECT seed, spec_hash AS specHash, max_delta AS maxDelta, power_value_delta AS powerValueDelta, created_at AS createdAt FROM engine_deck ORDER BY id DESC LIMIT 200',
        ).all();
        return jsonResponse({ decks: results ?? [] });
      }

      if (path.startsWith('/api/decks/') && request.method === 'GET') {
        const seed = decodeURIComponent(path.slice('/api/decks/'.length)).trim();
        const specHash = compute_canonical_spec_hash(seed);
        const existing = await env.DB.prepare(
          'SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1',
        )
          .bind(seed, specHash)
          .first();

        if (existing) {
          return jsonResponse({
            seed: existing.seed,
            specHash: existing.spec_hash,
            powers: JSON.parse(existing.powers_json),
            config: {
              maxDelta: existing.max_delta,
              spanValue: existing.span_value,
              exitValue: existing.exit_value,
            },
            cards: JSON.parse(existing.cards_json),
            powerValueDelta: existing.power_value_delta,
            source: 'store',
          });
        }

        const generated = JSON.parse(generate_canonical_deck_json(seed));
        await env.DB.prepare(
          'INSERT OR IGNORE INTO engine_deck (seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
        )
          .bind(
            generated.seed,
            generated.specHash,
            JSON.stringify(generated.powers),
            generated.config.maxDelta,
            generated.config.spanValue,
            generated.config.exitValue,
            generated.powerValueDelta,
            JSON.stringify(generated.cards),
            new Date().toISOString(),
          )
          .run();
        return jsonResponse(generated);
      }

      if (path.startsWith('/api/models/') && request.method === 'GET') {
        const modelId = decodeURIComponent(path.slice('/api/models/'.length));
        if (!modelId || modelId.includes('/') || modelId.includes('..')) {
          return jsonResponse({ error: 'Invalid model id' }, 400);
        }
        const obj = await env.MODELS_BUCKET.get(modelId);
        if (!obj) {
          return jsonResponse({ error: `Model not found: ${modelId}` }, 404);
        }
        const headers = new Headers();
        obj.writeHttpMetadata(headers);
        headers.set('etag', obj.httpEtag);
        headers.set('Cache-Control', 'public, max-age=31536000, immutable');
        return new Response(obj.body, { status: 200, headers });
      }

      if (path === '/api/replays' && request.method === 'POST') {
        const rawText = await request.text();
        const meta = JSON.parse(validate_replay_json(rawText));
        await env.DB.prepare(
          'INSERT OR REPLACE INTO game_replay (id, seed, ruleset_schema_version, player_count, action_count, replay_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)',
        )
          .bind(
            meta.id,
            meta.seed,
            meta.rulesetSchemaVersion,
            meta.playerCount,
            meta.actionCount,
            rawText,
            new Date().toISOString(),
          )
          .run();
        return jsonResponse(
          {
            id: meta.id,
            rulesetSchemaVersion: meta.rulesetSchemaVersion,
            actionCount: meta.actionCount,
          },
          201,
        );
      }

      if (path.startsWith('/api/replays/') && request.method === 'GET') {
        const replayId = decodeURIComponent(path.slice('/api/replays/'.length));
        const row = await env.DB.prepare(
          'SELECT id, replay_json, created_at FROM game_replay WHERE id = ? LIMIT 1',
        )
          .bind(replayId)
          .first();
        if (!row) {
          return jsonResponse({ error: `Replay not found: ${replayId}` }, 404);
        }
        return jsonResponse({
          id: row.id,
          createdAt: row.created_at,
          replay: JSON.parse(row.replay_json),
        });
      }

      return jsonResponse({ error: `Route not found: ${path}` }, 404);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      console.error(JSON.stringify({ event: 'worker_error', path, message }));
      return jsonResponse({ error: message }, 400);
    }
  },
};
