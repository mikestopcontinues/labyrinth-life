import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, type Plugin } from 'vite-plus';

const apiProxy = process.env.PLAYTEST_API_PROXY?.trim() || 'http://127.0.0.1:8787';

function sourceToBuffer(source: string | Uint8Array): Buffer {
  return typeof source === 'string'
    ? Buffer.from(source, 'utf8')
    : Buffer.from(source.buffer, source.byteOffset, source.byteLength);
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
          const dotIdx = base.indexOf('.');
          if (dotIdx > 0) {
            mainWasms.set(base.slice(0, dotIdx), base);
          }
        }
      }
      if (mainWasms.size === 0) return;

      const replacements: Array<[string, string]> = [];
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
        if (!match) continue;
        const mainBase = mainWasms.get(match[1] ?? '');
        if (!mainBase) continue;
        const mainItem = bundle[`_app/immutable/assets/${mainBase}`];
        if (!mainItem || mainItem.type !== 'asset') continue;
        if (!sourceToBuffer(mainItem.source).equals(sourceToBuffer(item.source))) continue;
        replacements.push([`assets/${workerBase}`, `../assets/${mainBase}`]);
        delete bundle[fileName];
      }
      if (replacements.length === 0) return;

      for (const [fileName, item] of Object.entries(bundle)) {
        if (!fileName.startsWith('_app/immutable/workers/') || !fileName.endsWith('.js')) continue;
        if (item.type === 'chunk') {
          let next = item.code;
          for (const [from, to] of replacements) {
            next = next.replaceAll(from, to);
          }
          item.code = next;
        } else if (item.type === 'asset') {
          let next = sourceToBuffer(item.source).toString('utf8');
          for (const [from, to] of replacements) {
            next = next.replaceAll(from, to);
          }
          item.source = next;
        }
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
        fallback: '200.html',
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
