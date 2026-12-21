import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  timeout: 45_000,
  retries: 0,
  use: {
    baseURL: 'http://localhost:4174',
    headless: true,
  },
  webServer: {
    command: 'pnpm --filter @labyrinth-life/lllab dev',
    cwd: '../..',
    url: 'http://localhost:4174/api/manifest',
    reuseExistingServer: !process.env.CI,
    timeout: 30_000,
  },
});
