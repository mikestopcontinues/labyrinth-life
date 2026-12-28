import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { CANONICAL_ONLINE_RULESET, canonicalizeReplayJson } from '@lablife/engine';
import { createClient } from '@libsql/client';
import { describe, expect, test } from 'vitest';
import { createDeckApiApp } from './deckApi';
import { createSqlitePlaytestDeckRepository } from './deckStore';

describe('playtest Hono deck API', () => {
  test('generates, persists, recalls, and lists canonical decks via SQLite', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo, { version: '1.0.0', commit: 'abc1234' });

    const healthRes = await app.request('/api/health');
    expect(healthRes.status).toBe(200);
    await expect(healthRes.json()).resolves.toEqual({
      ok: true,
      version: '1.0.0',
      commit: 'abc1234',
    });

    const initialListRes = await app.request('/api/decks');
    expect(initialListRes.status).toBe(200);
    await expect(initialListRes.json()).resolves.toEqual({ decks: [] });

    const firstRes = await app.request('/api/decks/hono-smoke-seed');
    expect(firstRes.status).toBe(200);
    const firstDeck = (await firstRes.json()) as {
      seed: string;
      specHash: string;
      source: string;
      cards: unknown[];
    };
    expect(firstDeck.seed).toBe('hono-smoke-seed');
    expect(firstDeck.source).toBe('generated');
    expect(firstDeck.cards).toHaveLength(120);

    const secondRes = await app.request('/api/decks/hono-smoke-seed');
    expect(secondRes.status).toBe(200);
    const secondDeck = (await secondRes.json()) as {
      seed: string;
      specHash: string;
      source: string;
      cards: unknown[];
    };
    expect(secondDeck.source).toBe('store');
    expect(secondDeck.specHash).toBe(firstDeck.specHash);
    expect(secondDeck.cards).toHaveLength(120);

    const populatedListRes = await app.request('/api/decks');
    expect(populatedListRes.status).toBe(200);
    const populatedList = (await populatedListRes.json()) as {
      decks: { seed: string; specHash: string }[];
    };
    expect(populatedList.decks).toHaveLength(1);
    expect(populatedList.decks[0]?.seed).toBe('hono-smoke-seed');

    const replayPayload = JSON.stringify({
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: 'hono-smoke-seed',
      playerCount: 3,
      targetPoints: 20,
      ruleset: CANONICAL_ONLINE_RULESET,
      actions: [{ type: 'step-move' }],
    });
    const expectedCanonical = canonicalizeReplayJson(replayPayload);

    const replayPost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: replayPayload,
    });
    expect(replayPost.status).toBe(201);
    const replayMeta = (await replayPost.json()) as { id: string; actionCount: number };
    expect(replayMeta.id).toBe(expectedCanonical.id);
    expect(replayMeta.id).toMatch(/^rpl-[0-9a-f]{16}$/);
    expect(replayMeta.actionCount).toBe(1);

    const replayGet = await app.request(`/api/replays/${replayMeta.id}`);
    expect(replayGet.status).toBe(200);
    const replayRecord = (await replayGet.json()) as {
      id: string;
      replay: {
        seed: string;
        ruleset: { deck: { market: string }; powers: { creativity: string } };
      };
    };
    expect(replayRecord.replay.seed).toBe('hono-smoke-seed');
    expect(replayRecord.replay.ruleset.deck).toBeDefined();
    expect(replayRecord.replay.ruleset.powers).toBeDefined();
  });

  test('rejects blank and oversized (>128 char) seeds with HTTP 400', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const blankRes = await app.request('/api/decks/%20%20');
    expect(blankRes.status).toBe(400);
    const blankBody = (await blankRes.json()) as { error: string };
    expect(blankBody.error).toContain('empty');

    const longRes = await app.request(`/api/decks/${'s'.repeat(129)}`);
    expect(longRes.status).toBe(400);
  });

  test('POST /api/replays returns 400 on invalid JSON, stubs, and incoherent rulesets, 413 over 256 KiB, and canonicalizes wire to nested RulesetSpec', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const invalidJsonRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: '{not-valid-json',
    });
    expect(invalidJsonRes.status).toBe(400);

    const oversizedRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: 'x'.repeat(256 * 1024 + 16),
    });
    expect(oversizedRes.status).toBe(413);

    // Stub ruleset objects must be rejected with 400 (parity with lablife-worker)
    const stubRulesetRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'stub-ruleset-seed',
        playerCount: 3,
        targetPoints: 20,
        ruleset: { id: 'v8-kit1-double-crown' },
        actions: [{ type: 'step-move' }],
      }),
    });
    expect(stubRulesetRes.status).toBe(400);

    const dualSanctuaryRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'coherence-test',
        playerCount: 2,
        targetPoints: 20,
        ruleset: {
          ...CANONICAL_ONLINE_RULESET,
          devianceMode: 'sanctuary',
          knowHowMode: 'sanctuary',
        },
        actions: [],
      }),
    });
    expect(dualSanctuaryRes.status).toBe(400);
    const dualErr = (await dualSanctuaryRes.json()) as { error: string };
    expect(dualErr.error).toContain('Sanctuary');

    const creativityNoMarketRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'coherence-test-2',
        playerCount: 2,
        targetPoints: 20,
        ruleset: {
          ...CANONICAL_ONLINE_RULESET,
          marketMode: 'blind-deck',
          creativityMode: 'board-or-market',
        },
        actions: [],
      }),
    });
    expect(creativityNoMarketRes.status).toBe(400);

    const marketCrossroadsRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'coherence-test-3',
        playerCount: 2,
        targetPoints: 20,
        ruleset: {
          ...CANONICAL_ONLINE_RULESET,
          marketMode: 'open2',
          goalSwapMode: 'crossroads3',
        },
        actions: [],
      }),
    });
    expect(marketCrossroadsRes.status).toBe(400);

    const longSeedRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'x'.repeat(129),
        playerCount: 2,
        targetPoints: 20,
        ruleset: CANONICAL_ONLINE_RULESET,
        actions: [],
      }),
    });
    expect(longSeedRes.status).toBe(400);

    const badTargetRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'bad-target-seed',
        playerCount: 2,
        targetPoints: 201,
        ruleset: CANONICAL_ONLINE_RULESET,
        actions: [],
      }),
    });
    expect(badTargetRes.status).toBe(400);

    const validWirePayload = JSON.stringify({
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: 'coherence-valid',
      playerCount: 2,
      targetPoints: 20,
      ruleset: {
        ...CANONICAL_ONLINE_RULESET,
        marketMode: 'open2',
        creativityMode: 'board-or-market',
      },
      actions: [{ type: 'draft-market-card', marketIdx: 0 }],
    });
    const expected = canonicalizeReplayJson(validWirePayload);

    const validFullRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: validWirePayload,
    });
    expect(validFullRes.status).toBe(201);
    const validMeta = (await validFullRes.json()) as {
      id: string;
      rulesetSchemaVersion: number;
      actionCount: number;
    };
    expect(validMeta.id).toBe(expected.id);
    expect(validMeta.rulesetSchemaVersion).toBe(RULESET_SCHEMA_VERSION);
    expect(validMeta.actionCount).toBe(1);

    // Stored replay must be canonical nested RulesetSpec and match nested re-POST bit-for-bit
    const storedGet = await app.request(`/api/replays/${validMeta.id}`);
    expect(storedGet.status).toBe(200);
    const storedBody = (await storedGet.json()) as {
      id: string;
      replay: {
        ruleset: { deck: { market: string }; powers: { creativity: string } };
      };
    };
    expect(storedBody.replay.ruleset.deck.market).toBe('open2');
    expect(storedBody.replay.ruleset.powers.creativity).toBe('board-or-market');

    const nestedRepost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: expected.canonicalJson,
    });
    expect(nestedRepost.status).toBe(201);
    const nestedMeta = (await nestedRepost.json()) as { id: string };
    expect(nestedMeta.id).toBe(validMeta.id);
  });

  test('refuses to drop a mismatched engine_deck table and fails loudly with schema details', async () => {
    const client = createClient({ url: ':memory:' });
    await client.execute(
      `CREATE TABLE engine_deck (id integer PRIMARY KEY NOT NULL, seed text NOT NULL, cards_json text NOT NULL)`,
    );
    await client.execute(
      `INSERT INTO engine_deck (id, seed, cards_json) VALUES (1, 'preserved-seed', '[]')`,
    );

    const app = createDeckApiApp(createSqlitePlaytestDeckRepository(client));
    const res = await app.request('/api/decks/rebuilt-seed');
    expect(res.status).toBe(500);
    const body = (await res.json()) as { error: string };
    expect(body.error).toContain('engine_deck schema mismatch');
    expect(body.error).toContain('spec_hash');

    // Confirm existing table & row were NOT silently dropped
    const existing = await client.execute(`SELECT seed FROM engine_deck WHERE id = 1`);
    expect(existing.rows).toHaveLength(1);
    expect(existing.rows[0]?.seed).toBe('preserved-seed');
  });

  test('serves built SPA static files, immutable asset headers, and SPA route fallbacks when staticDir is configured', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'lablife-static-'));
    try {
      mkdirSync(path.join(dir, 'assets'), { recursive: true });
      mkdirSync(path.join(dir, 'models'), { recursive: true });
      writeFileSync(path.join(dir, 'index.html'), '<!doctype html><html><body>SPA</body></html>');
      writeFileSync(path.join(dir, 'assets', 'app.js'), 'console.log("ok");');
      writeFileSync(path.join(dir, 'models', 'test.laz'), 'laz');
      writeFileSync(path.join(dir, 'models', 'mp.alphazero.v12.llnn'), 'llnn');

      const repo = createSqlitePlaytestDeckRepository(':memory:');
      const app = createDeckApiApp(repo, { staticDir: dir, version: '2.0.0', commit: 'deadbeef' });

      const rootRes = await app.request('/');
      expect(rootRes.status).toBe(200);
      expect(rootRes.headers.get('cache-control')).toBe('no-cache');
      await expect(rootRes.text()).resolves.toContain('SPA');

      const spaRouteRes = await app.request('/settings?players=4');
      expect(spaRouteRes.status).toBe(200);
      expect(spaRouteRes.headers.get('cache-control')).toBe('no-cache');
      await expect(spaRouteRes.text()).resolves.toContain('SPA');

      const assetRes = await app.request('/assets/app.js');
      expect(assetRes.status).toBe(200);
      expect(assetRes.headers.get('cache-control')).toContain('immutable');

      const mutableModelRes = await app.request('/models/test.laz');
      expect(mutableModelRes.status).toBe(200);
      expect(mutableModelRes.headers.get('cache-control')).toBe(
        'public, max-age=0, must-revalidate',
      );

      const pinnedModelRes = await app.request('/models/mp.alphazero.v12.llnn');
      expect(pinnedModelRes.status).toBe(200);
      expect(pinnedModelRes.headers.get('cache-control')).toBe(
        'public, max-age=31536000, immutable',
      );

      const missingApiRes = await app.request('/api/does-not-exist');
      expect(missingApiRes.status).toBe(404);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('rejects incoherent nested RulesetSpec payloads in POST /api/replays with 400', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    // Derive a full nested RulesetSpec, then mutate it into an illegal Wave-B combination
    const baseCanonical = canonicalizeReplayJson(
      JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'nested-bad',
        playerCount: 3,
        targetPoints: 20,
        ruleset: CANONICAL_ONLINE_RULESET,
        actions: [],
      }),
    );
    const parsedBase = JSON.parse(baseCanonical.canonicalJson) as {
      ruleset: { deck: { market: string }; powers: { creativity: string } };
    };
    parsedBase.ruleset.deck.market = 'blind-deck';
    parsedBase.ruleset.powers.creativity = 'board-or-market';

    const badNested = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(parsedBase),
    });
    expect(badNested.status).toBe(400);
  });

  test('POST /api/replays is idempotent and preserves original createdAt on duplicate payloads', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const payload = JSON.stringify({
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: 'idempotent-replay-seed',
      playerCount: 2,
      targetPoints: 20,
      ruleset: CANONICAL_ONLINE_RULESET,
      actions: [{ type: 'step-move' }],
    });

    const firstPost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    expect(firstPost.status).toBe(201);
    const firstMeta = (await firstPost.json()) as { id: string; actionCount: number };

    const firstGet = await app.request(`/api/replays/${firstMeta.id}`);
    expect(firstGet.status).toBe(200);
    const firstRecord = (await firstGet.json()) as { id: string; createdAt: string };
    expect(firstRecord.createdAt).toBeTruthy();

    await new Promise((resolve) => setTimeout(resolve, 20));

    const secondPost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    expect(secondPost.status).toBe(201);
    const secondMeta = (await secondPost.json()) as { id: string; actionCount: number };
    expect(secondMeta.id).toBe(firstMeta.id);

    const secondGet = await app.request(`/api/replays/${secondMeta.id}`);
    expect(secondGet.status).toBe(200);
    const secondRecord = (await secondGet.json()) as { id: string; createdAt: string };
    expect(secondRecord.id).toBe(firstRecord.id);
    expect(secondRecord.createdAt).toBe(firstRecord.createdAt);
  });

  test('returns 400 (not 413) on malformed ruleset strings containing size-limit wording and 409 on replay id collision', async () => {
    const client = createClient({ url: ':memory:' });
    const repo = createSqlitePlaytestDeckRepository(client);
    const app = createDeckApiApp(repo);

    // Status-spoofing regression: malformed enum containing "exceeds maximum size" must be 400, not 413.
    const spoofRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'spoof-seed',
        playerCount: 2,
        targetPoints: 20,
        ruleset: {
          ...CANONICAL_ONLINE_RULESET,
          connectivityMode: 'exceeds maximum size',
        },
        actions: [],
      }),
    });
    expect(spoofRes.status).toBe(400);

    // Collision guard: if an existing row has the same ID but differing canonical bytes, return 409.
    const validPayload = JSON.stringify({
      rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
      seed: 'collision-seed',
      playerCount: 2,
      targetPoints: 20,
      ruleset: CANONICAL_ONLINE_RULESET,
      actions: [],
    });
    const firstPost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: validPayload,
    });
    expect(firstPost.status).toBe(201);
    const { id } = (await firstPost.json()) as { id: string };

    await client.execute({
      sql: `UPDATE game_replay SET replay_json = ? WHERE id = ?`,
      args: ['{"tampered":true}', id],
    });

    const collisionRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: validPayload,
    });
    expect(collisionRes.status).toBe(409);
  });

  test('recovers cleanly after a transient SQLITE_BUSY error during initial ensureDb()', async () => {
    const realClient = createClient({ url: ':memory:' });
    let failNextExecute = true;

    const flakyClient = new Proxy(realClient, {
      get(target, prop, receiver) {
        if (prop === 'execute') {
          return async (...args: Parameters<typeof target.execute>) => {
            if (failNextExecute) {
              failNextExecute = false;
              throw new Error('SQLITE_BUSY: database is locked');
            }
            return target.execute(...args);
          };
        }
        const value: unknown = Reflect.get(target, prop, receiver);
        return typeof value === 'function' ? value.bind(target) : value;
      },
    });

    const repo = createSqlitePlaytestDeckRepository(flakyClient);
    const app = createDeckApiApp(repo);

    // First request hits transient SQLITE_BUSY during ensureDb() -> 500
    const firstRes = await app.request('/api/decks/retry-recovery-seed');
    expect(firstRes.status).toBe(500);
    const errBody = (await firstRes.json()) as { error: string };
    expect(errBody.error).toContain('SQLITE_BUSY');

    // Subsequent request retries ensureDb() cleanly instead of re-throwing cached rejection
    const secondRes = await app.request('/api/decks/retry-recovery-seed');
    expect(secondRes.status).toBe(200);
    const deck = (await secondRes.json()) as { seed: string; source: string; cards: unknown[] };
    expect(deck.seed).toBe('retry-recovery-seed');
    expect(deck.source).toBe('generated');
    expect(deck.cards).toHaveLength(120);
  });
});
