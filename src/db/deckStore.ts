// import

import * as v from 'valibot';
import {
  computeDeckSpecHash,
  createCanonicalDeckSpec,
  generateDeck,
  POWER_NAMES,
  resolveDeckConfig,
  TILE_TYPES,
  type AsyncDeckStore,
  type CardDef,
  type DeckGenerationConfig,
  type GeneratedDeck,
  type ResolvedTheme,
} from '@labyrinth-life/engine';
import { and, eq } from 'drizzle-orm';
import type { DbClient } from './client';
import { engineDeckTable } from './schema';

// schemas

const tileTypeSchema = v.picklist(TILE_TYPES);
const powerNameSchema = v.picklist(POWER_NAMES);

const cardDefSchema = v.object({
  id: v.number(),
  roleId: v.optional(v.string()),
  roleName: v.string(),
  rolePrintName: v.optional(v.string()),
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
const powersArraySchema = v.array(v.string());

// fns

const parseStoredCards = (rawJson: string): readonly CardDef[] => {
  const parsed: unknown = JSON.parse(rawJson);
  return v.parse(cardsArraySchema, parsed);
};

const parseStoredPowers = (rawJson: string): readonly string[] => {
  const parsed: unknown = JSON.parse(rawJson);
  return v.parse(powersArraySchema, parsed);
};

export const createSqliteDeckStore = (db: DbClient): AsyncDeckStore => ({
  async findBySeed(
    seed: string,
    config: DeckGenerationConfig,
    specHash?: string,
  ): Promise<GeneratedDeck | null> {
    const effectiveHash = specHash ?? computeDeckSpecHash(createCanonicalDeckSpec(seed, config));
    const row = await db.query.engineDeckTable.findFirst({
      where: (fields, { and: andOp, eq: eqOp }) =>
        andOp(eqOp(fields.seed, seed), eqOp(fields.spec_hash, effectiveHash)),
    });
    if (!row) return null;

    return {
      seed: row.seed,
      specHash: row.spec_hash,
      powers: parseStoredPowers(row.powers_json),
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
        spec_hash: deck.specHash,
        powers_json: JSON.stringify(deck.powers),
        max_delta: deck.config.maxDelta,
        span_value: deck.config.spanValue,
        exit_value: deck.config.exitValue,
        power_value_delta: deck.powerValueDelta,
        cards_json: JSON.stringify(deck.cards),
        created_at: new Date().toISOString(),
      })
      .onConflictDoNothing({ target: [engineDeckTable.seed, engineDeckTable.spec_hash] })
      .run();
  },
});

/**
 * Looks up a deck permutation by `(seed, specHash)` in SQLite; if it already exists, returns
 * the stored deck (`source: 'store'`). Otherwise generates a value-balanced deck via
 * `labyrinth-deck`, persists it to `engine_deck`, and returns it.
 */
export const getOrCreateEngineDeck = async (
  db: DbClient,
  seed: string,
  configOverrides?: Partial<DeckGenerationConfig>,
  options?: {
    readonly powers?: readonly string[];
    readonly theme?: ResolvedTheme;
  },
): Promise<GeneratedDeck> => {
  const store = createSqliteDeckStore(db);
  const config = resolveDeckConfig(configOverrides);
  const spec = createCanonicalDeckSpec(seed, config, options);
  const specHash = computeDeckSpecHash(spec);
  const existing = await store.findBySeed(seed, config, specHash);
  if (existing) {
    return existing;
  }
  const created = generateDeck(spec);
  await store.save(created);
  return created;
};

export type StoredDeckSummary = {
  readonly seed: string;
  readonly specHash: string;
  readonly maxDelta: number;
  readonly powerValueDelta: number;
  readonly createdAt: string;
};

export const listStoredEngineDecks = async (db: DbClient): Promise<StoredDeckSummary[]> => {
  const rows = await db.select().from(engineDeckTable).all();
  return rows.map((row) => ({
    seed: row.seed,
    specHash: row.spec_hash,
    maxDelta: row.max_delta,
    powerValueDelta: row.power_value_delta,
    createdAt: row.created_at,
  }));
};

export const deleteEngineDeckBySeed = async (
  db: DbClient,
  seed: string,
  specHash?: string,
): Promise<void> => {
  if (specHash) {
    await db
      .delete(engineDeckTable)
      .where(and(eq(engineDeckTable.seed, seed), eq(engineDeckTable.spec_hash, specHash)))
      .run();
    return;
  }
  await db.delete(engineDeckTable).where(eq(engineDeckTable.seed, seed)).run();
};
