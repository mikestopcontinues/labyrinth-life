import { expect, test } from '@playwright/test';
import * as v from 'valibot';
import { expectNoAxeViolations } from './axeHelper';

test('shows only the 4 top solo modes (no variant switcher) and runs Solo + D1 feedback cleanly', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const strictUntrackedWarnings: string[] = [];
  const pageErrors: string[] = [];
  const httpErrors: string[] = [];
  let modelFetchCount = 0;

  page.on('response', (res) => {
    const pathname = new URL(res.url()).pathname;
    if (pathname.startsWith('/api/models')) {
      modelFetchCount += 1;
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

  // 1. Splash -> 1P Solo shows ONLY the 4 confirmed modes, with zero Wave 1 / v7 switcher
  await page.goto('/');
  await page.locator('html[data-hydrated="true"]').waitFor();
  await page.getByRole('button', { name: '1P Solo' }).click();
  await expect(page.getByRole('group', { name: 'Solo rules variant' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Wave 1 Simpler' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'v7 Classic' })).toHaveCount(0);

  const modeGroup = page.getByRole('group', { name: 'Solo game mode' });
  await expect(modeGroup.getByRole('button')).toHaveCount(4);
  await expect(modeGroup.getByRole('button', { name: /Shadow Hunt/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /The Grand Tour/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /Auditor's Spotlight/ })).toBeVisible();
  await expect(modeGroup.getByRole('button', { name: /Twin Sightline/ })).toBeVisible();
  await expectNoAxeViolations(page, 'Splash 1P Solo selector');
  await page.getByRole('button', { name: 'Play Solo' }).click();

  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=shadow-hunt-clean/);
  await expect(page.getByLabel('Solo status')).toContainText('Shadow Hunt');
  await expect(
    page.locator('[data-solo-token="hunter"][data-solo-token-centered="true"]').first(),
  ).toBeVisible();
  await expect(
    page.locator('[data-sightline-beam="gaze-0"][data-sightline-length="2"]'),
  ).toBeVisible();
  expect(await page.locator('[data-danger-hex]').count()).toBeGreaterThanOrEqual(2);
  // Multi-style single top goal row shows all 3 open Shadow Hunt goals directly (no bottom dock goal card)
  const soloGoalPills = page.locator('[data-solo-goal-pill]');
  await expect(soloGoalPills).toHaveCount(3);
  await expect(page.getByRole('button', { name: /^Inspect your Goal:/ })).toHaveCount(0);
  // Canonical Role names appear on goal pills (never raw "power/power" fallback strings)
  const firstGoalTitle = await soloGoalPills.first().getAttribute('title');
  expect(firstGoalTitle).toBeTruthy();
  expect(firstGoalTitle).not.toMatch(/\b[a-z-]+\/[a-z-]+\b/);
  await soloGoalPills.first().click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expectNoAxeViolations(page, 'Solo Shadow Hunt (/play?mode=solo)');

  // Confirmed champion uses ismcts32 directly with zero /api/models fetches
  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.locator('[data-hint-engine="ismcts32"]')).toContainText(/^Hint:/, {
    timeout: 15_000,
  });
  expect(modelFetchCount).toBe(0);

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

  // 2. Title Screen -> Twin Sightline -> persist SoloReplay + D1 feedback
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'Title Screen' }).click();
  await page.locator('html[data-hydrated="true"]').waitFor();
  await page.getByRole('button', { name: '1P Solo' }).click();
  await expect(modeGroup.getByRole('button')).toHaveCount(4);
  await modeGroup.getByRole('button', { name: /Twin Sightline/ }).click();

  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByRole('button', { name: 'Play Solo' }).click();
  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=the-other-you-cross-twin/);
  await expect(page.getByLabel('Solo status').getByText('Twin Sightline')).toBeVisible();
  await expect(page.getByLabel('Solo status').getByText('0/10')).toBeVisible();
  await expect(page.getByLabel('Solo status').getByText(/A 0\/5 · B 0\/5/)).toBeVisible();
  await expect(page.locator('[data-solo-goal-pill]')).toHaveCount(2);
  await expect(page.locator('[data-solo-token="partner"]')).toBeVisible();
  await expectNoAxeViolations(page, 'Solo Twin Sightline (1280px laptop)');

  await page.getByRole('button', { name: 'Hint' }).click();
  await expect(page.locator('[data-hint-engine="ismcts32"]')).toContainText(
    /^Hint: lead with Twin [AB]$/,
    { timeout: 15_000 },
  );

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
  await dialog.getByRole('button', { name: 'Done' }).click();
  await expect(dialog).toBeHidden();

  // 3. Splash -> Auditor's Spotlight -> Advanced Settings (no variant switcher) -> launch
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'Title Screen' }).click();
  await page.locator('html[data-hydrated="true"]').waitFor();
  await page.getByRole('button', { name: '1P Solo' }).click();
  await modeGroup.getByRole('button', { name: /Auditor's Spotlight/ }).click();
  await page.getByRole('link', { name: 'Advanced Settings' }).click();

  await expect(page).toHaveURL(/\/settings\?.*mode=solo.*solo=usurpers-wake-clean/);
  await expect(page.getByRole('group', { name: 'Solo rules variant' })).toHaveCount(0);
  await expect(
    page.getByRole('group', { name: 'Solo game mode' }).getByRole('button', {
      name: /Auditor's Spotlight/,
    }),
  ).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('link', { name: 'Start Solo Match' }).click();
  await expect(page).toHaveURL(/\/play\?.*mode=solo.*solo=usurpers-wake-clean/);
  await expect(page.getByLabel('Solo status').getByText('0/4')).toBeVisible();
  await page.setViewportSize({ width: 375, height: 812 });
  await expect(page.getByLabel('Solo status')).toContainText('28');
  await expect(page.locator('[data-solo-goal-pill]')).toHaveCount(3);
  await expectNoAxeViolations(page, "Solo Auditor's Spotlight (375px mobile)");
  await page.setViewportSize({ width: 1280, height: 800 });

  // Verify 1P Solo How to Play opens the mode-specific Solo guide (never MP v13 rules)
  await page.getByRole('button', { name: 'Game menu' }).click();
  await page.getByRole('menuitem', { name: 'How to Play' }).click();
  const soloHelpDialog = page.getByRole('dialog', { name: "How to Play — Auditor's Spotlight" });
  await expect(soloHelpDialog).toBeVisible();
  await expect(soloHelpDialog.getByText("How to Play — Auditor's Spotlight")).toBeVisible();
  await expect(soloHelpDialog.getByText(/v13 Rules/)).toHaveCount(0);
  await soloHelpDialog.getByRole('button', { name: 'Got it' }).click();
  await expect(soloHelpDialog).toBeHidden();

  expect(httpErrors, `Unexpected HTTP errors: ${JSON.stringify(httpErrors)}`).toEqual([]);
  expect(strictUntrackedWarnings).toEqual([]);
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
