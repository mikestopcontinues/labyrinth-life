import path from 'node:path';
import { fileURLToPath } from 'node:url';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite-plus';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(appDir, '../..');
const labdUrl = process.env.LABLIFE_LABD_URL?.trim() || 'http://127.0.0.1:4175';

export default defineConfig({
  plugins: [
    sveltekit({
      adapter: adapter({
        pages: 'dist',
        assets: 'dist',
        fallback: 'index.html',
        strict: true,
      }),
      paths: {
        relative: false,
      },
    }),
  ],
  resolve: {
    alias: {
      '~': path.resolve(appDir, 'src'),
    },
    ...(process.env.VITEST ? { conditions: ['browser'] } : {}),
  },
  ssr: {
    noExternal: ['@lablife/contract', '@lablife/ui'],
  },
  optimizeDeps: {
    include: ['echarts/core', 'echarts/charts', 'echarts/components', 'echarts/renderers'],
    exclude: ['@lablife/contract', '@lablife/ui'],
  },
  server: {
    port: 4174,
    strictPort: true,
    proxy: {
      '/api': {
        target: labdUrl,
        changeOrigin: false,
      },
    },
    fs: {
      allow: ['.', repoRoot],
    },
    watch: {
      ignored: [
        '**/.test/**',
        '**/.e2e-data/**',
        '**/test-results/**',
        '**/dist/**',
        '**/target/**',
        '**/checkpoints/**',
      ],
    },
  },
  preview: {
    port: 4174,
    strictPort: true,
  },
  build: {
    cssMinify: 'lightningcss',
  },
});
