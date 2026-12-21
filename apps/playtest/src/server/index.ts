import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { serve } from '@hono/node-server';
import { createDeckApiApp } from './deckApi';
import { createSqlitePlaytestDeckRepository } from './deckStore';

const currentDir = path.dirname(fileURLToPath(import.meta.url));
const defaultSqlitePath = path.resolve(currentDir, '../../../../sqlite.db');
const dbUrl = process.env.DB_URL ?? `file:${defaultSqlitePath}`;
const port = Number(process.env.PLAYTEST_API_PORT ?? 4174);

const app = createDeckApiApp(createSqlitePlaytestDeckRepository(dbUrl));

serve({ fetch: app.fetch, port }, (info) => {
  console.log(`Labyrinth Life deck API listening on http://localhost:${info.port}`);
});
