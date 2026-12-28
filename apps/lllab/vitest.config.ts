import path from 'node:path';
import { fileURLToPath } from 'node:url';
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
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'github-actions' : 'html'],
      reportsDirectory: '.test/unit',
      include: ['src/lib/domain/**/*.ts', 'src/lib/client/**/*.ts', 'src/ui/**/*.ts'],
      exclude: ['**/*.{config,test,spec,mock}.*', '**/*.d.ts'],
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
        resolve: {
          alias: {
            ...sharedAlias,
            'solid-js': path.resolve(appDir, 'node_modules/solid-js/dist/solid.dev.js'),
          },
          conditions: ['browser', 'development'],
        },
        test: {
          name: 'client-hooks',
          environment: 'node',
          include: ['src/lib/client/**/*.test.ts'],
        },
      },
    ],
  },
});
