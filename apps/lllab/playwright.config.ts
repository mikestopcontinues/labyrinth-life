import { defineConfig } from '@playwright/test';

const port = Number(process.env.LLLAB_E2E_PORT || 4184);
const baseURL = `http://localhost:${port}`;

export default defineConfig({
  testDir: './e2e',
  timeout: 45_000,
  retries: 0,
  use: {
    baseURL,
    headless: true,
  },
  webServer: {
    command: 'pnpm exec tsx apps/lllab/e2e/startFixtureServer.ts',
    cwd: '../..',
    url: `${baseURL}/api/manifest`,
    reuseExistingServer: false,
    timeout: 90_000,
  },
});
