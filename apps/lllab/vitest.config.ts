import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const sharedAlias = {
  '~': path.resolve(appDir, 'src'),
};

export default defineConfig({
  test: {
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
