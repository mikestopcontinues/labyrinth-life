import { describe, expect, test } from 'vitest';
import { createDeckApiApp } from './deckApi';
import { createSqlitePlaytestDeckRepository } from './deckStore';

describe('playtest Hono deck API', () => {
  test('generates, persists, recalls, and lists canonical decks via SQLite', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const healthRes = await app.request('/api/health');
    expect(healthRes.status).toBe(200);
    await expect(healthRes.json()).resolves.toEqual({ ok: true });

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
  });

  test('rejects blank seeds with HTTP 400', async () => {
    const repo = createSqlitePlaytestDeckRepository(':memory:');
    const app = createDeckApiApp(repo);

    const res = await app.request('/api/decks/%20%20');
    expect(res.status).toBe(400);
    const body = (await res.json()) as { error: string };
    expect(body.error).toContain('empty');
  });
});
