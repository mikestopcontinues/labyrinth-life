import { expect, test } from '@playwright/test';
import * as v from 'valibot';

test('launches v7 Classic neural Solo and Wave 1 Simpler ISMCTS Solo cleanly with zero errors', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const strictUntrackedWarnings: string[] = [];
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
    if (msg.type() === 'warning' && msg.text().includes('STRICT_READ_UNTRACKED')) {
      strictUntrackedWarnings.push(msg.text());
    }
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

  // 2. Same-document navigation: v7 (az loaded in WASM) -> Title Screen -> Wave 1 Twin Sightline
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'Title Screen' }).click();
  await page.getByRole('button', { name: '1P Solo' }).click();
  await page.getByRole('button', { name: 'Wave 1 Simpler' }).click();
  await expect(page.getByRole('button', { name: 'Wave 1 Simpler' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(modeGroup.getByRole('button')).toHaveCount(4);
  await modeGroup.getByRole('button', { name: /Twin Sightline/ }).click();

  trackWave1Models = true;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole('button', { name: 'Play Solo' }).click();
  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=the-other-you-cross-twin/);
  await expect(page.getByLabel('Solo status').getByText('Twin Sightline')).toBeVisible();
  await expect(page.getByLabel('Solo status').getByText('0/10')).toBeVisible();
  await expect(page.locator('[data-solo-token="partner"]')).toBeVisible();

  // Open Solo status popover and verify visible per-twin quota (A 0/5 · B 0/5)
  await page.getByRole('button', { name: 'View solo objectives and status' }).click();
  await expect(page.getByText('A 0/5 · B 0/5')).toBeVisible();
  await page.keyboard.press('Escape');

  // Wave 1 OOD preset uses ismcts32 directly with actionable Twin hint and zero /api/models fetches
  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.locator('[data-hint-engine="ismcts32"]')).toContainText(
    /^Hint: lead with Twin [AB]$/,
    { timeout: 15_000 },
  );
  expect(modelFetchCountDuringWave1).toBe(0);
  trackWave1Models = false;

  // Take a legal lead action, open Rate Match from Game menu, and persist SoloReplay + D1 feedback
  await page.getByRole('button', { name: 'Twin A', exact: true }).click();
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'Rate Match' }).click();

  const dialog = page.getByRole('dialog', { name: 'Rate This Match' });
  await expect(dialog).toBeVisible();
  await dialog.getByRole('button', { name: 'Fun 5 out of 5' }).click();
  await dialog.getByRole('button', { name: 'Tension 4 out of 5' }).click();
  await dialog.getByRole('button', { name: 'Clarity 5 out of 5' }).click();
  await dialog.locator('#playtest-feedback-notes').fill('Crisp Twin Sightline opening.');

  const replayPostPromise = page.waitForResponse(
    (res) => new URL(res.url()).pathname === '/api/replays' && res.request().method() === 'POST',
  );
  const feedbackPutPromise = page.waitForResponse(
    (res) =>
      /^\/api\/replays\/srpl-[0-9a-f]{16}\/feedback$/.test(new URL(res.url()).pathname) &&
      res.request().method() === 'PUT',
  );
  await dialog.getByRole('button', { name: 'Save Feedback' }).click();

  const [replayPostRes, feedbackPutRes] = await Promise.all([
    replayPostPromise,
    feedbackPutPromise,
  ]);
  expect(replayPostRes.status()).toBe(201);
  expect(feedbackPutRes.status()).toBe(200);
  const replayPostBody = v.parse(
    v.object({
      id: v.pipe(v.string(), v.regex(/^srpl-[0-9a-f]{16}$/)),
      actionCount: v.number(),
    }),
    await replayPostRes.json(),
  );
  expect(replayPostBody.actionCount).toBeGreaterThanOrEqual(1);
  await expect(dialog.getByRole('status')).toContainText(
    `Saved feedback with replay ${replayPostBody.id}.`,
  );

  const feedbackGetRes = await page.request.get(`/api/replays/${replayPostBody.id}/feedback`);
  expect(feedbackGetRes.status()).toBe(200);
  const savedFeedback = v.parse(
    v.object({
      replayId: v.literal(replayPostBody.id),
      funRating: v.literal(5),
      tensionRating: v.literal(4),
      clarityRating: v.literal(5),
      notes: v.literal('Crisp Twin Sightline opening.'),
    }),
    await feedbackGetRes.json(),
  );
  expect(savedFeedback.replayId).toBe(replayPostBody.id);

  await dialog.getByRole('button', { name: 'Done' }).click();
  await expect(dialog).toBeHidden();

  // 3. Splash -> Wave 1 Auditor's Spotlight -> Advanced Settings preserves preset -> launch
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'Title Screen' }).click();
  await page.getByRole('button', { name: '1P Solo' }).click();
  await page.getByRole('button', { name: 'Wave 1 Simpler' }).click();
  await modeGroup.getByRole('button', { name: /Auditor's Spotlight/ }).click();
  await page.getByRole('link', { name: 'Advanced Settings' }).click();

  await expect(page).toHaveURL(/\/settings\?.*mode=solo.*solo=usurpers-wake-clean/);
  await expect(page.getByRole('button', { name: 'Wave 1 Simpler' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(
    page.getByRole('group', { name: 'Solo game mode' }).getByRole('button', {
      name: /Auditor's Spotlight/,
    }),
  ).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('link', { name: 'Start Solo Match' }).click();
  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=usurpers-wake-clean/);
  await expect(page.getByLabel('Solo status').getByText('0/4')).toBeVisible();

  expect(httpErrors, `Unexpected HTTP errors: ${JSON.stringify(httpErrors)}`).toEqual([]);
  expect(strictUntrackedWarnings).toEqual([]);
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
