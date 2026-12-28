import fs from 'node:fs/promises';
import path from 'node:path';
import { serveStatic } from '@hono/node-server/serve-static';
import { tryCanonicalizeReplayJson } from '@lablife/engine';
import { Hono } from 'hono';
import * as v from 'valibot';
import type { PlaytestDeckRepository } from './deckStore';

const MAX_REPLAY_BYTES = 256 * 1024;
const IMMUTABLE_CACHE_CONTROL = 'public, max-age=31536000, immutable';
const REVALIDATE_CACHE_CONTROL = 'public, max-age=0, must-revalidate';
const VERSION_PINNED_MODEL_PATH_RE = /^\/models\/[^/]+\.v[1-9]\d*\.[^/]+$/;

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

  try {
    while (true) {
      // Sequential stream chunks must be read iteratively (never recursively) to avoid stack/frame amplification.
      // oxlint-disable-next-line no-await-in-loop
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > maxBytes) {
        // oxlint-disable-next-line no-await-in-loop
        await reader.cancel();
        return null;
      }
      chunks.push(value);
    }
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
    const outcome = tryCanonicalizeReplayJson(rawText);
    if (!outcome.ok) {
      return c.json({ error: outcome.error }, outcome.status);
    }
    const canonical = outcome.value;
    const saved = await repo.saveReplay({
      id: canonical.id,
      seed: canonical.seed,
      rulesetSchemaVersion: canonical.rulesetSchemaVersion,
      playerCount: canonical.playerCount,
      actionCount: canonical.actionCount,
      canonicalJson: canonical.canonicalJson,
    });
    if (saved.status === 'conflict') {
      return c.json({ error: `Replay id collision for '${canonical.id}'.` }, 409);
    }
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
        c.header('Cache-Control', IMMUTABLE_CACHE_CONTROL);
      }
    });

    app.use('/models/*', async (c, next) => {
      await next();
      if (c.res.status === 200) {
        const cacheControl = VERSION_PINNED_MODEL_PATH_RE.test(c.req.path)
          ? IMMUTABLE_CACHE_CONTROL
          : REVALIDATE_CACHE_CONTROL;
        c.header('Cache-Control', cacheControl);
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
