import { defineConfig, loadEnv } from 'vite-plus';

const coveredAt = 85;
const isWatch = process.argv.join(' ').includes('watch');

export default defineConfig({
  resolve: {
    tsconfigPaths: true,
  },

  fmt: {
    singleQuote: true,
    semi: true,
    tabWidth: 2,
    trailingComma: 'all',
    printWidth: 100,
    ignorePatterns: [
      'node_modules',
      'archive',
      'build',
      'drizzle',
      '.test',
      '.turbo',
      'dist',
      'dist-wasm',
      'crates',
      'target',
      'spec',
      'data',
      'docs',
      'Cargo.toml',
      'Cargo.lock',
      'AGENTS.md',
      'README.md',
      '.ncurc.json',
      'turbo.json',
      'labyrinth-life.code-workspace',
      'pnpm-lock.yaml',
      'apps/lllab/solid-env.d.ts',
    ],
  },

  lint: {
    plugins: ['typescript', 'unicorn', 'oxc', 'import', 'vitest'],
    jsPlugins: ['./lint/boundaries.js'],
    categories: {
      correctness: 'error',
      suspicious: 'error',
      perf: 'error',
    },
    options: {
      typeAware: true,
      typeCheck: true,
    },
    rules: {
      'no-unused-vars': [
        'error',
        {
          argsIgnorePattern: '^_',
          varsIgnorePattern: '^_',
        },
      ],
      eqeqeq: 'error',
      'no-var': 'error',
      'prefer-const': 'error',
      'import/no-unassigned-import': [
        'error',
        {
          allow: ['**/*.css', 'server-only', 'client-only'],
        },
      ],
      'oxc/no-map-spread': 'off',
      'typescript/no-unsafe-class-instance-assignment': 'off',
      'typescript/no-explicit-any': 'error',
      'typescript/no-floating-promises': 'error',
      'typescript/no-misused-promises': 'error',
      'typescript/await-thenable': 'error',
      'typescript/no-unnecessary-type-assertion': 'error',
      'typescript/consistent-type-imports': [
        'error',
        {
          prefer: 'type-imports',
          fixStyle: 'inline-type-imports',
        },
      ],
      'unicorn/prefer-node-protocol': 'error',
      'lllab/no-sveltekit-alias': 'error',
      'lllab/no-client-server-import': 'error',
    },
    overrides: [
      {
        files: ['**/*.test.ts', '**/*.mock.ts'],
        rules: {
          'oxc/approx-constant': 'off',
          'vitest/require-to-throw-message': 'off',
          'vitest/require-mock-type-parameters': 'off',
          'vitest/no-conditional-expect': 'off',
          'typescript/no-unsafe-type-assertion': 'off',
        },
      },
    ],
    ignorePatterns: [
      'node_modules',
      'archive',
      'build',
      'drizzle',
      '.test',
      '.turbo',
      'dist',
      'dist-wasm',
      'crates',
      'target',
      'spec',
      'lint/**',
      // Playtest lint alignment is tracked separately on feat/playtest-stack-alignment.
      'apps/playtest/**',
      'apps/lllab/solid-env.d.ts',
    ],
  },

  test: {
    clearMocks: true,
    passWithNoTests: true,
    testTimeout: 30_000,
    hideSkippedTests: true,
    mockReset: true,
    env: loadEnv('', process.cwd(), ''),

    coverage: {
      enabled: !isWatch,
      clean: true,
      cleanOnRerun: true,
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'github-actions' : 'html'],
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
    exclude: ['**/.*/**', '**/node_modules/**', '**/*.{config,spec,mock}.*', 'apps/lllab/**'],
  },
});
