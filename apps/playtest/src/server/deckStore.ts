import { createClient, type Client } from '@libsql/client';
import {
  computeDeckSpecHash,
  createCanonicalDeckSpec,
  generateCanonicalDeck,
  POWER_NAMES,
  resolveDeckConfig,
  TILE_TYPES,
  type CardDef,
  type GeneratedDeck,
} from '@lablife/engine';
import * as v from 'valibot';

export type StoredDeckListItem = {
  readonly seed: string;
  readonly specHash: string;
  readonly maxDelta: number;
  readonly powerValueDelta: number;
  readonly createdAt: string;
};

export type StoredReplayRecord = {
  readonly id: string;
  readonly createdAt: string;
  readonly replay: Record<string, unknown>;
  readonly canonicalJson: string;
};

export type SaveReplayOutcome =
  | { readonly status: 'saved'; readonly record: StoredReplayRecord }
  | { readonly status: 'conflict' };

export type PlaytestDeckRepository = {
  readonly listDecks: () => Promise<readonly StoredDeckListItem[]>;
  readonly getOrCreateDeck: (seed: string) => Promise<GeneratedDeck>;
  readonly saveReplay: (input: {
    readonly id: string;
    readonly seed: string;
    readonly rulesetSchemaVersion: number;
    readonly playerCount: number;
    readonly actionCount: number;
    readonly canonicalJson: string;
  }) => Promise<SaveReplayOutcome>;
  readonly getReplay: (id: string) => Promise<StoredReplayRecord | null>;
};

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

const listRowSchema = v.object({
  seed: v.string(),
  spec_hash: v.string(),
  max_delta: v.number(),
  power_value_delta: v.number(),
  created_at: v.string(),
});

const storedDeckRowSchema = v.object({
  seed: v.string(),
  spec_hash: v.string(),
  powers_json: v.string(),
  max_delta: v.number(),
  span_value: v.number(),
  exit_value: v.number(),
  power_value_delta: v.number(),
  cards_json: v.string(),
});

const parseCardsJson = (raw: string): readonly CardDef[] => {
  const parsed: unknown = JSON.parse(raw);
  return v.parse(cardsArraySchema, parsed);
};

const parsePowersJson = (raw: string): readonly string[] => {
  const parsed: unknown = JSON.parse(raw);
  return v.parse(powersArraySchema, parsed);
};

const REQUIRED_ENGINE_DECK_COLUMNS = [
  'id',
  'seed',
  'spec_hash',
  'powers_json',
  'max_delta',
  'span_value',
  'exit_value',
  'power_value_delta',
  'cards_json',
  'created_at',
] as const;

const pragmaColumnSchema = v.object({
  name: v.string(),
});

export const createSqlitePlaytestDeckRepository = (
  dbUrlOrClient: string | Client,
): PlaytestDeckRepository => {
  let client: Client | null = typeof dbUrlOrClient === 'string' ? null : dbUrlOrClient;
  let readyPromise: Promise<void> | null = null;

  const ensureDb = async (): Promise<Client> => {
    client ??= createClient({
      url: typeof dbUrlOrClient === 'string' ? dbUrlOrClient : ':memory:',
    });
    const activeClient = client;
    if (readyPromise === null) {
      const initPromise = (async () => {
        if (typeof dbUrlOrClient === 'string' && dbUrlOrClient.startsWith('file:')) {
          await activeClient.execute(`PRAGMA journal_mode = WAL`);
          await activeClient.execute(`PRAGMA synchronous = NORMAL`);
          await activeClient.execute(`PRAGMA busy_timeout = 5000`);
        }
        const info = await activeClient.execute(`PRAGMA table_info(engine_deck)`);
        if (info.rows.length > 0) {
          const cols = new Set(info.rows.map((row) => v.parse(pragmaColumnSchema, row).name));
          const missing = REQUIRED_ENGINE_DECK_COLUMNS.filter((col) => !cols.has(col));
          if (missing.length > 0) {
            throw new Error(
              `engine_deck schema mismatch (missing columns: ${missing.join(', ')}). Refusing to drop existing table automatically; run "pnpm reset" or remove the stale database explicitly.`,
            );
          }
        }
        await activeClient.execute(
          `CREATE TABLE IF NOT EXISTS engine_deck (
            id integer PRIMARY KEY NOT NULL,
            seed text NOT NULL,
            spec_hash text NOT NULL,
            powers_json text NOT NULL,
            max_delta integer NOT NULL,
            span_value real NOT NULL,
            exit_value real NOT NULL,
            power_value_delta real NOT NULL,
            cards_json text NOT NULL,
            created_at text NOT NULL
          )`,
        );
        await activeClient.execute(
          `CREATE UNIQUE INDEX IF NOT EXISTS engine_deck_seed_spec_idx ON engine_deck (seed, spec_hash)`,
        );
        await activeClient.execute(
          `CREATE TABLE IF NOT EXISTS game_replay (
            id text PRIMARY KEY NOT NULL,
            seed text NOT NULL,
            ruleset_schema_version integer NOT NULL,
            player_count integer NOT NULL,
            action_count integer NOT NULL,
            replay_json text NOT NULL,
            created_at text NOT NULL
          )`,
        );
      })().catch((err: unknown) => {
        if (readyPromise === initPromise) {
          readyPromise = null;
        }
        throw err;
      });
      readyPromise = initPromise;
    }
    await readyPromise;
    return activeClient;
  };

  const getReplay = async (id: string): Promise<StoredReplayRecord | null> => {
    const db = await ensureDb();
    const res = await db.execute({
      sql: `SELECT id, replay_json, created_at FROM game_replay WHERE id = ? LIMIT 1`,
      args: [id],
    });
    const row = res.rows[0];
    if (!row || typeof row.id !== 'string' || typeof row.replay_json !== 'string') {
      return null;
    }
    const parsed: unknown = JSON.parse(row.replay_json);
    const replay = v.parse(v.record(v.string(), v.unknown()), parsed);
    return {
      id: row.id,
      createdAt: typeof row.created_at === 'string' ? row.created_at : '',
      replay,
      canonicalJson: row.replay_json,
    };
  };

  return {
    async listDecks(): Promise<readonly StoredDeckListItem[]> {
      const db = await ensureDb();
      const result = await db.execute(
        `SELECT seed, spec_hash, max_delta, power_value_delta, created_at FROM engine_deck ORDER BY id DESC LIMIT 200`,
      );
      return result.rows.map((raw) => {
        const row = v.parse(listRowSchema, raw);
        return {
          seed: row.seed,
          specHash: row.spec_hash,
          maxDelta: row.max_delta,
          powerValueDelta: row.power_value_delta,
          createdAt: row.created_at,
        };
      });
    },

    async getOrCreateDeck(seed: string): Promise<GeneratedDeck> {
      const db = await ensureDb();
      const specHash = computeDeckSpecHash(createCanonicalDeckSpec(seed));

      const found = await db.execute({
        sql: `SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1`,
        args: [seed, specHash],
      });

      const firstRow = found.rows[0];
      if (firstRow) {
        const row = v.parse(storedDeckRowSchema, firstRow);
        return {
          seed: row.seed,
          specHash: row.spec_hash,
          powers: parsePowersJson(row.powers_json),
          config: resolveDeckConfig({
            maxDelta: row.max_delta,
            spanValue: row.span_value,
            exitValue: row.exit_value,
          }),
          cards: parseCardsJson(row.cards_json),
          powerValueDelta: row.power_value_delta,
          source: 'store',
        };
      }

      const created = generateCanonicalDeck(seed);
      await db.execute({
        sql: `INSERT OR IGNORE INTO engine_deck (seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        args: [
          created.seed,
          created.specHash,
          JSON.stringify(created.powers),
          created.config.maxDelta,
          created.config.spanValue,
          created.config.exitValue,
          created.powerValueDelta,
          JSON.stringify(created.cards),
          new Date().toISOString(),
        ],
      });

      return created;
    },

    async saveReplay(input): Promise<SaveReplayOutcome> {
      const db = await ensureDb();
      const createdAt = new Date().toISOString();
      const insertRes = await db.execute({
        sql: `INSERT OR IGNORE INTO game_replay (id, seed, ruleset_schema_version, player_count, action_count, replay_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)`,
        args: [
          input.id,
          input.seed,
          input.rulesetSchemaVersion,
          input.playerCount,
          input.actionCount,
          input.canonicalJson,
          createdAt,
        ],
      });
      const existing = insertRes.rowsAffected === 0 ? await getReplay(input.id) : null;
      if (existing) {
        if (existing.canonicalJson !== input.canonicalJson) {
          return { status: 'conflict' };
        }
        return { status: 'saved', record: existing };
      }
      const parsed: unknown = JSON.parse(input.canonicalJson);
      const replay = v.parse(v.record(v.string(), v.unknown()), parsed);
      return {
        status: 'saved',
        record: {
          id: input.id,
          createdAt,
          replay,
          canonicalJson: input.canonicalJson,
        },
      };
    },

    getReplay,
  };
};
