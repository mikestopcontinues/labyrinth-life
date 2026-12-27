import path from 'node:path';
import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(appDir, '../..');

const extraAllowedDirs = [
  process.env.LLLAB_DATA_DIR,
  process.env.LLLAB_AUDIENCE_DATA_DIR,
  process.env.LLLAB_AUDIENCE_WORKTREE,
  process.env.LLLAB_SOLO_DATA_DIR,
].filter((dir): dir is string => Boolean(dir && dir.trim().length > 0));

export default defineConfig({
  plugins: [
    solid({
      start: {
        nodeServer: true,
        app: './src/App.tsx',
        document: './src/Document.tsx',
        middleware: './src/middleware.ts',
      },
      ssr: true,
      serverFunctions: true,
      env: true,
    }),
  ],
  resolve: {
    alias: {
      '~': path.resolve(appDir, 'src'),
    },
  },
  optimizeDeps: {
    include: ['echarts/core', 'echarts/charts', 'echarts/components', 'echarts/renderers'],
    exclude: ['@lablife/contract', '@lablife/ui', '@lablife/audience'],
  },
  ssr: {
    noExternal: ['@lablife/contract', '@lablife/ui', '@lablife/audience'],
  },
  server: {
    port: 4174,
    strictPort: true,
    fs: {
      allow: ['.', repoRoot, ...extraAllowedDirs],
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
