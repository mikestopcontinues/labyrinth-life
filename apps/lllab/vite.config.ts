import path from 'node:path';
import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite-plus';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(appDir, '../..');
const labdUrl = process.env.LABLIFE_LABD_URL?.trim() || 'http://127.0.0.1:4175';

export default defineConfig({
  plugins: [solid()],
  resolve: {
    alias: {
      '~': path.resolve(appDir, 'src'),
    },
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
  },
  preview: {
    port: 4174,
    strictPort: true,
  },
  build: {
    cssMinify: 'lightningcss',
  },
});
