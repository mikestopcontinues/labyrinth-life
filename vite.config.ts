// import

import { defineConfig } from 'vitest/config';
import macros from 'unplugin-macros/vite';
import dts from 'vite-plugin-dts';
import envPlugin from 'vite-plugin-environment';
import tsconfigPlugin from 'vite-tsconfig-paths';
import fs from 'node:fs';
import { builtinModules } from 'node:module';
import path from 'node:path';

// types

type PackageJson = {
  dependencies?: Record<string, string>;
  devDependencies?: Record<string, string>;
  peerDependencies?: Record<string, string>;
};

// vars

const coveredAt = 75;
const isWatch = process.argv.join(' ').includes('watch');

const pkg = JSON.parse(
  fs.readFileSync(path.resolve(
    process.cwd(),
    'package.json',
  ), 'utf-8'),
) as PackageJson;

// export

export default defineConfig({
  plugins: [
    dts({
      entryRoot: './src',
      exclude: [
        '**/node_modules/**',
        '**/*.temp.*',
      ],
    }),
    envPlugin('all'),
    tsconfigPlugin(),
    // INFO: https://github.com/unplugin/unplugin-macros/blob/main/README.md
    macros({ include: [/\.macro\.[cm]?[jt]sx?$/u] }),
  ],

  build: {
    outDir: '.out',
    minify: !isWatch,
    sourcemap: true,
    emptyOutDir: !isWatch,

    rollupOptions: {
      preserveSymlinks: true,
      external: new RegExp(`^(${[
        ...builtinModules,
        ...builtinModules.map(m => `node:${m}`),
        ...new Set([
          ...Object.keys(pkg.dependencies ?? {}),
          ...Object.keys(pkg.devDependencies ?? {}),
          ...Object.keys(pkg.peerDependencies ?? {}),
        ]).values(),
      ].join('|')})($|\\/)`, 'u'),
    },

    lib: {
      entry: path.resolve(process.cwd(), 'src/index.ts'),
      formats: ['es'],
      fileName(format, entryName) {
        return entryName + (format === 'es' ? '.js' : '.cjs');
      },
    },
  },

  test: {
    clearMocks: true,
    passWithNoTests: true,
    testTimeout: 10_000,
    hideSkippedTests: true,
    // setupFiles: [],
    mockReset: true,

    coverage: {
      enabled: !isWatch,
      all: true,
      clean: true,
      cleanOnRerun: true,
      reporter: [
        'text-summary',
        process.env.GITHUB_ACTIONS
          ? 'github-actions'
          : 'html',
      ],
      reportsDirectory: '.test/unit',
      exclude: ['**/*.{config,test,spec,mock}.*'],

      thresholds: {
        branches: coveredAt,
        functions: coveredAt,
        lines: coveredAt,
        statements: coveredAt,
      },
    },

    include: ['**/*.test.{js,mjs,cjs,ts,mts,cts,jsx,tsx}'],

    exclude: [
      '**/.*/**',
      '**/node_modules/**',
      '**/*.{config,spec,mock}.*',
    ],
  },
});
