import path from 'node:path';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, type Plugin } from 'vite-plus';

const apiProxy = process.env.PLAYTEST_API_PROXY?.trim() || 'http://127.0.0.1:8787';

function sourceToBuffer(source: string | Uint8Array): Buffer {
  return typeof source === 'string'
    ? Buffer.from(source, 'utf8')
    : Buffer.from(source.buffer, source.byteOffset, source.byteLength);
}

function escapeRegExp(value: string): string {
  return value.replaceAll(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * SvelteKit 3 names main assets `_app/immutable/assets/[name].[hash][ext]`, while Vite 8's
 * worker sub-build emits `lablife_wasm_bg-[hash].wasm` into `_app/immutable/workers/assets/`.
 * Deduplicate identical `.wasm` assets so dist/ ships one binary and main + worker share HTTP cache.
 */
function dedupeWorkerWasm(): Plugin {
  return {
    name: 'lablife:dedupe-worker-wasm',
    apply: 'build',
    generateBundle(_options, bundle) {
      const mainWasms = new Map<string, string>();
      for (const [fileName, item] of Object.entries(bundle)) {
        if (
          item.type === 'asset' &&
          fileName.startsWith('_app/immutable/assets/') &&
          fileName.endsWith('.wasm')
        ) {
          const base = fileName.slice('_app/immutable/assets/'.length);
          const match = /^(.+)\.([A-Za-z0-9_-]+)\.wasm$/.exec(base);
          if (match?.[1]) {
            mainWasms.set(match[1], fileName);
          }
        }
      }
      if (mainWasms.size === 0) return;

      const duplicates: Array<{
        readonly fileName: string;
        readonly workerBase: string;
        readonly mainFileName: string;
      }> = [];
      for (const [fileName, item] of Object.entries(bundle)) {
        if (
          item.type !== 'asset' ||
          !fileName.startsWith('_app/immutable/workers/assets/') ||
          !fileName.endsWith('.wasm')
        ) {
          continue;
        }
        const workerBase = fileName.slice('_app/immutable/workers/assets/'.length);
        const match = /^(.+)-([A-Za-z0-9_-]+)\.wasm$/.exec(workerBase);
        if (!match?.[1]) continue;
        const mainFileName = mainWasms.get(match[1]);
        if (!mainFileName) continue;
        const mainItem = bundle[mainFileName];
        if (!mainItem || mainItem.type !== 'asset') continue;
        if (!sourceToBuffer(mainItem.source).equals(sourceToBuffer(item.source))) continue;
        duplicates.push({ fileName, workerBase, mainFileName });
      }
      if (duplicates.length === 0) return;

      for (const dup of duplicates) {
        const refPattern = new RegExp(`(?:\\./)?assets/${escapeRegExp(dup.workerBase)}`, 'g');
        let replacedCount = 0;

        for (const [fileName, item] of Object.entries(bundle)) {
          if (!fileName.startsWith('_app/immutable/workers/') || !fileName.endsWith('.js')) {
            continue;
          }
          const relativeTarget = path.posix.relative(
            path.posix.dirname(fileName),
            dup.mainFileName,
          );
          if (item.type === 'chunk') {
            item.code = item.code.replace(refPattern, () => {
              replacedCount += 1;
              return relativeTarget;
            });
          } else if (item.type === 'asset') {
            const prev = sourceToBuffer(item.source).toString('utf8');
            const next = prev.replace(refPattern, () => {
              replacedCount += 1;
              return relativeTarget;
            });
            if (next !== prev) {
              item.source = next;
            }
          }
        }

        if (replacedCount === 0) {
          throw new Error(
            `lablife:dedupe-worker-wasm found duplicate ${dup.fileName} matching ${dup.mainFileName} but rewrote 0 references in _app/immutable/workers/*.js`,
          );
        }
        delete bundle[dup.fileName];
      }
    },
  };
}

export default defineConfig({
  plugins: [
    sveltekit({
      adapter: adapter({
        pages: 'dist',
        assets: 'dist',
        fallback: '404.html',
        strict: true,
      }),
    }),
    dedupeWorkerWasm(),
  ],
  resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined,
  server: {
    port: 4173,
    proxy: {
      '/api': {
        target: apiProxy,
        changeOrigin: true,
        ws: true,
      },
    },
  },
  worker: {
    format: 'es',
  },
  ssr: {
    noExternal: ['@lablife/contract', '@lablife/engine', '@lablife/ui'],
  },
  optimizeDeps: {
    exclude: ['@lablife/contract', '@lablife/engine', '@lablife/ui'],
  },
});
