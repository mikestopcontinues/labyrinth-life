import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite-plus';

const apiProxy = process.env.PLAYTEST_API_PROXY?.trim() || 'http://127.0.0.1:8787';

export default defineConfig({
  plugins: [solid()],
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
    noExternal: ['@lablife/contract', '@lablife/engine'],
  },
  optimizeDeps: {
    exclude: ['@lablife/contract', '@lablife/engine', '@lablife/ui'],
  },
});
