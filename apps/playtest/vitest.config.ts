import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const isWatch = process.argv.join(' ').includes('watch');

export default defineConfig({
  test: {
    clearMocks: true,
    mockReset: true,
    coverage: {
      enabled: !isWatch,
      provider: 'v8',
      clean: true,
      cleanOnRerun: true,
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'lcov' : 'html'],
      reportsDirectory: '.test/unit',
      include: ['src/**/*.ts'],
      exclude: [
        '**/*.{config,test,spec,mock}.*',
        '**/*.d.ts',
        'src/test/**',
        'src/worker/aiWorker.ts',
        'src/routes/**/*.ts',
      ],
      thresholds: {
        statements: 85,
        branches: 80,
        functions: 85,
        lines: 85,
      },
    },
    projects: [
      {
        test: {
          name: 'unit',
          environment: 'node',
          clearMocks: true,
          mockReset: true,
          include: ['src/**/*.test.ts'],
          exclude: ['src/**/*.svelte.test.ts'],
        },
      },
      {
        plugins: [svelte()],
        resolve: {
          alias: {
            '#wasm-runtime': path.resolve(appDir, '../../packages/engine/src/wasmNode.ts'),
            '$app/navigation': path.resolve(appDir, 'src/test/mocks/appNavigation.ts'),
            '$app/state': path.resolve(appDir, 'src/test/mocks/appState.ts'),
          },
          conditions: ['browser'],
        },
        test: {
          name: 'ui',
          environment: 'happy-dom',
          clearMocks: true,
          mockReset: true,
          include: ['src/**/*.svelte.test.ts'],
        },
      },
    ],
  },
});
