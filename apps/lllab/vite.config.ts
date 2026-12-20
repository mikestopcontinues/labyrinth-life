import path from 'node:path';
import { fileURLToPath } from 'node:url';
import adapter from '@sveltejs/adapter-node';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  plugins: [
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter(),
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
  css: {
    transformer: 'lightningcss',
    lightningcss: {
      drafts: {
        customMedia: true,
      },
    },
  },
  build: {
    cssMinify: 'lightningcss',
  },
});
