import path from 'node:path';
import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
import { defineConfig } from 'vite';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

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
    }),
  ],
  resolve: {
    alias: {
      $lib: path.resolve(__dirname, 'src/lib'),
    },
  },
  server: {
    port: 4174,
    strictPort: true,
    fs: {
      allow: [
        '.',
        '/Users/mike/.gemini/antigravity/brain/6d3e3685-3aa0-4c5d-b96a-86835ff47971/lllab-data',
        '/Users/mike/Code/labyrinth-life-audience/data/audience',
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
