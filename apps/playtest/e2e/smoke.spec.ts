import { expect, test } from '@playwright/test';

test('loads deck via URL params, places card via snap slot, runs AlphaZero AI turn, and navigates Balance Lab', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  // 1. Verify Hono /api/decks endpoint directly before interacting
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

  // 2. Navigate with shareable URL search params (seed, Kit 1, 2P, AlphaZero Novice, fast AI)
  await page.goto('/?seed=smoke-az-1&kit=v8-kit1-double-crown&players=2&ai=az-novice&speed=fast');

  await expect(page.getByRole('heading', { name: 'Labyrinth Life' })).toBeVisible();
  await expect(page.getByText('Setup 1/3 · Choose Goal', { exact: true })).toBeVisible();
  await expect(page.getByText('Target 24', { exact: true })).toBeVisible();
  await expect(page.getByText('az-novice', { exact: true })).toBeVisible();

  // 3. Human chooses a Goal card from the bottom hand dock
  const handButtons = page.locator('section button').filter({ has: page.locator('svg') });
  await expect(handButtons.first()).toBeVisible();
  await handButtons.first().click();

  // 4. AlphaZero Novice AI automatically picks its goal, returning turn to human for Setup 2/3
  await expect(page.getByText('Setup 2/3 · Place Starting Card')).toBeVisible({ timeout: 20_000 });

  // 5. Click a snapping '+' hex slot and confirm card placement
  const firstSlot = page.locator('g[role="button"][aria-label^="Place card at"]').first();
  await expect(firstSlot).toBeVisible();
  await firstSlot.click();

  const confirmBtn = page.getByRole('button', { name: 'Confirm Placement' });
  await expect(confirmBtn).toBeVisible();
  await confirmBtn.click();

  // 6. AlphaZero Novice AI places its starting card cleanly, advancing to Setup 3/3 (Explorer)
  await expect(page.getByText('Setup 3/3 · Place Explorer')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByText(/Board 2/)).toBeVisible();

  // 7. Human places explorer on first highlighted tile, then AZ Novice places its explorer -> Turn 1
  const firstTile = page.locator('g[role="button"][aria-label^="Tile "]').first();
  await expect(firstTile).toBeVisible();
  await firstTile.click();

  const placeExplorerBtn = page.getByRole('button', { name: 'Place Explorer' });
  await expect(placeExplorerBtn).toBeVisible();
  await placeExplorerBtn.click();

  // 8. Verify AlphaZero Novice finishes setup and game enters Turn 1 cleanly
  await expect(page.getByText(/Turn 1 ·/)).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('ol li').first()).toBeVisible();

  // 8b. Click an idle board card to inspect it up close with active ruleset descriptions
  const inspectBoardCard = page
    .locator('g[role="button"][aria-label^="Inspect board card at"]')
    .first();
  await expect(inspectBoardCard).toBeVisible();
  await inspectBoardCard.click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByText(/Board card at \(/)).toBeVisible();
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('dialog')).toBeHidden();

  // 8c. Scrub turn history back to step 0 and return to live cleanly
  await page.getByRole('button', { name: 'First recorded step' }).click();
  await expect(page.getByText(/Replay Mode:/)).toBeVisible();
  await expect(page.getByText(/Board 0/)).toBeVisible();
  await page.getByRole('button', { name: 'Return to Live' }).click();
  await expect(page.getByText(/Replay Mode:/)).toBeHidden();
  await expect(page.getByText(/Board 2/)).toBeVisible();
  await expect(page.getByText(/Turn 1 ·/)).toBeVisible();

  // 9. Navigate to Balance Lab via real <a href> link, run a 4-game Worker batch, and return
  const labLink = page.getByRole('link', { name: 'Balance Lab' });
  await expect(labLink).toHaveAttribute('href', /\/lab\?/);
  await labLink.click();

  await expect(page).toHaveURL(/\/lab\?/);
  await expect(page.getByRole('heading', { name: 'Headless Balance Lab' })).toBeVisible();

  // Run a fast 4-game batch in the dedicated Web Worker and verify both A & B summaries render
  const gamesInput = page.getByLabel('Games');
  await gamesInput.fill('4');
  await page.getByRole('button', { name: 'Run Batch' }).click();
  await expect(page.getByText(/4\/4 \(\d+ms\)/)).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole('columnheader', { name: 'Win % (B)' })).toBeVisible();

  const closeLabLink = page.getByRole('link', { name: 'Close Balance Lab' });
  await closeLabLink.click();

  await expect(page).toHaveURL(/seed=smoke-az-1/);
  await expect(page.getByText(/Board 2/)).toBeVisible();
  await expect(page.getByText(/Turn 1 ·/)).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('executes full AlphaZero v8 FiLM MCTS gameplay turns via seats URL param with zero errors', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  await page.goto(
    '/?seed=smoke-az-turn&kit=v8-kit1-double-crown&players=2&seats=az-novice,az-novice&speed=fast',
  );

  // Watch two AlphaZero Novice agents complete setup and play through Turn 1 into Turn 2+
  await expect(page.getByText(/Turn [2-9]\b/)).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText(/Board [3-9]/)).toBeVisible();

  // Verify v8 Kit 1 card-face overrides are active right inside rendered Card_N SVGs
  // (Deviance -> SANCTUARY, Luck -> draw 3, keep 3, Command -> other picks forks)
  const svgTexts = await page.locator('svg text').allTextContents();
  expect(svgTexts).not.toContain('DEVIANCE');
  expect(svgTexts).not.toContain('swap cards');
  expect(svgTexts).not.toContain('replace hand');
  const hasKit1Override =
    svgTexts.includes('SANCTUARY') ||
    svgTexts.includes('draw 3, keep 3') ||
    svgTexts.includes('other picks forks');
  expect(hasKit1Override).toBe(true);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('runs AlphaZero Club (48 Gumbel sims) inside Web Worker without blocking UI or errors', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  await page.goto('/?seed=smoke-az-club&kit=v8-kit3-max-bgg-open&players=2&ai=az-club&speed=fast');

  await expect(page.getByText('Setup 1/3 · Choose Goal', { exact: true })).toBeVisible();

  // Verify Kit 3 (Know-How -> SANCTUARY) never renders printed KNOW-HOW on Card_N SVG faces
  const kit3SvgTexts = await page.locator('svg text').allTextContents();
  expect(kit3SvgTexts).not.toContain('KNOW-HOW');

  // Human picks Goal card, triggering AlphaZero Club AI turn off-thread in the Web Worker
  const handButtons = page.locator('section button').filter({ has: page.locator('svg') });
  await handButtons.first().click();

  // AlphaZero Club finishes its goal selection and hands control back for Setup 2/3
  await expect(page.getByText('Setup 2/3 · Place Starting Card')).toBeVisible({ timeout: 30_000 });

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
