import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  timeout: 45_000,
  retries: 0,
  use: {
    baseURL: 'http://localhost:4175',
    headless: true,
  },
  webServer: {
    command: 'pnpm exec tsx apps/lllab/e2e/startFixtureServer.ts',
    cwd: '../..',
    url: 'http://localhost:4175/api/manifest',
    reuseExistingServer: false,
    timeout: 45_000,
  },
});
