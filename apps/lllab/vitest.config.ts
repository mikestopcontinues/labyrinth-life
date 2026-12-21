import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const envModulePath = path.resolve(appDir, 'env.ts');

export default defineConfig({
  plugins: [
    {
      name: 'lllab-vitest-virtual-boundaries',
      resolveId(id) {
        if (id === 'server-only') return '\0server-only';
        if (id === 'virtual:solid-env/server') return '\0virtual:solid-env/server';
        return null;
      },
      load(id) {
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
    },
  ],
  resolve: {
    alias: {
      '~': path.resolve(appDir, 'src'),
    },
  },
  test: {
    environment: 'node',
    include: ['src/**/*.test.ts'],
  },
});
