import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createClient, type Client } from '@libsql/client';
import type { GeneratedDeck } from '@labyrinth-life/engine';
import solid from '@solidjs/vite-plugin';
import { defineConfig, type Plugin } from 'vite';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SQLITE_PATH = path.resolve(__dirname, '../../sqlite.db');

const createDeckStoreMiddlewarePlugin = (): Plugin => {
  let client: Client | null = null;
  let tableReady: Promise<void> | null = null;

  const ensureDb = async (): Promise<Client> => {
    if (!client) {
      client = createClient({ url: `file:${SQLITE_PATH}` });
    }
    if (!tableReady) {
      tableReady = client
        .execute(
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
        )
        .then(async () => {
          await client!.execute(
            `CREATE UNIQUE INDEX IF NOT EXISTS engine_deck_seed_spec_idx ON engine_deck (seed, spec_hash)`,
          );
        });
    }
    await tableReady;
    return client;
  };

  return {
    name: 'labyrinth-life-sqlite-deck-store',
    configureServer(server) {
      server.middlewares.use('/api/decks', async (req, res, next) => {
        if (req.method !== 'GET') {
          next();
          return;
        }
        try {
          const urlPath = (req.url ?? '/').split('?')[0] ?? '/';
          const rawSeed = decodeURIComponent(urlPath.replace(/^\/+/, '')).trim();
          const db = await ensureDb();

          if (!rawSeed) {
            const list = await db.execute(
              `SELECT seed, spec_hash, max_delta, power_value_delta, created_at FROM engine_deck ORDER BY id DESC LIMIT 200`,
            );
            res.setHeader('Content-Type', 'application/json');
            res.end(JSON.stringify({ decks: list.rows }));
            return;
          }

          const engineMod = (await server.ssrLoadModule('@labyrinth-life/engine')) as {
            computeDeckSpecHash: (spec: unknown) => string;
            createCanonicalDeckSpec: (seed: string) => unknown;
            generateCanonicalDeck: (seed: string) => GeneratedDeck;
          };
          const specHash = engineMod.computeDeckSpecHash(
            engineMod.createCanonicalDeckSpec(rawSeed),
          );

          const found = await db.execute({
            sql: `SELECT seed, spec_hash, powers_json, max_delta, span_value, exit_value, power_value_delta, cards_json FROM engine_deck WHERE seed = ? AND spec_hash = ? LIMIT 1`,
            args: [rawSeed, specHash],
          });

          if (found.rows.length > 0) {
            const row = found.rows[0]!;
            const payload = {
              seed: String(row.seed),
              specHash: String(row.spec_hash),
              powers: JSON.parse(String(row.powers_json)),
              config: {
                maxDelta: Number(row.max_delta),
                maxTries: 10,
                spanValue: Number(row.span_value),
                exitValue: Number(row.exit_value),
              },
              cards: JSON.parse(String(row.cards_json)),
              powerValueDelta: Number(row.power_value_delta),
              source: 'store' as const,
            };
            res.setHeader('Content-Type', 'application/json');
            res.end(JSON.stringify(payload));
            return;
          }

          const created = engineMod.generateCanonicalDeck(rawSeed);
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

          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify(created));
        } catch (err) {
          res.statusCode = 500;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ error: err instanceof Error ? err.message : String(err) }));
        }
      });
    },
  };
};

export default defineConfig({
  plugins: [solid(), createDeckStoreMiddlewarePlugin()],
  server: {
    port: 4173,
  },
  optimizeDeps: {
    exclude: ['@labyrinth-life/engine'],
  },
});
