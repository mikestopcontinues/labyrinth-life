import path from 'node:path';
import { fileURLToPath } from 'node:url';
import solid from '@solidjs/vite-plugin';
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
      exclude: ['**/*.{config,test,spec,mock}.*', '**/*.d.ts', 'src/worker/aiWorker.ts'],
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
          exclude: ['src/controllers/usePlayControllers.test.ts'],
        },
      },
      {
        plugins: [solid()],
        resolve: {
          alias: {
            '#wasm-runtime': path.resolve(appDir, '../../packages/engine/src/wasmNode.ts'),
          },
          conditions: ['browser', 'development'],
        },
        test: {
          name: 'ui',
          environment: 'jsdom',
          clearMocks: true,
          mockReset: true,
          include: ['src/controllers/usePlayControllers.test.ts', 'src/**/*.test.tsx'],
        },
      },
    ],
  },
});
