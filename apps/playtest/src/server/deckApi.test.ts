import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { CANONICAL_ONLINE_RULESET } from '@lablife/engine';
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

    const replayPost = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'hono-smoke-seed',
        playerCount: 3,
        targetPoints: 20,
        ruleset: { id: 'v8-kit1-double-crown' },
        actions: [{ type: 'step-move' }],
      }),
    });
    expect(replayPost.status).toBe(201);
    const replayMeta = (await replayPost.json()) as { id: string; actionCount: number };
    expect(replayMeta.id.startsWith('rpl-')).toBe(true);
    expect(replayMeta.actionCount).toBe(1);

    const replayGet = await app.request(`/api/replays/${replayMeta.id}`);
    expect(replayGet.status).toBe(200);
    const replayRecord = (await replayGet.json()) as { id: string; replay: { seed: string } };
    expect(replayRecord.replay.seed).toBe('hono-smoke-seed');
  });

  test('rejects blank seeds with HTTP 400', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const res = await app.request('/api/decks/%20%20');
    expect(res.status).toBe(400);
    const body = (await res.json()) as { error: string };
    expect(body.error).toContain('empty');
  });

  test('POST /api/replays returns 400 on invalid JSON, 413 over 256 KiB, and 400 on incoherent rulesets', async () => {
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
          marketMode: 'open2',
          goalSwapMode: 'crossroads3',
        },
        actions: [],
      }),
    });
    expect(marketCrossroadsRes.status).toBe(400);

    const validFullRes = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'coherence-valid',
        playerCount: 2,
        targetPoints: 20,
        ruleset: {
          ...CANONICAL_ONLINE_RULESET,
          marketMode: 'open2',
          creativityMode: 'board-or-market',
        },
        actions: [],
      }),
    });
    expect(validFullRes.status).toBe(201);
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

      const modelRes = await app.request('/models/test.laz');
      expect(modelRes.status).toBe(200);
      expect(modelRes.headers.get('cache-control')).toContain('immutable');

      const missingApiRes = await app.request('/api/does-not-exist');
      expect(missingApiRes.status).toBe(404);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('rejects incoherent nested RulesetSpec payloads in POST /api/replays with 400', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const badNested = await app.request('/api/replays', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        rulesetSchemaVersion: RULESET_SCHEMA_VERSION,
        seed: 'nested-bad',
        playerCount: 3,
        targetPoints: 20,
        ruleset: {
          deck: { market: 'blind-deck' },
          powers: { creativity: 'board-or-market' },
        },
        actions: [],
      }),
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
      ruleset: { id: 'v8-kit1-double-crown' },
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
});
