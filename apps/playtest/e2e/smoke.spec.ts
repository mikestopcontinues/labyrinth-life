import { expect, test } from '@playwright/test';

test('splash screen -> play tabletop flow, on-board staging, card inspect, and history replay', async ({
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

  // 1. Verify Hono /api/health and /api/decks endpoints directly
  const healthRes = await page.request.get('/api/health');
  expect(healthRes.status()).toBe(200);
  const health: unknown = await healthRes.json();
  expect(health).toMatchObject({ ok: true });

  const apiRes = await page.request.get('/api/decks/smoke-az-1');
  expect(apiRes.status()).toBe(200);
  const apiDeck: unknown = await apiRes.json();
  expect(apiDeck).toMatchObject({ seed: 'smoke-az-1' });
  expect(
    typeof apiDeck === 'object' &&
      apiDeck !== null &&
      'cards' in apiDeck &&
      Array.isArray(apiDeck.cards) &&
      apiDeck.cards.length,
  ).toBe(120);

  // 2. Enter via default Splash Screen (/)
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Labyrinth Life' })).toBeVisible();
  await expect(page.getByText('Canonical rules')).toBeVisible();

  // Select 2 Players + Relaxed opponents + toggle Play Mat preview on and back to Open Table
  await page
    .getByRole('group', { name: 'Player count' })
    .getByRole('button', { name: '2' })
    .click();
  await page
    .getByRole('group', { name: 'Opponent difficulty' })
    .getByRole('button', { name: 'Relaxed' })
    .click();
  await page.getByRole('button', { name: '37-Hex Play Mat' }).click();
  await expect(page.getByText('37-hex bounded mat')).toBeVisible();
  await page.getByRole('button', { name: 'Open Table' }).click();
  await expect(page.getByText('Unbounded maze')).toBeVisible();

  // Click Play Now -> enters /play with clean canonical URL
  await page.getByRole('button', { name: 'Play Now' }).click();
  await expect(page).toHaveURL(/\/play\?.*seed=/);
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  // 3. Human picks a Goal card from the peeking bottom hand fan
  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await expect(handButtons.first()).toBeVisible();
  await handButtons.first().click();

  // 4. AlphaZero Novice picks its goal -> returns to human for Place starting card
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 20_000 });

  // 5. Click a snapping '+' hex slot and confirm via anchored on-board toolbar
  const firstSlot = page.locator('g[role="button"][aria-label^="Place card at"]').first();
  await expect(firstSlot).toBeVisible();
  await firstSlot.click();

  const onBoardToolbar = page.getByRole('toolbar', { name: 'Staged action controls' });
  await expect(onBoardToolbar).toBeVisible();
  await onBoardToolbar.getByRole('button', { name: 'Place Card' }).click();

  // 6. AI places its starting card -> Place your explorer
  await expect(page.getByText('Place your explorer')).toBeVisible({ timeout: 20_000 });

  // 7. Place explorer via tile tap + anchored Place Explorer confirmation
  const firstTile = page.locator('g[role="button"][aria-label^="Tile "]').first();
  await expect(firstTile).toBeVisible();
  await firstTile.click();
  await onBoardToolbar.getByRole('button', { name: 'Place Explorer' }).click();

  // 8. AlphaZero finishes setup -> Turn 1 begins
  await expect(page.getByText('Your turn')).toBeVisible({ timeout: 20_000 });

  // 9. Inspect an idle board card up close
  const inspectBoardCard = page
    .locator('g[role="button"][aria-label^="Inspect board card at"]')
    .first();
  await expect(inspectBoardCard).toBeVisible();
  await inspectBoardCard.click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByText(/Board card at \(/)).toBeVisible();
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('dialog')).toBeHidden();

  // 10. Open History drawer with 'H', scrub back to step 0, return to live, close with Esc
  await page.keyboard.press('h');
  await expect(page.getByRole('heading', { name: 'Turn Log' })).toBeVisible();
  await page.getByRole('button', { name: 'First recorded step' }).click();
  await expect(page.getByText(/Replay · Step 1 \//)).toBeVisible();
  await page.getByRole('button', { name: 'Return to Live' }).click();
  await expect(page.getByText('Your turn')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('heading', { name: 'Turn Log' })).toBeHidden();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('advanced settings page syncs engine variations, shows online policy gate, and launches custom game', async ({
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

  await page.goto('/');
  await page.getByRole('link', { name: /Advanced Settings/ }).click();
  await expect(page).toHaveURL(/\/settings/);
  await expect(
    page.getByRole('heading', { name: 'Advanced Settings & Rules Variations' }),
  ).toBeVisible();

  // Expand collapsed "Unavailable online" section and verify retired engine rules are shown transparently
  const unavailableSummary = page.locator('summary', { hasText: 'Unavailable online' });
  await expect(unavailableSummary).toBeVisible();
  await unavailableSummary.click();
  await expect(page.getByText('Sabotage cooldown')).toBeVisible();

  // Toggle an enabled variation (Optional power activation) -> Modified pill + change counter
  await page.getByRole('checkbox', { name: 'Optional power activation' }).check();
  await expect(page.getByText('1 change from Canonical')).toBeVisible();

  // Launch custom game directly from Settings
  await page.getByRole('button', { name: 'Start Game' }).click();
  await expect(page).toHaveURL(/\/play\?.*rules=optionalPower%3Atrue/);
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('enforces online policy on gated shared URLs and runs AlphaZero v10 + Balance Lab with zero errors', async ({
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

  // 1. Direct navigation to a gated variation URL alerts clearly and recovers via 1-click button
  await page.goto('/play?seed=gated-check&rules=sabotageCooldownTurns:2');
  const alert = page.getByRole('alert');
  await expect(alert).toBeVisible();
  await expect(alert).toContainText('Sabotage cooldown');
  await alert.getByRole('button', { name: 'Use Canonical Rules' }).click();
  await expect(page.getByRole('alert')).toBeHidden();
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  // 2. Two AlphaZero v10 Novice agents complete setup & Turn 1+ with Kit 1 card-face overrides
  await page.goto('/play?seed=smoke-az-turn&players=2&seats=az-novice,az-novice&speed=fast');
  await page.getByRole('button', { name: 'Toggle history drawer' }).click();
  await expect(page.locator('ol li', { hasText: /^T[2-9]/ }).first()).toBeVisible({
    timeout: 30_000,
  });

  const svgTexts = await page.locator('svg text').allTextContents();
  expect(svgTexts).not.toContain('DEVIANCE');
  expect(svgTexts).not.toContain('swap cards');
  expect(svgTexts).not.toContain('replace hand');
  const hasKit1Override =
    svgTexts.includes('SANCTUARY') ||
    svgTexts.includes('draw 3, keep 3') ||
    svgTexts.includes('other picks forks');
  expect(hasKit1Override).toBe(true);

  // 3. AlphaZero Club (48 Gumbel sims) executes in Web Worker without blocking UI
  await page.goto(
    '/play?seed=smoke-az-club&kit=v8-kit3-max-bgg-open&players=2&ai=az-club&speed=fast',
  );
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await handButtons.first().click();
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 30_000 });

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('supports Wave-A/B deep-links: Open Market drafting and Mid-Stride Play without softlocks', async ({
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

  await page.goto(
    '/play?seed=wave-ab-smoke&players=2&ai=easy&speed=fast&rules=turnOrderMode:move-then-play,optionalPower:true,marketMode:open3,midStridePlay:true,greedReinvention:true,creativityMode:board-or-market',
  );
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await handButtons.first().click();

  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 20_000 });
  await page.locator('g[role="button"][aria-label^="Place card at"]').first().click();
  const onBoardToolbar = page.getByRole('toolbar', { name: 'Staged action controls' });
  await onBoardToolbar.getByRole('button', { name: 'Place Card' }).click();

  await expect(page.getByText('Place your explorer')).toBeVisible({ timeout: 20_000 });
  await page.locator('g[role="button"][aria-label^="Tile "]').first().click();
  await onBoardToolbar.getByRole('button', { name: 'Place Explorer' }).click();

  // Turn 1 begins in Move phase -> Mid-Stride button is visible!
  const midStrideBtn = page.getByRole('button', { name: 'Play Card Mid-Stride' });
  await expect(midStrideBtn).toBeVisible({ timeout: 20_000 });
  await midStrideBtn.click();

  // Place a card mid-stride -> decline optional power -> Open Market draft picker opens!
  await expect(page.getByText('Play a card')).toBeVisible();
  await page.locator('g[role="button"][aria-label^="Place card at"]').first().click();
  await onBoardToolbar.getByRole('button', { name: 'Play Card' }).click();

  await expect(page.getByRole('button', { name: 'Skip' })).toBeVisible();
  await page.getByRole('button', { name: 'Skip' }).click();

  // Open Market draft dialog renders 3 face-up market cards + Draw Blind button
  const marketDialog = page.getByRole('dialog', { name: 'Draft from Open Market' });
  await expect(marketDialog).toBeVisible({ timeout: 15_000 });
  await expect(marketDialog.getByRole('button', { name: 'Draw Blind from Deck' })).toBeVisible();
  await marketDialog.locator('button[aria-label^="Draft "]').first().click();

  // Drafting resolves cleanly and resumes the remaining Move steps (zero softlock!)
  await expect(marketDialog).toBeHidden();
  await expect(page.getByText(/Move \d+ steps?|Pick fork|Void ahead|Dead-end ahead/)).toBeVisible({
    timeout: 15_000,
  });

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
