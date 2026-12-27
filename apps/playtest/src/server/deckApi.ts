import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { serveStatic } from '@hono/node-server/serve-static';
import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { Hono } from 'hono';
import * as v from 'valibot';
import type { PlaytestDeckRepository } from './deckStore';

const replayBodySchema = v.object({
  rulesetSchemaVersion: v.literal(RULESET_SCHEMA_VERSION),
  seed: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(128)),
  playerCount: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  targetPoints: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(200)),
  ruleset: v.record(v.string(), v.unknown()),
  actions: v.array(v.unknown()),
});

const seedParamSchema = v.pipe(
  v.string(),
  v.trim(),
  v.minLength(1, 'Deck seed must not be empty.'),
  v.maxLength(128, 'Deck seed must be 128 characters or fewer.'),
);

export type DeckApiOptions = {
  readonly staticDir?: string;
  readonly version?: string;
  readonly commit?: string;
};

export const createDeckApiApp = (
  repo: PlaytestDeckRepository,
  options: DeckApiOptions = {},
): Hono => {
  const app = new Hono();
  const version = options.version ?? process.env.LABLIFE_VERSION ?? 'dev';
  const commit = options.commit ?? process.env.LABLIFE_COMMIT ?? 'unknown';

  app.onError((err, c) => {
    const message = err instanceof Error ? err.message : String(err);
    return c.json({ error: message }, 500);
  });

  app.get('/api/health', (c) => c.json({ ok: true, version, commit }));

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

  app.post('/api/replays', async (c) => {
    const raw: unknown = await c.req.json();
    const parsed = v.safeParse(replayBodySchema, raw);
    if (!parsed.success) {
      return c.json({ error: parsed.issues[0]?.message ?? 'Invalid replay payload.' }, 400);
    }
    const data = parsed.output;
    const digest = createHash('sha256').update(JSON.stringify(data)).digest('hex').slice(0, 16);
    const id = `rpl-${digest}`;
    await repo.saveReplay({
      id,
      seed: data.seed,
      rulesetSchemaVersion: data.rulesetSchemaVersion,
      playerCount: data.playerCount,
      actionCount: data.actions.length,
      replay: { ...data },
    });
    return c.json(
      {
        id,
        rulesetSchemaVersion: data.rulesetSchemaVersion,
        actionCount: data.actions.length,
      },
      201,
    );
  });

  app.get('/api/replays/:id', async (c) => {
    const id = c.req.param('id').trim();
    if (!id || id.includes('/') || id.includes('..')) {
      return c.json({ error: 'Invalid replay id.' }, 400);
    }
    const record = await repo.getReplay(id);
    if (!record) {
      return c.json({ error: `Replay '${id}' not found.` }, 404);
    }
    return c.json(record);
  });

  if (options.staticDir) {
    const resolvedDir = path.resolve(options.staticDir);
    const relativeRoot = path.relative(process.cwd(), resolvedDir) || '.';
    const indexPath = path.join(resolvedDir, 'index.html');
    let cachedIndexHtml: string | null = null;

    app.use('/assets/*', async (c, next) => {
      await next();
      if (c.res.status === 200) {
        c.header('Cache-Control', 'public, max-age=31536000, immutable');
      }
    });

    app.use('/models/*', async (c, next) => {
      await next();
      if (c.res.status === 200) {
        c.header('Cache-Control', 'public, max-age=31536000, immutable');
      }
    });

    app.use(
      '/*',
      serveStatic({
        root: relativeRoot,
        onFound: (filePath, c) => {
          if (filePath.endsWith('index.html')) {
            c.header('Cache-Control', 'no-cache');
          }
        },
      }),
    );

    app.get('*', async (c) => {
      if (c.req.path.startsWith('/api/')) {
        return c.json({ error: 'Not found' }, 404);
      }
      try {
        cachedIndexHtml ??= await fs.readFile(indexPath, 'utf8');
        c.header('Cache-Control', 'no-cache');
        return c.html(cachedIndexHtml);
      } catch {
        return c.text('Labyrinth Life client bundle not built yet.', 503);
      }
    });
  }

  return app;
};
