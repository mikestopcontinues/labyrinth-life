// import

import { defineConfig } from 'vitest/config';
import envPlugin from 'vite-plugin-environment';
import tsconfigPlugin from 'vite-tsconfig-paths';

// vars

const coveredAt = 85;
const isWatch = process.argv.join(' ').includes('watch');

// export

export default defineConfig({
  plugins: [envPlugin('all'), tsconfigPlugin()],

  test: {
    clearMocks: true,
    passWithNoTests: true,
    testTimeout: 10_000,
    hideSkippedTests: true,
    mockReset: true,

    coverage: {
      enabled: !isWatch,
      all: true,
      clean: true,
      cleanOnRerun: true,
      reporter: [
        'text-summary',
        process.env.GITHUB_ACTIONS ? 'github-actions' : 'html',
      ],
      reportsDirectory: '.test/unit',
      exclude: [
        '**/*.{config,test,spec,mock}.*',
        'src/commands/*.sh.ts',
        'packages/engine/src/cli.ts',
        'packages/engine/src/wasmBrowser.ts',
        'packages/engine/dist-wasm/**',
        'apps/**',
      ],

      thresholds: {
        branches: coveredAt,
        functions: coveredAt,
        lines: coveredAt,
        statements: coveredAt,
      },
    },

    include: ['**/*.test.{js,mjs,cjs,ts,mts,cts,jsx,tsx}'],

    exclude: ['**/.*/**', '**/node_modules/**', '**/*.{config,spec,mock}.*'],
  },
});
