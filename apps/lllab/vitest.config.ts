import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const envModulePath = path.resolve(appDir, 'env.ts');

function createVirtualBoundariesPlugin() {
  return {
    name: 'lllab-vitest-virtual-boundaries',
    resolveId(id: string) {
      if (id === 'server-only') return '\0server-only';
      if (id === 'virtual:solid-env/server') return '\0virtual:solid-env/server';
      return null;
    },
    load(id: string) {
      if (id === '\0server-only') return 'export {};';
      if (id === '\0virtual:solid-env/server') {
        return `
import * as v from 'valibot';
import schema from ${JSON.stringify(envModulePath)};
const out = {};
for (const [k, validator] of Object.entries(schema.server)) {
  out[k] = v.parse(validator, process.env[k]);
}
export const env = out;
`;
      }
      return null;
    },
  };
}

const sharedAlias = {
  '~': path.resolve(appDir, 'src'),
};

export default defineConfig({
  test: {
    projects: [
      {
        plugins: [createVirtualBoundariesPlugin()],
        resolve: { alias: sharedAlias },
        test: {
          name: 'server-domain',
          environment: 'node',
          include: [
            'src/lib/domain/**/*.test.ts',
            'src/lib/server/**/*.test.ts',
            'src/ui/**/*.test.ts',
          ],
        },
      },
      {
        plugins: [createVirtualBoundariesPlugin()],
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
