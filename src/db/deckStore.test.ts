// import

import { describe, expect, test } from 'vitest';
import { computePowerValueDelta } from '@labyrinth-life/engine';
import { createTestDb } from './testDb.mock';
import { deleteEngineDeckBySeed, getOrCreateEngineDeck, listStoredEngineDecks } from './deckStore';

// test

describe('SQLite engine deck store', () => {
  test('generates a maxDelta <= 1 balanced deck, stores it, and recalls identical deck by seed', async () => {
    const db = await createTestDb();

    const first = await getOrCreateEngineDeck(db, 'canon-alpha-1');
    expect(first.source).toBe('generated');
    expect(first.cards).toHaveLength(120);
    expect(first.config.maxDelta).toBe(1);
    expect(first.powerValueDelta).toBeLessThanOrEqual(1);
    expect(computePowerValueDelta(first.cards, first.config)).toBe(first.powerValueDelta);

    // Calling back the same seed pulls from SQLite rather than regenerating
    const second = await getOrCreateEngineDeck(db, 'canon-alpha-1');
    expect(second.source).toBe('store');
    expect(second.cards).toEqual(first.cards);
    expect(second.powerValueDelta).toBe(first.powerValueDelta);

    const list = await listStoredEngineDecks(db);
    expect(list).toHaveLength(1);
    expect(list[0]?.seed).toBe('canon-alpha-1');

    // Different seed creates a distinct permutation and persists alongside the first
    const other = await getOrCreateEngineDeck(db, 'canon-alpha-2');
    expect(other.source).toBe('generated');
    expect(other.cards).not.toEqual(first.cards);
    expect(await listStoredEngineDecks(db)).toHaveLength(2);

    await deleteEngineDeckBySeed(db, 'canon-alpha-2');
    expect(await listStoredEngineDecks(db)).toHaveLength(1);
  });
});
