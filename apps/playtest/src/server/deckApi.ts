import { Hono } from 'hono';
import * as v from 'valibot';
import type { PlaytestDeckRepository } from './deckStore';

const seedParamSchema = v.pipe(
  v.string(),
  v.trim(),
  v.minLength(1, 'Deck seed must not be empty.'),
  v.maxLength(128, 'Deck seed must be 128 characters or fewer.'),
);

export const createDeckApiApp = (repo: PlaytestDeckRepository): Hono => {
  const app = new Hono();

  app.onError((err, c) => {
    const message = err instanceof Error ? err.message : String(err);
    return c.json({ error: message }, 500);
  });

  app.get('/api/health', (c) => c.json({ ok: true }));

  app.get('/api/decks', async (c) => {
    const decks = await repo.listDecks();
    return c.json({ decks });
  });

  app.get('/api/decks/:seed', async (c) => {
    const parsed = v.safeParse(seedParamSchema, c.req.param('seed'));
    if (!parsed.success) {
      return c.json({ error: parsed.issues[0]?.message ?? 'Invalid deck seed.' }, 400);
    }
    const deck = await repo.getOrCreateDeck(parsed.output);
    return c.json(deck);
  });

  return app;
};
