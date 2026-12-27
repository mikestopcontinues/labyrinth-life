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
      '.vitest',
      'dist',
      'dist-wasm',
      'target',
      'checkpoints',
      'crates/**',
      'data/**',
      'docs/**',
      'Cargo.toml',
      'Cargo.lock',
      'pnpm-lock.yaml',
      '.ncurc.json',
      'labyrinth-life.code-workspace',
      'apps/lllab/solid-env.d.ts',
      'packages/audience/scripts/**',
      'packages/contract/src/generated/**',
    ],
  },

  lint: {
    plugins: ['typescript', 'unicorn', 'oxc', 'import', 'vitest'],
    jsPlugins: ['./lint/labyrinth-plugin.js', './lint/boundaries.js', './lint/solid2-plugin.js'],
    options: {
      typeAware: true,
      typeCheck: true,
    },
    categories: {
      correctness: 'error',
      suspicious: 'error',
      perf: 'error',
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
      'import/no-unassigned-import': [
        'error',
        {
          allow: ['**/*.css', 'server-only', 'client-only'],
        },
      ],
      'lllab/no-sveltekit-alias': 'error',
      'lllab/no-client-server-import': 'error',
    },
    overrides: [
      {
        files: [
          'apps/lllab/src/**/*.ts',
          'apps/lllab/src/**/*.tsx',
          'apps/playtest/src/**/*.ts',
          'apps/playtest/src/**/*.tsx',
          'packages/ui/src/**/*.ts',
          'packages/ui/src/**/*.tsx',
        ],
        rules: {
          'solid2/no-module-scope-signal': 'error',
          'solid2/no-removed-v1-api': 'error',
          'solid2/split-create-effect': 'error',
          'solid2/no-undefined-server-arg': 'error',
          'solid2/no-lowercase-jsx-events': 'error',
          'solid2/no-props-destructure': 'error',
          'solid2/no-oncleanup-in-effect-apply': 'error',
        },
      },
      {
        files: ['**/*.test.ts', '**/*.test.tsx', '**/*.mock.ts'],
        rules: {
          'oxc/approx-constant': 'off',
          'vitest/require-to-throw-message': 'off',
          'vitest/require-mock-type-parameters': 'off',
          'vitest/no-conditional-expect': 'off',
          'typescript/no-unsafe-type-assertion': 'off',
          'solid2/no-module-scope-signal': 'off',
        },
      },
      {
        files: [
          'src/utils/grid.ts',
          'src/utils/weighted.ts',
          'packages/audience/src/axes.ts',
          'packages/audience/src/features.ts',
          'packages/audience/src/model.ts',
          'packages/audience/src/study.ts',
          'packages/audience/src/catalog.ts',
          'packages/audience/src/train.ts',
          'packages/audience/src/index.ts',
          'packages/engine/src/result.ts',
          'packages/engine/src/rulesetCatalog.ts',
          'packages/contract/src/axes.ts',
          'packages/contract/src/cardGeometry.ts',
          'packages/contract/src/theme.ts',
          'apps/playtest/src/search.ts',
          'apps/playtest/src/rulesetCardCopy.ts',
          'apps/playtest/src/shieldVisuals.ts',
          'apps/playtest/src/worker/protocol.ts',
        ],
        rules: {
          'labyrinth/no-throw-in-pure': 'error',
        },
      },
      {
        files: [
          'packages/audience/src/axes.ts',
          'packages/audience/src/features.ts',
          'packages/audience/src/model.ts',
          'packages/audience/src/study.ts',
          'packages/audience/src/catalog.ts',
          'packages/audience/src/train.ts',
          'packages/audience/src/index.ts',
        ],
        rules: {
          'labyrinth/pure-audience-boundary': 'error',
        },
      },
      {
        files: ['src/**/*.ts', 'packages/audience/src/**/*.ts', 'packages/engine/src/**/*.ts'],
        rules: {
          'labyrinth/no-import-time-side-effects': 'error',
        },
      },
      {
        files: [
          'src/commands/*.sh.ts',
          'packages/engine/src/cli.ts',
          '**/*.test.ts',
          '**/*.mock.ts',
        ],
        rules: {
          'labyrinth/no-import-time-side-effects': 'off',
        },
      },
      {
        files: ['apps/playtest/src/worker/**/*.ts'],
        rules: {
          // Dedicated Web Workers use single-argument postMessage(data) with no targetOrigin.
          'unicorn/require-post-message-target-origin': 'off',
        },
      },
    ],
    ignorePatterns: [
      'node_modules',
      'archive',
      'build',
      'drizzle',
      '.test',
      '.vitest',
      'dist',
      'dist-wasm',
      'spec',
      'target',
      'checkpoints',
      'lint/**',
      'apps/lllab/solid-env.d.ts',
      'packages/audience/scripts/**',
      'packages/contract/src/generated/**',
    ],
  },

  test: {
    clearMocks: true,
    passWithNoTests: true,
    testTimeout: 60_000,
    hideSkippedTests: true,
    mockReset: true,
    env: loadEnv('test', process.cwd(), ''),

    coverage: {
      enabled: !isWatch,
      clean: true,
      cleanOnRerun: true,
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'github-actions' : 'html'],
      reportsDirectory: '.test/unit',
      exclude: [
        '**/*.{config,test,spec,mock}.*',
        'src/commands/*.sh.ts',
        'scripts/**',
        'packages/audience/scripts/**',
        'packages/jury/**',
        'packages/engine/src/cli.ts',
        'packages/engine/src/wasmBrowser.ts',
        'packages/engine/dist-wasm/**',
        'packages/contract/src/generated/**',
        'packages/ui/src/**/*.tsx',
        'apps/**',
        'lint/**',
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

  run: {
    tasks: {
      check: {
        command: 'vp check',
      },
      test: {
        command: 'vp test run',
      },
      'playtest:dev': {
        command: 'vp -C apps/playtest dev',
        cache: false,
      },
      'playtest:build': {
        command: 'vp -C apps/playtest build',
      },
      'lllab:dev': {
        command: 'pnpm --filter @lablife/lllab dev',
        cache: false,
      },
      'lllab:build': {
        command: 'pnpm --filter @lablife/lllab build',
      },
    },
  },
});
