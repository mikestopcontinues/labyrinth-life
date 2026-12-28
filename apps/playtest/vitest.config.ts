import { defineConfig } from 'vitest/config';

const isWatch = process.argv.join(' ').includes('watch');

export default defineConfig({
  test: {
    environment: 'node',
    clearMocks: true,
    mockReset: true,
    include: ['src/**/*.test.ts'],
    coverage: {
      enabled: !isWatch,
      provider: 'v8',
      clean: true,
      cleanOnRerun: true,
      reporter: ['text-summary', process.env.GITHUB_ACTIONS ? 'github-actions' : 'html'],
      reportsDirectory: '.test/unit',
      include: ['src/**/*.ts'],
      exclude: [
        '**/*.{config,test,spec,mock}.*',
        '**/*.d.ts',
        'src/server/index.ts',
        'src/worker/aiWorker.ts',
      ],
      thresholds: {
        statements: 85,
        branches: 80,
        functions: 85,
        lines: 85,
      },
    },
  },
});
