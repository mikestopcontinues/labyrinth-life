// import

import { describe, expect, test } from 'vitest';
import {
  CANONICAL_THEME,
  computePowerValueDelta,
  POWER_NAMES,
  resolveTheme,
} from '@labyrinth-life/engine';
import { createTestDb } from './testDb.mock';
import { deleteEngineDeckBySeed, getOrCreateEngineDeck, listStoredEngineDecks } from './deckStore';

// test

describe('SQLite engine deck store', () => {
  test('generates a maxDelta <= 1 balanced deck, stores it, and recalls identical deck by (seed, specHash)', async () => {
    const db = await createTestDb();

    const first = await getOrCreateEngineDeck(db, 'canon-alpha-1');
    expect(first.source).toBe('generated');
    expect(first.cards).toHaveLength(120);
    expect(first.config.maxDelta).toBe(1);
    expect(first.powerValueDelta).toBeLessThanOrEqual(1);
    expect(computePowerValueDelta(first.cards, first.config)).toBe(first.powerValueDelta);

    // Calling back the same seed + spec pulls from SQLite rather than regenerating
    const second = await getOrCreateEngineDeck(db, 'canon-alpha-1');
    expect(second.source).toBe('store');
    expect(second.specHash).toBe(first.specHash);
    expect(second.cards).toEqual(first.cards);
    expect(second.powerValueDelta).toBe(first.powerValueDelta);

    // Same seed with a 12-power subset does NOT collide with the cached 16-power deck!
    const subsetPowers = POWER_NAMES.slice(0, 12);
    const subset = await getOrCreateEngineDeck(db, 'canon-alpha-1', undefined, {
      powers: subsetPowers,
    });
    expect(subset.source).toBe('generated');
    expect(subset.specHash).not.toBe(first.specHash);
    expect(subset.cards).toHaveLength(66);

    // Same seed with an extended-roles theme gets its own cache entry AND preserves tile loops!
    const halloween = resolveTheme(
      {
        version: 1,
        id: 'halloween-test',
        name: 'Halloween Test',
        extends: 'canonical',
        content: {
          roles: {
            mode: 'extend',
            pool: [
              {
                id: 'hw-001',
                powers: ['brawn', 'command'],
                name: 'the pumpkin \nking',
              },
            ],
          },
        },
      },
      { parents: { canonical: CANONICAL_THEME } },
    );
    const themed = await getOrCreateEngineDeck(db, 'canon-alpha-1', undefined, {
      theme: halloween,
    });
    expect(themed.source).toBe('generated');
    expect(themed.specHash).not.toBe(first.specHash);
    expect(themed.cards.map((c) => c.tiles)).toEqual(first.cards.map((c) => c.tiles));

    const list = await listStoredEngineDecks(db);
    expect(list).toHaveLength(3);

    // Different seed creates a distinct permutation and persists alongside existing entries
    const other = await getOrCreateEngineDeck(db, 'canon-alpha-2');
    expect(other.source).toBe('generated');
    expect(other.cards).not.toEqual(first.cards);
    expect(await listStoredEngineDecks(db)).toHaveLength(4);

    await deleteEngineDeckBySeed(db, 'canon-alpha-2');
    expect(await listStoredEngineDecks(db)).toHaveLength(3);
  });
});
