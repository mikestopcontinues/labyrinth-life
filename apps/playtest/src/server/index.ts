import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { serve } from '@hono/node-server';
import { initEngine } from '@labyrinth-life/engine';
import { createDeckApiApp } from './deckApi';
import { createSqlitePlaytestDeckRepository } from './deckStore';

const currentDir = path.dirname(fileURLToPath(import.meta.url));
const defaultSqlitePath = path.resolve(currentDir, '../../../../sqlite.db');
const defaultDistDir = path.resolve(currentDir, '../../dist');
const dbUrl = process.env.DB_URL ?? `file:${defaultSqlitePath}`;
const hostname = process.env.PLAYTEST_HOST ?? '0.0.0.0';
const port = Number(process.env.PLAYTEST_API_PORT ?? process.env.PORT ?? 4175);
const staticDir =
  process.env.PLAYTEST_STATIC_DIR ?? (fs.existsSync(defaultDistDir) ? defaultDistDir : undefined);

await initEngine();

const app = createDeckApiApp(createSqlitePlaytestDeckRepository(dbUrl), {
  staticDir,
  version: process.env.LABLIFE_VERSION,
  commit: process.env.LABLIFE_COMMIT,
});

serve({ fetch: app.fetch, hostname, port }, (info) => {
  console.log(
    `Labyrinth Life server listening on http://${hostname}:${info.port}` +
      (staticDir ? ` (serving ${staticDir})` : ' (API only)'),
  );
});
