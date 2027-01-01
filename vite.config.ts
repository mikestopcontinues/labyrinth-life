import solid from '@solidjs/vite-plugin';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig, loadEnv } from 'vite-plus';

const coveredAt = 85;
const isWatch = process.argv.join(' ').includes('watch');

export default defineConfig({
  resolve: {
    tsconfigPaths: true,
  },

  staged: {
    '*.{ts,tsx,js,jsx,mjs,cjs,css,json,jsonc,svelte}':
      'vp check --fix --no-error-on-unmatched-pattern',
    'packages/{ui,contract}/**/*.{ts,svelte}': "sh -c 'pnpm svelte:check' --",
    'packages/ui/tsconfig.json': "sh -c 'pnpm svelte:check' --",
    'packages/ui/tsconfig.svelte.json': "sh -c 'pnpm svelte:check' --",
    'apps/playtest/**/*.{ts,svelte}': "sh -c 'pnpm svelte:check' --",
    'apps/playtest/tsconfig.json': "sh -c 'pnpm svelte:check' --",
    'apps/playtest/tsconfig.svelte.json': "sh -c 'pnpm svelte:check' --",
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
      '.test',
      '.vitest',
      'dist',
      'dist-wasm',
      'target',
      'checkpoints',
      'crates/**',
      '!crates/lablife-worker/worker/**',
      'crates/lablife-worker/worker/worker-configuration.d.ts',
      'data/**',
      'docs/**',
      'Cargo.toml',
      'Cargo.lock',
      'pnpm-lock.yaml',
      '.ncurc.json',
      'labyrinth-life.code-workspace',
      'packages/contract/src/generated/**',
    ],
  },

  lint: {
    plugins: ['typescript', 'unicorn', 'oxc', 'import', 'vitest'],
    jsPlugins: [
      './lint/labyrinth-plugin.js',
      './lint/boundaries.js',
      './lint/solid2-plugin.js',
      './lint/svelte5-plugin.js',
    ],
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
      'typescript/switch-exhaustiveness-check': 'error',
      'typescript/no-deprecated': 'error',
      'typescript/require-await': 'error',
      'typescript/return-await': ['error', 'in-try-catch'],
      'import/no-cycle': 'error',
      'no-console': ['error', { allow: ['warn', 'error'] }],
      'unicorn/prefer-node-protocol': 'error',
      'import/no-unassigned-import': [
        'error',
        {
          allow: ['**/*.css', 'server-only', 'client-only'],
        },
      ],
      'lllab/no-client-server-import': 'error',
      'labyrinth/enforce-workspace-dag': 'error',
      'labyrinth/no-hardcoded-paths': 'error',
    },
    overrides: [
      {
        files: [
          'apps/lllab/src/**/*.ts',
          'apps/lllab/src/**/*.tsx',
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
        files: ['**/*.svelte', '**/*.svelte.ts', 'packages/ui/src/svelte/**/*'],
        rules: {
          'solid2/no-module-scope-signal': 'off',
          'solid2/no-removed-v1-api': 'off',
          'solid2/split-create-effect': 'off',
          'solid2/no-undefined-server-arg': 'off',
          'solid2/no-lowercase-jsx-events': 'off',
          'solid2/no-props-destructure': 'off',
          'solid2/no-oncleanup-in-effect-apply': 'off',
        },
      },
      {
        files: [
          'apps/playtest/src/**/*',
          'packages/ui/src/svelte/**/*',
          'apps/lllab/src/**/*.svelte',
          'apps/lllab/src/**/*.svelte.ts',
        ],
        rules: {
          'svelte5/no-svelte4-legacy': 'error',
          'svelte5/no-pushstate-in-effect': 'error',
          'svelte5/no-lucide-barrel-import': 'error',
          'svelte5/no-uncleaned-timer-in-effect': 'error',
          'svelte5/no-derived-before-state-field': 'error',
          'svelte5/no-legacy-app-stores': 'error',
          'svelte5/no-goto-in-effect': 'error',
          'svelte5/no-deprecated-goto-options': 'error',
          'svelte5/no-module-scope-runed-effect': 'error',
          'svelte5/no-named-import-from-svelte': 'error',
          'svelte5/no-object-entries-on-snippet-props': 'error',
          'svelte5/no-rune-shadowing': 'error',
          'svelte5/no-state-effect-guard': 'error',
        },
      },
      {
        files: ['**/*.d.ts'],
        rules: {
          'typescript/consistent-type-imports': [
            'error',
            {
              prefer: 'type-imports',
              disallowTypeAnnotations: false,
            },
          ],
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
          'packages/contract/src/**/*.ts',
          'packages/engine/src/**/*.ts',
          'apps/playtest/src/*.ts',
          'apps/playtest/src/worker/protocol.ts',
          'apps/lllab/src/lib/domain/**/*.ts',
          'crates/lablife-worker/worker/http.ts',
          'crates/lablife-worker/worker/roomAuth.ts',
          'crates/lablife-worker/worker/roomWs.ts',
        ],
        rules: {
          'labyrinth/no-throw-in-pure': 'error',
        },
      },
      {
        files: [
          'packages/engine/src/wasmBrowser.ts',
          'packages/engine/src/wasmNode.ts',
          'packages/engine/src/session.ts',
          '**/*.test.ts',
          '**/*.test.tsx',
          '**/*.mock.ts',
        ],
        rules: {
          'labyrinth/no-throw-in-pure': 'off',
        },
      },
      {
        files: [
          'packages/contract/src/**/*.ts',
          'packages/engine/src/**/*.ts',
          'packages/ui/src/**/*.ts',
          'packages/ui/src/**/*.tsx',
          'apps/lllab/src/lib/domain/**/*.ts',
        ],
        rules: {
          'labyrinth/no-import-time-side-effects': 'error',
        },
      },
      {
        files: ['packages/engine/src/cli.ts', '**/*.test.ts', '**/*.test.tsx', '**/*.mock.ts'],
        rules: {
          'labyrinth/no-import-time-side-effects': 'off',
        },
      },
      {
        files: [
          'packages/engine/src/cli.ts',
          'scripts/**/*.ts',
          '**/*.test.ts',
          '**/*.test.tsx',
          '**/e2e/**/*.ts',
        ],
        rules: {
          'no-console': 'off',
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
      '.test',
      '.vitest',
      'dist',
      'dist-wasm',
      'spec',
      'target',
      'checkpoints',
      'crates/**',
      '!crates/lablife-worker/worker/**',
      'crates/lablife-worker/worker/worker-configuration.d.ts',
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
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'lcov' : 'html'],
      reportsDirectory: '.test/unit',
      exclude: [
        '**/*.{config,test,spec,mock}.*',
        'scripts/**',
        'packages/engine/src/cli.ts',
        'packages/engine/src/wasmBrowser.ts',
        'packages/engine/dist-wasm/**',
        'crates/lablife-worker/pkg/**',
        'packages/contract/src/generated/**',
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

    projects: [
      {
        extends: true,
        test: {
          name: 'unit',
          environment: 'node',
          include: ['**/*.test.{js,mjs,cjs,ts,mts,cts}'],
          exclude: [
            '**/.*/**',
            '**/node_modules/**',
            '**/*.{config,spec,mock}.*',
            'apps/lllab/**',
            'apps/playtest/**',
            'packages/ui/src/svelte/**',
          ],
        },
      },
      {
        plugins: [solid()],
        root: 'packages/ui',
        resolve: {
          tsconfigPaths: true,
          conditions: ['browser', 'development'],
        },
        test: {
          name: 'ui',
          environment: 'jsdom',
          clearMocks: true,
          mockReset: true,
          include: ['src/**/*.test.tsx'],
        },
      },
      {
        plugins: [svelte()],
        root: 'packages/ui',
        resolve: {
          tsconfigPaths: true,
          conditions: ['browser'],
        },
        test: {
          name: 'ui-svelte',
          environment: 'happy-dom',
          clearMocks: true,
          mockReset: true,
          include: ['src/svelte/**/*.test.ts'],
        },
      },
    ],
  },

  run: {
    tasks: {
      'playtest:dev': {
        command: 'vp -C apps/playtest dev',
        cache: false,
      },
      'lllab:dev': {
        command: 'pnpm --filter @lablife/lllab dev',
        cache: false,
      },
    },
  },
});
