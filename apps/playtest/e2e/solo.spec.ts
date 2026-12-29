import { expect, test } from '@playwright/test';

test('launches 1P Solo from Splash, takes legal actions, requests a hint, and deep-links Twin Sightline cleanly', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const notFoundUrls: string[] = [];

  page.on('response', (res) => {
    if (res.status() >= 400)
      notFoundUrls.push(`${String(res.status())} ${new URL(res.url()).pathname}`);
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

  // Request AI hint cleanly (falls back to ismcts32 if no solo R2 model uploaded — zero 404 errors)
  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.getByText(/^Hint:/)).toBeVisible({ timeout: 15_000 });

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

  // When local R2 does not yet host solo-v7b weights, /api/models lists solo.alphazero.active
  // from manifest.toml while GET /api/models/solo.alphazero.active returns 404 and Hint falls back
  // to ismcts32. Allow only that exact 404 so any other error fails loudly.
  const unexpectedErrors = consoleErrors.filter(
    (msg) =>
      !(
        notFoundUrls.length === 1 &&
        notFoundUrls[0] === '404 /api/models/solo.alphazero.active' &&
        msg.includes('404 (Not Found)')
      ),
  );
  expect(
    notFoundUrls.every((u) => u === '404 /api/models/solo.alphazero.active'),
    `Unexpected HTTP errors: ${JSON.stringify(notFoundUrls)}`,
  ).toBe(true);
  expect(unexpectedErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
