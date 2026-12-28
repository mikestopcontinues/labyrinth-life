import type { IncomingMessage, ServerResponse } from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite-plus';

const currentDir = path.dirname(fileURLToPath(import.meta.url));
const sqlitePath = path.resolve(currentDir, '../../sqlite.db');

type DeckApiListener = (req: IncomingMessage, res: ServerResponse) => Promise<void>;

const isDevHandlerModule = (
  mod: unknown,
): mod is { readonly createDeckApiRequestListener: (dbUrl: string) => DeckApiListener } =>
  typeof mod === 'object' &&
  mod !== null &&
  'createDeckApiRequestListener' in mod &&
  typeof mod.createDeckApiRequestListener === 'function';

const createHonoDeckApiPlugin = () => ({
  name: 'labyrinth-life-hono-deck-api',
  configureServer(server: {
    ssrLoadModule: (url: string) => Promise<unknown>;
    middlewares: {
      use: (handler: (req: IncomingMessage, res: ServerResponse, next: () => void) => void) => void;
    };
  }) {
    let listenerPromise: Promise<DeckApiListener> | null = null;

    const getListener = (): Promise<DeckApiListener> => {
      listenerPromise ??= server.ssrLoadModule('/src/server/devHandler.ts').then((mod) => {
        if (!isDevHandlerModule(mod)) {
          throw new Error('Failed to load playtest Hono deck API dev handler.');
        }
        return mod.createDeckApiRequestListener(`file:${sqlitePath}`);
      });
      return listenerPromise;
    };

    server.middlewares.use((req, res, next) => {
      if (!req.url?.startsWith('/api/')) {
        next();
        return;
      }
      void getListener()
        .then((listener) => listener(req, res))
        .catch((err: unknown) => {
          res.statusCode = 500;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ error: err instanceof Error ? err.message : String(err) }));
        });
    });
  },
});

const apiProxy = process.env.PLAYTEST_API_PROXY?.trim();
const useApiProxy = Boolean(apiProxy);

export default defineConfig({
  plugins: useApiProxy ? [solid()] : [solid(), createHonoDeckApiPlugin()],
  server: {
    port: 4173,
    ...(apiProxy
      ? {
          proxy: {
            '/api': {
              target: apiProxy,
              changeOrigin: true,
              ws: true,
            },
          },
        }
      : {}),
  },
  worker: {
    format: 'es',
  },
  ssr: {
    noExternal: ['@lablife/contract', '@lablife/engine'],
  },
  optimizeDeps: {
    exclude: ['@lablife/contract', '@lablife/engine', '@lablife/ui'],
  },
});
