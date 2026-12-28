import fs from 'node:fs/promises';
import path from 'node:path';
import { serveStatic } from '@hono/node-server/serve-static';
import { canonicalizeReplayJson, type CanonicalizedReplay } from '@lablife/engine';
import { Hono } from 'hono';
import * as v from 'valibot';
import type { PlaytestDeckRepository } from './deckStore';

const MAX_REPLAY_BYTES = 256 * 1024;

const readBoundedBodyText = async (request: Request, maxBytes: number): Promise<string | null> => {
  const contentLength = request.headers.get('content-length');
  if (contentLength !== null) {
    const declared = Number(contentLength);
    if (Number.isFinite(declared) && declared > maxBytes) {
      return null;
    }
  }
  if (!request.body) {
    return '';
  }
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;

  const pump = async (): Promise<boolean> => {
    const { done, value } = await reader.read();
    if (done) return true;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel();
      return false;
    }
    chunks.push(value);
    return pump();
  };

  try {
    const withinLimit = await pump();
    if (!withinLimit) return null;
  } finally {
    reader.releaseLock();
  }
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(merged);
};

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
    const rawText = await readBoundedBodyText(c.req.raw, MAX_REPLAY_BYTES);
    if (rawText === null) {
      return c.json({ error: `Replay exceeds maximum size of ${MAX_REPLAY_BYTES} bytes.` }, 413);
    }
    let canonical: CanonicalizedReplay;
    try {
      canonical = canonicalizeReplayJson(rawText);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      const status = message.includes('exceeds maximum size') ? 413 : 400;
      return c.json({ error: message }, status);
    }
    await repo.saveReplay({
      id: canonical.id,
      seed: canonical.seed,
      rulesetSchemaVersion: canonical.rulesetSchemaVersion,
      playerCount: canonical.playerCount,
      actionCount: canonical.actionCount,
      canonicalJson: canonical.canonicalJson,
    });
    return c.json(
      {
        id: canonical.id,
        rulesetSchemaVersion: canonical.rulesetSchemaVersion,
        actionCount: canonical.actionCount,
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
    const body =
      `{"id":${JSON.stringify(record.id)},` +
      `"createdAt":${JSON.stringify(record.createdAt)},` +
      `"replay":${record.canonicalJson}}`;
    return c.body(body, 200, { 'Content-Type': 'application/json; charset=utf-8' });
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
