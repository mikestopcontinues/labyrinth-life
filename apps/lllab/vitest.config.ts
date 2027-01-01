import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const isWatch = process.argv.join(' ').includes('watch');
const sharedAlias = {
  '~': path.resolve(appDir, 'src'),
};

export default defineConfig({
  test: {
    coverage: {
      enabled: !isWatch,
      provider: 'v8',
      clean: true,
      cleanOnRerun: true,
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'lcov' : 'html'],
      reportsDirectory: '.test/unit',
      include: ['src/lib/domain/**/*.ts', 'src/lib/client/**/*.{ts,svelte.ts}', 'src/ui/**/*.ts'],
      exclude: ['**/*.{config,test,spec,mock}.*', '**/*.d.ts', 'src/test/**'],
      thresholds: {
        statements: 85,
        branches: 78,
        functions: 85,
        lines: 85,
      },
    },
    projects: [
      {
        resolve: { alias: sharedAlias },
        test: {
          name: 'domain',
          environment: 'node',
          include: ['src/lib/domain/**/*.test.ts', 'src/ui/**/*.test.ts'],
        },
      },
      {
        plugins: [svelte()],
        resolve: {
          alias: {
            ...sharedAlias,
            '$app/navigation': path.resolve(appDir, 'src/test/mocks/appNavigation.ts'),
            '$app/state': path.resolve(appDir, 'src/test/mocks/appState.ts'),
          },
          conditions: ['browser'],
        },
        test: {
          name: 'client',
          environment: 'happy-dom',
          include: ['src/lib/client/**/*.test.ts', 'src/**/*.svelte.test.ts'],
        },
      },
    ],
  },
});
