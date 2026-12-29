import { expect, test } from '@playwright/test';

test('launches 1P Solo from Splash, takes legal actions, requests a hint, and deep-links Twin Sightline cleanly', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const httpErrors: string[] = [];
  const soloModelStatuses: number[] = [];

  page.on('response', (res) => {
    const pathname = new URL(res.url()).pathname;
    if (pathname === '/api/models/solo.alphazero.active') {
      soloModelStatuses.push(res.status());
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

  // 1. Launch Shadow Hunt from Splash
  await page.goto('/');
  await page.getByRole('button', { name: '1P Solo' }).click();
  await expect(page.getByRole('button', { name: /Shadow Hunt/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Auditor's Spotlight/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Twin Sightline/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /The Grand Tour/ })).toBeVisible();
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

  // Take a legal opening action (Shadow Hunt opens in play-card; handle choose-turn-order too)
  const moveFirst = page.getByRole('button', { name: 'Move First' });
  const playFirst = page.getByRole('button', { name: 'Play Card First' });
  if (await moveFirst.isVisible()) {
    await moveFirst.click();
  } else if (await playFirst.isVisible()) {
    await playFirst.click();
  } else {
    const slot = page.locator('g[role="button"][aria-label^="Place card at"]').first();
    await expect(slot).toBeVisible();
    await slot.click();
    const confirmPlay = page.getByRole('button', { name: 'Play Card', exact: true });
    await expect(confirmPlay).toBeVisible();
    await confirmPlay.click();
  }

  const undoBtn = page.getByRole('button', { name: 'Undo' });
  await expect(undoBtn).toBeEnabled();
  await undoBtn.click();
  await expect(undoBtn).toBeDisabled();

  // 2. Deep-link directly into Twin Sightline and verify partner token renders
  await page.goto('/play?mode=solo&solo=the-other-you&seed=twin-e2e');
  await expect(page.getByLabel('Solo status')).toContainText('Twin Sightline');
  await expect(page.locator('[data-solo-token="partner"]')).toBeVisible();

  // 3. Verify Settings quick-launch Solo picker works cleanly
  await page.goto('/settings');
  await expect(page.getByText('1P Solo Modes')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Start Solo Match' })).toBeVisible();

  expect(httpErrors, `Unexpected HTTP errors: ${JSON.stringify(httpErrors)}`).toEqual([]);
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
