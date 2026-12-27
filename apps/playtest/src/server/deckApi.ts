import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { serveStatic } from '@hono/node-server/serve-static';
import { RULESET_SCHEMA_VERSION } from '@lablife/contract';
import { rulesetSchema, validateRulesetCoherence } from '@lablife/engine';
import { Hono } from 'hono';
import * as v from 'valibot';
import type { PlaytestDeckRepository } from './deckStore';

const MAX_REPLAY_BYTES = 256 * 1024;

const replayBodySchema = v.object({
  rulesetSchemaVersion: v.literal(RULESET_SCHEMA_VERSION),
  seed: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(128)),
  playerCount: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  targetPoints: v.pipe(v.number(), v.integer(), v.minValue(3), v.maxValue(200)),
  ruleset: v.record(v.string(), v.unknown()),
  actions: v.array(v.unknown()),
});

const rulesetCoherenceFieldsSchema = v.object({
  devianceMode: v.optional(v.picklist(['swap-cards', 'sanctuary'])),
  knowHowMode: v.optional(v.picklist(['remove-only', 'remove-and-draw', 'sanctuary'])),
  luckMode: v.optional(
    v.picklist(['discard-and-draw', 'draw2-keep3', 'draw3-keep3', 'top-deck-power', 'sanctuary']),
  ),
  marketMode: v.optional(v.picklist(['blind-deck', 'open2', 'open3'])),
  goalSwapMode: v.optional(v.picklist(['blind-top', 'draw2-pick1', 'crossroads3'])),
  creativityMode: v.optional(v.picklist(['board-only', 'board-or-market'])),
});

const nestedRulesetCoherenceSchema = v.object({
  deck: v.optional(
    v.object({
      market: v.optional(v.picklist(['blind-deck', 'open2', 'open3'])),
    }),
  ),
  hazards: v.optional(
    v.object({
      goalSwap: v.optional(v.picklist(['blind-top', 'draw2-pick1', 'crossroads3'])),
    }),
  ),
  powers: v.optional(
    v.object({
      creativity: v.optional(v.picklist(['board-only', 'board-or-market'])),
    }),
  ),
});

const COHERENCE_FIELD_KEYS = [
  'devianceMode',
  'knowHowMode',
  'luckMode',
  'marketMode',
  'goalSwapMode',
  'creativityMode',
] as const;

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
    let raw: unknown;
    try {
      raw = JSON.parse(rawText);
    } catch {
      return c.json({ error: 'Invalid JSON body for replay payload.' }, 400);
    }
    const parsed = v.safeParse(replayBodySchema, raw);
    if (!parsed.success) {
      return c.json({ error: parsed.issues[0]?.message ?? 'Invalid replay payload.' }, 400);
    }
    const data = parsed.output;
    const rs = data.ruleset;
    const isFullWireConfig =
      'commandSteps' in rs || 'connectivityMode' in rs || 'deckExhaustionMode' in rs;
    if (isFullWireConfig) {
      const parsedRuleset = v.safeParse(rulesetSchema, rs);
      if (!parsedRuleset.success) {
        return c.json(
          { error: parsedRuleset.issues[0]?.message ?? 'Invalid replay ruleset config.' },
          400,
        );
      }
      const coherence = validateRulesetCoherence(parsedRuleset.output);
      if (!coherence.ok) {
        return c.json({ error: coherence.violations[0]!.message }, 400);
      }
    } else if (COHERENCE_FIELD_KEYS.some((k) => k in rs)) {
      const parsedFields = v.safeParse(rulesetCoherenceFieldsSchema, rs);
      if (!parsedFields.success) {
        return c.json(
          { error: parsedFields.issues[0]?.message ?? 'Invalid replay ruleset fields.' },
          400,
        );
      }
      const coherence = validateRulesetCoherence(parsedFields.output);
      if (!coherence.ok) {
        return c.json({ error: coherence.violations[0]!.message }, 400);
      }
    } else if ('deck' in rs || 'hazards' in rs || 'powers' in rs) {
      const parsedNested = v.safeParse(nestedRulesetCoherenceSchema, rs);
      if (!parsedNested.success) {
        return c.json(
          { error: parsedNested.issues[0]?.message ?? 'Invalid nested RulesetSpec fields.' },
          400,
        );
      }
      const nestedCoherence = validateRulesetCoherence({
        marketMode: parsedNested.output.deck?.market,
        goalSwapMode: parsedNested.output.hazards?.goalSwap,
        creativityMode: parsedNested.output.powers?.creativity,
      });
      if (!nestedCoherence.ok) {
        return c.json({ error: nestedCoherence.violations[0]!.message }, 400);
      }
    }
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
