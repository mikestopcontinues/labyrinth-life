import { defineConfig } from '@playwright/test';

const port = Number(process.env.PLAYTEST_E2E_PORT || 4173);
const baseURL = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: './e2e',
  timeout: 45_000,
  retries: 0,
  use: {
    baseURL,
    headless: true,
  },
  webServer: {
    command: 'pnpm exec tsx apps/playtest/e2e/startWorkerServer.ts',
    cwd: '../..',
    url: `${baseURL}/api/health`,
    reuseExistingServer: !process.env.CI,
    timeout: 90_000,
  },
});
