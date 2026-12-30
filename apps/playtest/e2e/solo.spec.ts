import { expect, test } from '@playwright/test';

test('launches v7 Classic neural Solo and Wave 1 Simpler ISMCTS Solo cleanly with zero errors', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const httpErrors: string[] = [];
  const soloModelStatuses: number[] = [];
  let modelFetchCountDuringWave1 = 0;
  let trackWave1Models = false;

  page.on('response', (res) => {
    const pathname = new URL(res.url()).pathname;
    if (pathname === '/api/models/solo.alphazero.active') {
      soloModelStatuses.push(res.status());
    }
    if (trackWave1Models && pathname.startsWith('/api/models')) {
      modelFetchCountDuringWave1 += 1;
    }
    if (res.status() >= 400) {
      httpErrors.push(`${String(res.status())} ${pathname}`);
    }
  });
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  // 1. Launch v7 Classic Shadow Hunt from Splash -> verifies only 4 unique cards render
  await page.goto('/');
  await page.getByRole('button', { name: '1P Solo' }).click();
  await expect(page.getByRole('button', { name: 'v7 Classic' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  const modeGroup = page.getByRole('group', { name: 'Solo game mode' });
  await expect(modeGroup.getByRole('button')).toHaveCount(4);
  await expect(modeGroup.getByRole('button', { name: /Shadow Hunt/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /Auditor's Spotlight/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /Twin Sightline/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /The Grand Tour/ })).toBeVisible();
  await page.getByRole('button', { name: 'Play Solo' }).click();

  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=shadow-hunt/);
  await expect(page.getByLabel('Solo status')).toContainText('Shadow Hunt');
  await expect(page.locator('[data-solo-token="hunter"]').first()).toBeVisible();

  // Request AI hint using seeded solo.alphazero.active LLNN weights from local R2
  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.locator('[data-hint-engine="az"]')).toContainText(/^Hint:/, {
    timeout: 15_000,
  });
  expect(
    soloModelStatuses.length > 0 && soloModelStatuses.every((s) => s === 200 || s === 304),
    `Expected /api/models/solo.alphazero.active 200/304, got ${JSON.stringify(soloModelStatuses)}`,
  ).toBe(true);

  // Take a legal opening action and Undo cleanly
  const slot = page.locator('g[role="button"][aria-label^="Place card at"]').first();
  await expect(slot).toBeVisible();
  await slot.click();
  const confirmPlay = page.getByRole('button', { name: 'Play Card', exact: true });
  await expect(confirmPlay).toBeVisible();
  await confirmPlay.click();

  const undoBtn = page.getByRole('button', { name: 'Undo' });
  await expect(undoBtn).toBeEnabled();
  await undoBtn.click();
  await expect(undoBtn).toBeDisabled();

  // 2. Toggle to Wave 1 Simpler on Splash and launch Twin Sightline (Cross-Twin)
  await page.goto('/');
  await page.getByRole('button', { name: '1P Solo' }).click();
  await page.getByRole('button', { name: 'Wave 1 Simpler' }).click();
  await expect(page.getByRole('button', { name: 'Wave 1 Simpler' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(modeGroup.getByRole('button')).toHaveCount(4);
  await modeGroup.getByRole('button', { name: /Twin Sightline/ }).click();

  trackWave1Models = true;
  await page.getByRole('button', { name: 'Play Solo' }).click();
  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=the-other-you-cross-twin/);
  await expect(page.getByLabel('Solo status')).toContainText('Twin Sightline');
  await expect(page.getByLabel('Solo status')).toContainText('0/10');
  await expect(page.locator('[data-solo-token="partner"]')).toBeVisible();

  // Wave 1 OOD preset uses ismcts32 directly and skips /api/models fetches
  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.locator('[data-hint-engine="ismcts32"]')).toContainText(/^Hint:/, {
    timeout: 15_000,
  });
  expect(modelFetchCountDuringWave1).toBe(0);
  trackWave1Models = false;

  // 3. Deep-link Wave 1 Patron Tour (Dual Lens) cleanly
  await page.goto('/play?mode=solo&solo=patron-tour-dual-lens&seed=patron-w1-e2e');
  await expect(page.getByLabel('Solo status')).toContainText('The Grand Tour');
  await expect(page.locator('[data-solo-token="patron"]')).toBeVisible();

  // 4. Verify Settings quick-launch Solo picker shows 2-variant switcher + 4 cards
  await page.goto('/settings');
  await expect(page.getByText('1P Solo Modes')).toBeVisible();
  await expect(page.getByRole('group', { name: 'Solo rules variant' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Solo game mode' }).getByRole('button')).toHaveCount(
    4,
  );
  await expect(page.getByRole('link', { name: 'Start Solo Match' })).toBeVisible();

  expect(httpErrors, `Unexpected HTTP errors: ${JSON.stringify(httpErrors)}`).toEqual([]);
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
