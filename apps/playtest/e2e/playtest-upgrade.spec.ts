import { expect, test } from '@playwright/test';
import * as v from 'valibot';
import { expectNoAxeViolations } from './axeHelper';

test('opens Active Rules diff drawer from compact URL tweaks and persists post-game feedback to D1', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  // 1. Open Playtest with 2 non-canonical tweaks from URL
  const seed = 'feedback-drawer-e2e';
  await page.goto(
    `/play?seed=${seed}&players=2&seats=easy,easy&speed=fast&target=3&bd=pm18&st=local-teleport`,
  );

  // 2. Toggle Active Rules diff drawer and verify exact tweaks appear
  const rulesChip = page.getByRole('button', { name: /toggle active rules drawer/i });
  await expect(rulesChip).toBeVisible();
  await expect(rulesChip).toContainText('2 tweaks');
  await rulesChip.click();

  const rulesDrawer = page.getByRole('complementary', { name: 'Active ruleset and diffs' });
  await expect(rulesDrawer).toBeVisible();
  await expect(rulesDrawer).toContainText('Changes vs Canonical');
  await expect(rulesDrawer).toContainText(seed);
  await expect(rulesDrawer).toContainText('Playmat (18 Loops)');
  await expect(rulesDrawer).toContainText('Local Teleport');
  await expectNoAxeViolations(page, 'Active Rules Drawer');
  await page.keyboard.press('Escape');
  await expect(rulesDrawer).toBeHidden();

  // 3. Wait for fast AI match to finish -> Rate Match flow persists replay + D1 feedback
  const rateBtn = page.getByRole('button', { name: 'Rate Match' });
  await expect(rateBtn).toBeVisible({ timeout: 30_000 });
  await rateBtn.click();

  const dialog = page.getByRole('dialog', { name: 'Rate This Match' });
  await expect(dialog).toBeVisible();
  await expectNoAxeViolations(page, 'Rate Match Dialog');
  await dialog.getByRole('button', { name: 'Fun 5 out of 5' }).click();
  await dialog.getByRole('button', { name: 'Tension 4 out of 5' }).click();
  await dialog.getByRole('button', { name: 'Clarity 5 out of 5' }).click();
  await dialog.locator('#playtest-feedback-notes').fill('Crisp Open Market endings.');

  const fbPutPromise = page.waitForResponse(
    (res) =>
      res.url().includes('/feedback') && res.request().method() === 'PUT' && res.status() === 200,
  );
  await dialog.getByRole('button', { name: 'Save Feedback' }).click();
  const fbRes = await fbPutPromise;
  expect(fbRes.status()).toBe(200);
  const urlMatch = /\/api\/replays\/(rpl-[0-9a-f]{16})\/feedback$/.exec(fbRes.url());
  expect(urlMatch?.[1]).toBeTruthy();
  const replayId = urlMatch![1];
  await expect(dialog.getByRole('status')).toContainText(`Saved feedback with replay ${replayId}`);

  // Confirm GET /api/replays/:id/feedback round-trips cleanly from D1
  const getRes = await page.request.get(`/api/replays/${replayId}/feedback`);
  expect(getRes.status()).toBe(200);
  const fetched = v.parse(
    v.object({
      replayId: v.string(),
      funRating: v.number(),
      tensionRating: v.number(),
      clarityRating: v.number(),
      notes: v.string(),
    }),
    await getRes.json(),
  );
  expect(fetched).toMatchObject({
    replayId,
    funRating: 5,
    tensionRating: 4,
    clarityRating: 5,
    notes: 'Crisp Open Market endings.',
  });

  await dialog.getByRole('button', { name: 'Done' }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole('button', { name: `Saved (${replayId})` })).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('renders cleanly across phone (390x844) and tablet (768x1024) touch viewports with accessible Fit control', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  // Phone viewport (390x844)
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Labyrinth Life' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play Now' })).toBeInViewport();
  await expectNoAxeViolations(page, 'Splash phone (390x844)');
  const splashOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1,
  );
  expect(splashOverflow).toBe(false);

  await page.getByRole('button', { name: 'Play Now' }).click();
  await expect(page).toHaveURL(/\/play\?.*seed=/);
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Fit' })).toBeVisible();

  // Open Active Rules drawer as a mobile bottom sheet
  await page.getByRole('button', { name: /toggle active rules drawer/i }).click();
  const rulesDrawer = page.getByRole('complementary', { name: 'Active ruleset and diffs' });
  await expect(rulesDrawer).toBeVisible();
  await expect(rulesDrawer).toBeInViewport();
  await page.keyboard.press('Escape');

  // Tablet viewport (768x1024) Settings reflow check
  await page.setViewportSize({ width: 768, height: 1024 });
  await page.goto('/settings');
  await expect(page.getByRole('heading', { name: 'Advanced Settings & v13 Rules' })).toBeVisible();
  const settingsOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1,
  );
  expect(settingsOverflow).toBe(false);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
