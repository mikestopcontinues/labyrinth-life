import { getRequestListener } from '@hono/node-server';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { createDeckApiApp } from './deckApi';
import { createSqlitePlaytestDeckRepository } from './deckStore';

export type NodeRequestListener = (req: IncomingMessage, res: ServerResponse) => Promise<void>;

export const createDeckApiRequestListener = (dbUrl: string): NodeRequestListener => {
  const app = createDeckApiApp(createSqlitePlaytestDeckRepository(dbUrl));
  return getRequestListener(app.fetch);
};
