import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import * as v from 'valibot';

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

  // 1. Verify Cloudflare Worker (workerd) /api/health and /api/decks endpoints directly
  const healthRes = await page.request.get('/api/health');
  expect(healthRes.status()).toBe(200);
  const health: unknown = await healthRes.json();
  expect(health).toMatchObject({ ok: true, service: 'lablife-worker' });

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

  // Verify the 5 locked MP rule axes (7 wire keys) are absent from both active and collapsed sections
  await Promise.all(
    [
      'Turn order',
      'Non-match points',
      'Dead-end wall penalty',
      'Void penalty',
      'Empty deck rule',
      'Optional power activation',
      'Know-How power',
    ].map((lockedLabel) => expect(page.getByText(lockedLabel, { exact: true })).toHaveCount(0)),
  );

  // Sanctuary replaces lets users switch Know-How <-> Luck <-> Deviance without exposing Know-How power
  const sanctuarySelect = page.getByRole('combobox', { name: 'Sanctuary replaces' });
  await expect(sanctuarySelect).toHaveValue('deviance');
  await sanctuarySelect.selectOption('know-how');
  await expect(sanctuarySelect).toHaveValue('know-how');
  await sanctuarySelect.selectOption('luck');
  await expect(sanctuarySelect).toHaveValue('luck');
  await sanctuarySelect.selectOption('deviance');
  await expect(sanctuarySelect).toHaveValue('deviance');

  // Toggle an enabled variation (Mid-stride play) -> Modified pill + change counter
  await page.getByRole('checkbox', { name: 'Mid-stride play' }).check();
  await expect(page.getByText('1 change from Canonical')).toBeVisible();

  // Launch custom game directly from Settings
  await page.getByRole('button', { name: 'Start Game' }).click();
  await expect(page).toHaveURL(/\/play\?.*ms=on/);
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('enforces online policy on gated shared URLs and runs AlphaZero v12 via R2 /api/models with zero errors', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const modelResponses: { readonly path: string; readonly status: number }[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });
  page.on('response', (res) => {
    const parsed = new URL(res.url());
    if (parsed.pathname.startsWith('/api/models/')) {
      modelResponses.push({ path: parsed.pathname, status: res.status() });
    }
  });

  // 1. Direct navigation to a gated variation URL alerts clearly and recovers via 1-click button
  await page.goto('/play?seed=gated-check&rx=sabotageCooldownTurns:2');
  const alert = page.getByRole('alert');
  await expect(alert).toBeVisible();
  await expect(alert).toContainText('Sabotage cooldown');
  await alert.getByRole('button', { name: 'Use Canonical Rules' }).click();
  await expect(page.getByRole('alert')).toBeHidden();
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  // Deterministic Kit 1 card-face check on static Turn-0 hand (`gated-check` deals a Luck card).
  const gatedSvgTexts = await page.locator('svg text').allTextContents();
  expect(gatedSvgTexts).not.toContain('replace hand');
  expect(gatedSvgTexts).toContain('draw 3, keep 3');

  // 2. Two AlphaZero v12 Novice agents complete setup & Turn 1+ with Kit 1 card-face overrides
  await page.goto('/play?seed=smoke-az-turn&players=2&seats=az-novice,az-novice&speed=fast');
  await page.getByRole('button', { name: 'Toggle history drawer' }).click();
  await expect(page.locator('ol li', { hasText: /^T[2-9]/ }).first()).toBeVisible({
    timeout: 30_000,
  });

  // Scrub to deterministic Step 1 (`smoke-az-turn` deals a Deviance->Sanctuary card) so fast AI turns never race the DOM snapshot.
  await page.getByRole('button', { name: 'First recorded step' }).click();
  const svgTexts = await page.locator('svg text').allTextContents();
  expect(svgTexts).not.toContain('DEVIANCE');
  expect(svgTexts).not.toContain('swap cards');
  expect(svgTexts).not.toContain('replace hand');
  expect(svgTexts).toContain('SANCTUARY');

  // 3. AlphaZero Club (48 Gumbel sims) executes in Web Worker without blocking UI
  await page.goto('/play?seed=smoke-az-club&kit=kit3&players=2&ai=az-club&speed=fast');
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await handButtons.first().click();
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 30_000 });

  expect(
    modelResponses.some(
      (r) => r.path === '/api/models/mp.alphazero.active' && (r.status === 200 || r.status === 304),
    ),
  ).toBe(true);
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
    '/play?seed=wave-ab-smoke&players=2&ai=easy&speed=fast&mk=open-3&ms=on&gr=on&cr=board-or-market',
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

test('loads zero .wasm/model assets on Splash (/) and zero /api/models weights on heuristic easy /play', async ({
  page,
}) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const wasmUrls: string[] = [];
  const modelUrls: string[] = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });
  page.on('request', (req) => {
    const parsed = new URL(req.url());
    // Exclude Vite dev's `?url` JS wrapper (which exports the asset URL string without fetching the .wasm binary)
    if (parsed.pathname.endsWith('.wasm') && !parsed.searchParams.has('url')) {
      wasmUrls.push(parsed.pathname);
    }
    if (parsed.pathname.startsWith('/api/models/') || parsed.pathname.startsWith('/models/')) {
      modelUrls.push(parsed.pathname);
    }
  });

  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Labyrinth Life' })).toBeVisible();
  await expect(page.getByText('Canonical rules')).toBeVisible();
  expect(wasmUrls).toEqual([]);
  expect(modelUrls).toEqual([]);

  // Heuristic-only /play loads WASM for game rules + bot worker, but NEVER fetches /api/models/*
  await page.goto('/play?seed=heuristic-no-model&players=2&ai=easy&speed=fast');
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await handButtons.first().click();
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 20_000 });

  expect(wasmUrls.length).toBeGreaterThan(0);
  expect(modelUrls).toEqual([]);
  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('recovers safely from incoherent shared URLs on canonical fallback and clears alert via Use Canonical Rules', async ({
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

  // 1. Duplicate Sanctuary slot (deviance is already sanctuary in Canonical + knowHowMode:sanctuary)
  await page.goto('/play?seed=incoherent-sanctuary&players=2&ai=easy&rx=knowHowMode:sanctuary');
  const sanctuaryAlert = page.getByRole('alert');
  await expect(sanctuaryAlert).toBeVisible();
  await expect(sanctuaryAlert).toContainText('Ruleset Coherence');
  await sanctuaryAlert.getByRole('button', { name: 'Use Canonical Rules' }).click();
  await expect(page.getByRole('alert')).toBeHidden();
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  // 2. Creativity board-or-market without Open Market
  await page.goto('/play?seed=incoherent-creativity&players=2&ai=easy&cr=board-or-market');
  const creativityAlert = page.getByRole('alert');
  await expect(creativityAlert).toBeVisible();
  await expect(creativityAlert).toContainText('Ruleset Coherence');
  await creativityAlert.getByRole('button', { name: 'Use Canonical Rules' }).click();
  await expect(page.getByRole('alert')).toBeHidden();
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('shows unclipped viewport-centered alert with Retry and Close when HowToPlayModal chunk fails on / and /play, and recovers cleanly on Retry', async ({
  page,
}) => {
  const pageErrors: string[] = [];
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  // Match both built JS chunks (HowToPlayModal-*.js) and Vite dev TSX module requests
  const howToPlayPattern = /HowToPlayModal.*\.(?:[jt]sx?)(?:\?.*)?$/;
  await page.route(howToPlayPattern, (route) => route.abort());

  try {
    // 1. Splash screen (/)
    await page.goto('/');
    await page.getByRole('button', { name: 'How to Play' }).click();
    const splashAlert = page.getByRole('alert');
    await expect(splashAlert).toBeVisible();
    await expect(splashAlert).toBeInViewport();
    await expect(splashAlert).toContainText('Could not load the How to Play guide.');
    await expect(splashAlert.getByRole('button', { name: 'Retry' })).toBeInViewport();
    await expect(splashAlert.getByRole('button', { name: 'Close' })).toBeInViewport();
    await splashAlert.getByRole('button', { name: 'Close' }).click();
    await expect(splashAlert).toBeHidden();

    // 2. Tabletop (/play) with overflow: hidden + full-bleed .boardCanvas
    await page.goto('/play?seed=how-to-play-fail&players=2&ai=easy');
    await expect(page.getByText('Choose your Goal')).toBeVisible();
    await page.getByRole('button', { name: 'Game menu' }).click();
    await page.getByRole('menuitem', { name: 'How to Play' }).click();
    const playAlert = page.getByRole('alert');
    await expect(playAlert).toBeVisible();
    await expect(playAlert).toBeInViewport();
    await expect(playAlert).toContainText('Could not load the How to Play guide.');
    await expect(playAlert.getByRole('button', { name: 'Retry' })).toBeInViewport();
    await expect(playAlert.getByRole('button', { name: 'Close' })).toBeInViewport();
    await playAlert.getByRole('button', { name: 'Close' }).click();
    await expect(playAlert).toBeHidden();

    // 3. Re-open, unroute chunk abort, click Retry, and verify the actual How to Play dialog opens cleanly
    await page.getByRole('button', { name: 'Game menu' }).click();
    await page.getByRole('menuitem', { name: 'How to Play' }).click();
    await expect(playAlert).toBeVisible();
    await page.unroute(howToPlayPattern);
    await playAlert.getByRole('button', { name: 'Retry' }).click();
    await expect(playAlert).toBeHidden();

    const howToPlayDialog = page.getByRole('dialog', { name: 'How to Play' });
    await expect(howToPlayDialog).toBeVisible();
    await expect(howToPlayDialog.getByRole('heading', { name: 'How to Play' })).toBeVisible();
    await howToPlayDialog.getByRole('button', { name: 'Got it' }).click();
    await expect(howToPlayDialog).toBeHidden();
  } finally {
    await page.unroute(howToPlayPattern);
  }

  expect(pageErrors).toEqual([]);
});

test('persists custom player names from /settings through /play and page reload', async ({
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

  await page.goto('/settings');
  await page.getByRole('button', { name: '2P', exact: true }).click();
  await page.getByRole('textbox', { name: 'Player 1 name' }).fill('Captain Ada');
  await page.getByRole('textbox', { name: 'Player 2 name' }).fill('Bot Turing');
  await page.getByRole('combobox', { name: 'Player 2 control' }).selectOption('easy');

  await page.getByRole('button', { name: 'Start Game' }).click();
  await expect(page).toHaveURL(/\/play\?.*names=/);
  const scoreHud = page.locator('[aria-label="Players, scores, and goals"]');
  await expect(scoreHud).toContainText('Captain Ada');
  await expect(scoreHud).toContainText('Bot Turing');

  await page.reload();
  await expect(scoreHud).toContainText('Captain Ada');
  await expect(scoreHud).toContainText('Bot Turing');

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('supports Undo and History drawer Branch From Here with paused AI speed persisted to URL', async ({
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

  await page.goto('/play?seed=undo-branch-e2e&players=2&ai=easy&speed=fast');
  await expect(page.getByText('Choose your Goal')).toBeVisible();

  const handButtons = page.locator('section[aria-label*="Hand"] button').filter({
    has: page.locator('svg'),
  });
  await handButtons.first().click();
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 20_000 });

  // Undo rewinds past AI's goal pick back to human's Choose your Goal
  const undoBtn = page.getByRole('button', { name: 'Undo' });
  await expect(undoBtn).toBeEnabled();
  await undoBtn.click();
  await expect(page.getByText('Choose your Goal')).toBeVisible();
  await expect(undoBtn).toBeDisabled();

  // Replay setup through to Turn 1
  await handButtons.first().click();
  await expect(page.getByText('Place starting card')).toBeVisible({ timeout: 20_000 });
  await page.locator('g[role="button"][aria-label^="Place card at"]').first().click();
  const onBoardToolbar = page.getByRole('toolbar', { name: 'Staged action controls' });
  await onBoardToolbar.getByRole('button', { name: 'Place Card' }).click();

  await expect(page.getByText('Place your explorer')).toBeVisible({ timeout: 20_000 });
  await page.locator('g[role="button"][aria-label^="Tile "]').first().click();
  await onBoardToolbar.getByRole('button', { name: 'Place Explorer' }).click();
  await expect(page.getByText('Your turn')).toBeVisible({ timeout: 20_000 });

  // Open History drawer, scrub to Step 2 (index 1: AI's turn to pick its goal), and Branch From Here
  await page.keyboard.press('h');
  await expect(page.getByRole('heading', { name: 'Turn Log' })).toBeVisible();
  await page.getByRole('button', { name: 'First recorded step' }).click();
  await expect(page.getByText(/Replay · Step 1 \//)).toBeVisible();
  await page.getByRole('button', { name: 'Next step' }).click();
  await expect(page.getByText(/Replay · Step 2 \//)).toBeVisible();

  await page.getByRole('button', { name: 'Branch From Here' }).click();
  // Branching onto an AI turn pauses AI and persists ?speed=paused to the URL!
  await expect(page).toHaveURL(/speed=paused/);
  await expect(page.getByText(/is paused/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Step', exact: true })).toBeVisible();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('saves completed match replay via POST /api/replays (201) and falls back to offline JSON download on 500', async ({
  page,
}) => {
  const pageErrors: string[] = [];
  const consoleErrors: string[] = [];
  let allowSimulatedServerError = false;

  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });
  page.on('console', (msg) => {
    if (msg.type() !== 'error') return;
    if (allowSimulatedServerError && msg.text().includes('500')) return;
    consoleErrors.push(msg.text());
  });

  const seed = 'save-replay-e2e';
  await page.goto(`/play?seed=${seed}&players=2&seats=easy,easy&speed=fast&target=3`);

  const saveReplayBtn = page.getByRole('button', { name: 'Save Replay' });
  await expect(saveReplayBtn).toBeVisible({ timeout: 30_000 });

  // 1. Intercept POST /api/replays with HTTP 500 -> triggers offline JSON download fallback
  await page.route('**/api/replays', (route) => {
    if (route.request().method() === 'POST') {
      return route.fulfill({
        status: 500,
        contentType: 'application/json',
        body: JSON.stringify({ error: 'simulated replay backend outage' }),
      });
    }
    return route.continue();
  });

  try {
    allowSimulatedServerError = true;
    const downloadPromise = page.waitForEvent('download');
    const failedPostPromise = page.waitForResponse(
      (res) =>
        res.url().includes('/api/replays') &&
        res.request().method() === 'POST' &&
        res.status() === 500,
    );
    await saveReplayBtn.click();
    await failedPostPromise;
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toBe(`lablife-replay-${seed}.json`);

    const downloadedPath = await download.path();
    expect(downloadedPath).toBeTruthy();
    const downloadedJson = v.parse(
      v.object({
        seed: v.string(),
        playerCount: v.number(),
        targetPoints: v.number(),
        actions: v.array(v.unknown()),
      }),
      JSON.parse(readFileSync(downloadedPath, 'utf8')),
    );
    expect(downloadedJson.seed).toBe(seed);
    expect(downloadedJson.playerCount).toBe(2);
    expect(downloadedJson.targetPoints).toBe(3);
    expect(downloadedJson.actions.length).toBeGreaterThan(0);

    // Button remains unsaved so the user can still retry server persistence
    await expect(saveReplayBtn).toBeVisible();
  } finally {
    allowSimulatedServerError = false;
    await page.unroute('**/api/replays');
  }

  // 2. Live POST /api/replays succeeds (201) and updates button with canonical replay ID
  const successPostPromise = page.waitForResponse(
    (res) => res.url().includes('/api/replays') && res.request().method() === 'POST',
  );
  await saveReplayBtn.click();
  const successPostRes = await successPostPromise;
  expect(successPostRes.status()).toBe(201);
  const savedMeta = v.parse(
    v.object({ id: v.string(), actionCount: v.number() }),
    await successPostRes.json(),
  );
  expect(savedMeta.id).toMatch(/^rpl-[0-9a-f]{16}$/);
  expect(savedMeta.actionCount).toBeGreaterThan(0);

  await expect(page.getByRole('button', { name: `Saved (${savedMeta.id})` })).toBeVisible();

  // 3. Stored replay is immediately retrievable via GET /api/replays/:id
  const persistedRes = await page.request.get(`/api/replays/${savedMeta.id}`);
  expect(persistedRes.status()).toBe(200);
  const persisted = v.parse(
    v.object({
      id: v.string(),
      replay: v.object({
        seed: v.string(),
        actions: v.array(v.unknown()),
      }),
    }),
    await persistedRes.json(),
  );
  expect(persisted.id).toBe(savedMeta.id);
  expect(persisted.replay.seed).toBe(seed);
  expect(persisted.replay.actions).toHaveLength(savedMeta.actionCount);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
