// import

import * as v from 'valibot';
import {
  generateCanonicalDeck,
  POWER_NAMES,
  resolveDeckConfig,
  TILE_TYPES,
  type AsyncDeckStore,
  type CardDef,
  type DeckGenerationConfig,
  type GeneratedDeck,
} from '@labyrinth-life/engine';
import { eq } from 'drizzle-orm';
import type { DbClient } from './client';
import { engineDeckTable } from './schema';

// schemas

const tileTypeSchema = v.picklist(TILE_TYPES);
const powerNameSchema = v.picklist(POWER_NAMES);

const cardDefSchema = v.object({
  id: v.number(),
  roleName: v.string(),
  powers: v.tuple([powerNameSchema, powerNameSchema]),
  tiles: v.tuple([
    tileTypeSchema,
    tileTypeSchema,
    tileTypeSchema,
    tileTypeSchema,
    tileTypeSchema,
    tileTypeSchema,
  ]),
  roleSpin: v.picklist([0, 1]),
});

const cardsArraySchema = v.array(cardDefSchema);

// fns

const parseStoredCards = (rawJson: string): readonly CardDef[] => {
  const parsed: unknown = JSON.parse(rawJson);
  return v.parse(cardsArraySchema, parsed);
};

export const createSqliteDeckStore = (db: DbClient): AsyncDeckStore => ({
  async findBySeed(seed: string): Promise<GeneratedDeck | null> {
    const row = await db.query.engineDeckTable.findFirst({
      where: (fields, { eq: eqOp }) => eqOp(fields.seed, seed),
    });
    if (!row) return null;

    return {
      seed: row.seed,
      config: resolveDeckConfig({
        maxDelta: row.max_delta,
        spanValue: row.span_value,
        exitValue: row.exit_value,
      }),
      cards: parseStoredCards(row.cards_json),
      powerValueDelta: row.power_value_delta,
      source: 'store',
    };
  },

  async save(deck: GeneratedDeck): Promise<void> {
    await db
      .insert(engineDeckTable)
      .values({
        seed: deck.seed,
        max_delta: deck.config.maxDelta,
        span_value: deck.config.spanValue,
        exit_value: deck.config.exitValue,
        power_value_delta: deck.powerValueDelta,
        cards_json: JSON.stringify(deck.cards),
        created_at: new Date().toISOString(),
      })
      .onConflictDoNothing({ target: engineDeckTable.seed })
      .run();
  },
});

/**
 * Looks up a deck permutation by `seed` in SQLite; if it already exists, returns
 * the stored deck (`source: 'store'`). Otherwise generates a canonical value-balanced
 * deck (`maxDelta: 1` by default), persists it to `engine_deck`, and returns it.
 */
export const getOrCreateEngineDeck = async (
  db: DbClient,
  seed: string,
  configOverrides?: Partial<DeckGenerationConfig>,
): Promise<GeneratedDeck> => {
  const store = createSqliteDeckStore(db);
  const config = resolveDeckConfig(configOverrides);
  const existing = await store.findBySeed(seed, config);
  if (existing) {
    return existing;
  }

  const created = generateCanonicalDeck(seed, config);
  await store.save(created);
  return created;
};

export const listStoredEngineDecks = async (
  db: DbClient,
): Promise<
  readonly {
    readonly id: number;
    readonly seed: string;
    readonly maxDelta: number;
    readonly powerValueDelta: number;
    readonly createdAt: string;
  }[]
> => {
  const rows = await db.select().from(engineDeckTable).all();
  return rows.map((row) => ({
    id: row.id,
    seed: row.seed,
    maxDelta: row.max_delta,
    powerValueDelta: row.power_value_delta,
    createdAt: row.created_at,
  }));
};

export const deleteEngineDeckBySeed = async (db: DbClient, seed: string): Promise<void> => {
  await db.delete(engineDeckTable).where(eq(engineDeckTable.seed, seed)).run();
};
