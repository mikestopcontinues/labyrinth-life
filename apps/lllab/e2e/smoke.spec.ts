import { expect, test, type Page } from '@playwright/test';

function trackErrors(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });
  return { consoleErrors, pageErrors };
}

test('Frontier (/), Tuner (/tuner), and /api/manifest hydrate cleanly with tree-shaken ECharts and on-demand ConfigDetail', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);

  // 1. /api/manifest endpoint
  const manifestRes = await page.request.get('/api/manifest');
  expect(manifestRes.status()).toBe(200);
  const manifest: unknown = await manifestRes.json();
  expect(
    typeof manifest === 'object' &&
      manifest !== null &&
      'datasets' in manifest &&
      Array.isArray(manifest.datasets) &&
      manifest.datasets.length,
  ).toBeGreaterThan(0);
  expect(
    typeof manifest === 'object' &&
      manifest !== null &&
      'screens' in manifest &&
      typeof manifest.screens === 'object' &&
      manifest.screens !== null &&
      'roles' in manifest.screens &&
      'frontier' in manifest.screens,
  ).toBe(true);

  // 2. Frontier Command Deck (/) — tree-shaken ECharts scatter + preloaded ConfigDossier
  await page.goto('/');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByText('Player Count Breakdown (2P–6P)')).toBeVisible();
  await expect(page.getByText('Rating by Player Group')).toBeVisible();
  const dossier = page.locator('aside[aria-label="Selected ruleset details"]');
  await expect(dossier.getByText('Recalibrated BGG')).toBeVisible();
  await expect(dossier.getByText('CQR 90% · P(≥7.50)')).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Recal. BGG' })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'P(≥7.5)' })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Unadj' })).toHaveCount(0);
  await expect(page.getByRole('columnheader', { name: 'CQR 80%' })).toHaveCount(0);
  await expect(page.getByRole('columnheader', { name: 'Dodges' })).toHaveCount(0);
  await expect(page.getByRole('columnheader', { name: 'Stakes' })).toHaveCount(0);

  const frontierCanvas = page.locator('canvas').first();
  await expect(frontierCanvas).toBeVisible({ timeout: 15_000 });
  const canvasBox = await frontierCanvas.boundingBox();
  expect(canvasBox?.width ?? 0).toBeGreaterThan(200);
  expect(canvasBox?.height ?? 0).toBeGreaterThan(150);

  // Verify Board filter dropdown lists all 4 boards + All boards
  const boardOptions = await page.locator('#frontier-board-filter option').allTextContents();
  expect(boardOptions).toEqual([
    'Open table',
    'Play Mat · 18 loops',
    'Play Mat · 9 loops',
    'Play Mat · 0 loops',
    'All boards',
  ]);

  // Switching AI mode to 2–6P (eb5) and audience lens to cqrBgg syncs to URL search params
  await page.getByRole('button', { name: '2–6P', exact: true }).click();
  await expect(page).toHaveURL(/ai=eb5/);
  await page.locator('#frontier-audience-lens').selectOption('cqrBgg');
  await expect(page).toHaveURL(/lens=cqrBgg/);

  // 3. Tuner (/tuner?ai=eb5) — URL param hydration + DialLadder + interactive controls + epoch switch
  await page.goto('/tuner?ai=eb5');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByText('Player Count Breakdown (2P–6P)')).toBeVisible();
  const tunerDossier = page.locator('aside[aria-label="Selected ruleset details"]');
  await expect(tunerDossier.getByText('Recalibrated BGG')).toBeVisible();
  await expect(tunerDossier.getByText('CQR 90% · P(≥7.50)')).toBeVisible();
  await page.getByRole('button', { name: 'Δ CQR BGG', exact: true }).click();
  await expect(page).toHaveURL(/delta=cqrBgg/);
  await expect(page.getByRole('button', { name: 'Δ CQR', exact: true })).toBeVisible();

  const tunerCanvas = page.locator('canvas').first();
  await expect(tunerCanvas).toBeVisible();

  // Verify RulesetSentence popovers keep all canonical options visible (even untested/low-confidence ones)
  await page
    .locator('section[aria-label="Active ruleset controls"] button', { hasText: 'Board' })
    .click();
  await expect(page.locator('.ll-popover')).toContainText('Play Mat · 18 loops');
  await expect(page.locator('.ll-popover')).toContainText('Play Mat · 0 loops');
  await page.keyboard.press('Escape');

  await page
    .locator('section[aria-label="Active ruleset controls"] button', { hasText: 'Turn' })
    .click();
  await expect(page.locator('.ll-popover')).toContainText('Move first');
  await expect(page.locator('.ll-popover')).toContainText('Play · Move · Power');
  await page.keyboard.press('Escape');

  // Verify interactive Tuner controls work (regression guard against undefined RPC arg halt)
  await page.getByRole('button', { name: 'Pin as baseline' }).click();
  await expect(page).toHaveURL(/base=/);

  // Click a 1-edit neighbor row in the neighborhood table to trigger on-demand detail fetch
  const neighborRow = page.locator('table.ledger tbody tr').first();
  await expect(neighborRow).toBeVisible();
  await neighborRow.click();
  await expect(page.getByText('Player Count Breakdown (2P–6P)')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Back', exact: true })).toBeEnabled();

  // 4. Loops (/loops)
  await page.goto('/loops');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

  // 5. Sweep Designer (/sweep) — live permutations counter, target range controls, toggle, reset (no disk mutation)
  await page.goto('/sweep');
  await expect(page.getByRole('heading', { name: 'Sweep Designer' })).toBeVisible();
  await expect(page.locator('#sweep-target-min')).toBeVisible();
  await expect(page.locator('#sweep-target-max')).toBeVisible();
  const saveBtn = page.getByRole('button', { name: 'Save & Apply to GPU' });
  await expect(saveBtn).toBeDisabled();
  const moveFirstTile = page.getByRole('checkbox', { name: /Move first/ });
  await moveFirstTile.click();
  await expect(saveBtn).toBeEnabled();
  await page.getByRole('button', { name: 'Reset' }).click();
  await expect(saveBtn).toBeDisabled();

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('Sims (/sims), Roles (/sims/roles?filter=bottom15), and Icons (/sims/icons) render @labyrinth-life/ui CardSvg and preserve localStorage', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);

  // 1. Sims (/sims?tab=roles) — URL tab hydration + plain <a href> role links
  await page.goto('/sims?tab=roles');
  const firstRoleLink = page.locator('a[href*="/sims/roles?focus="]').first();
  await expect(firstRoleLink).toBeVisible();

  // Verify ECharts bar chart renders on the cohorts tab too
  await page.goto('/sims?tab=cohorts');
  await expect(page.locator('canvas').first()).toBeVisible();

  // 2. Roles (/sims/roles?filter=bottom15) — 15 CardSvg cards + Deck Score pill + localStorage persistence
  await page.goto('/sims/roles?filter=bottom15');
  const roleCards = page.locator('svg[viewBox="-106 -94 212 188"]');
  await expect(roleCards).toHaveCount(15);
  await expect(page.getByText(/Deck Score/)).toBeVisible();

  // Verify merged ontology category dropdown filter (?ontology=mythic_creature_or_oddity)
  await page.goto('/sims/roles?ontology=mythic_creature_or_oddity');
  await expect(page.getByText('Oddity', { exact: true }).first()).toBeVisible();
  expect(await roleCards.count()).toBeGreaterThanOrEqual(10);
  await expect(page.locator('#role-filter-ontology')).toHaveValue('mythic_creature_or_oddity');

  // Verify editing a role option keeps card order & position frozen until filters change
  const beforeIds = await page.locator('article header .mono').allTextContents();
  const firstAltOption = page
    .locator('article')
    .first()
    .locator('button')
    .filter({ hasText: /^#2/ })
    .first();
  if ((await firstAltOption.count()) > 0) {
    await firstAltOption.click();
    await page.waitForTimeout(150);
    const afterIds = await page.locator('article header .mono').allTextContents();
    expect(afterIds).toEqual(beforeIds);
  }

  // Verify plain-English Deck Health view renders with zero horizontal overflow
  await page.goto('/sims/roles?view=gradient');
  await expect(page.getByText('#01 · Deck Variety Mix Across 5 Dimensions')).toBeVisible();
  await expect(page.getByText('#02 · Weakest 15 Cards to Upgrade Next')).toBeVisible();
  const hasHorizontalOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth + 2,
  );
  expect(hasHorizontalOverflow).toBe(false);

  // Return to Bottom 15 for scroll/DOM stability, token, and localStorage persistence checks
  await page.goto('/sims/roles?filter=bottom15');
  await expect(roleCards).toHaveCount(15);

  // Verify manual liveSync refresh preserves mounted card DOM nodes & scroll position
  const stability = await page.evaluate(async () => {
    const articles = [...document.querySelectorAll('article')];
    const target = articles[5];
    if (!target) return { connected: false, drift: 9999 };
    target.scrollIntoView({ block: 'center' });
    await new Promise((r) => setTimeout(r, 80));
    const before = window.scrollY;
    const refreshBtn = document.querySelector<HTMLButtonElement>(
      'button[title="Check for fresh data updates"]',
    );
    refreshBtn?.click();
    await new Promise((r) => setTimeout(r, 700));
    return { connected: target.isConnected, drift: Math.abs(window.scrollY - before) };
  });
  expect(stability.connected).toBe(true);
  expect(stability.drift).toBeLessThan(10);

  const tokens = await page.evaluate(() => {
    const cs = getComputedStyle(document.documentElement);
    return {
      gray100: cs.getPropertyValue('--gray-100').trim(),
      powStealth: cs.getPropertyValue('--pow-stealth').trim(),
      seat1: cs.getPropertyValue('--seat-1').trim(),
    };
  });
  expect(tokens.gray100).toContain('oklch');
  expect(tokens.powStealth).toContain('oklch');
  expect(tokens.seat1).toBe('#e05347');

  // Toggle sort to Strongest and verify it persists in localStorage across reload
  const sortSelect = page.locator('select[aria-label="Sort roles"]');
  await expect(sortSelect).toBeVisible();
  await sortSelect.selectOption('strongest');
  await expect(page).toHaveURL(/sort=strongest/);

  await page.reload();
  await expect(sortSelect).toHaveValue('strongest');
  await expect(roleCards).toHaveCount(15);

  // 3. Icons (/sims/icons?power=stealth) — 8 spread CardSvg cards + CornerPentagon candidates
  await page.goto('/sims/icons?power=stealth');
  await expect(page.locator('svg[viewBox="-106 -94 212 188"]')).toHaveCount(8);
  const pentagonCount = await page.locator('svg[viewBox="-42 -42 84 48"]').count();
  expect(pentagonCount).toBeGreaterThan(20);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('Client-side sidebar navigation traverses every route cleanly (including plain /sims/icons) without duplicate fetches or reactivity halts', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);
  const rpcCalls: string[] = [];

  page.on('request', (req) => {
    const url = req.url();
    if (url.includes('/_server/data/')) {
      const m = /\/_server\/data\/([^/?-]+)/.exec(url);
      if (m?.[1]) rpcCalls.push(m[1]);
    }
  });

  await page.goto('/');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();

  const visitHop = async (href: string, expectHeading?: RegExp) => {
    const beforeCalls = rpcCalls.length;
    const link = page.locator(`aside a[href="${href}"]`).first();
    await expect(link).toBeVisible();
    await link.click();
    await expect(page).toHaveURL(
      new RegExp(`^http://localhost:\\d+${href.replaceAll('/', '\\/')}(?:\\?|$)`),
      { timeout: 8_000 },
    );
    if (expectHeading) {
      await expect(page.getByRole('heading', { level: 1, name: expectHeading })).toBeVisible({
        timeout: 8_000,
      });
    } else {
      await expect(page.locator('main h1').first()).toBeVisible({ timeout: 8_000 });
    }
    const hopCalls = rpcCalls.slice(beforeCalls);
    // Regression guard: preload and route render must share identical query keys (no double-fetch)
    for (const fnName of ['fetchTunerData', 'fetchFrontierData', 'fetchRoleStudioData']) {
      const count = hopCalls.filter((c) => c === fnName).length;
      expect(count, `expected at most 1 ${fnName} call navigating to ${href}`).toBeLessThanOrEqual(
        1,
      );
    }
  };

  await visitHop('/tuner');
  await visitHop('/loops', /Research Progress/i);
  await visitHop('/sweep', /Sweep Designer/i);
  await visitHop('/sims');
  await visitHop('/sims/roles', /Role Explorer/i);
  await visitHop('/sims/icons');
  await visitHop('/explore');
  await visitHop('/');
  await visitHop('/tuner');

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('Human Role Rater (/sims/roles/rate) supports blind CardSvg rating, keyboard 1-5/Backspace/Skip, and Insights & Roster without writing disk under webdriver', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);

  await page.goto('/sims/roles');
  const rateLink = page.getByRole('link', { name: 'Rate Roles (1–5)' });
  await expect(rateLink).toBeVisible();
  await rateLink.click();

  await expect(page).toHaveURL(/\/sims\/roles\/rate/);
  await expect(page.getByRole('heading', { level: 1, name: 'Human Role Rater' })).toBeVisible();
  await expect(page.locator('svg[viewBox="-106 -94 212 188"]')).toHaveCount(1);
  await expect(page.getByText('Card 1 of 120')).toBeVisible();

  // Attempting to rate before naming prompts for rater name
  await page.keyboard.press('4');
  await expect(page.getByText('Enter your name first, then press 1–5.')).toBeVisible();

  // Enter name and press Enter to blur input & focus stage
  const nameInput = page.locator('#human-rater-name');
  await nameInput.fill('E2E Tester');
  await nameInput.press('Enter');
  await expect(page).toHaveURL(/rater=E2E\+Tester|rater=E2E%20Tester/);

  // Press 4 -> advances immediately to Card 2 of 120
  await page.keyboard.press('4');
  await expect(page.getByText('Card 2 of 120')).toBeVisible();

  // Backspace steps back to Card 1 of 120 with "Really like" (4) highlighted, then revise to 5
  await page.keyboard.press('Backspace');
  await expect(page.getByText('Card 1 of 120')).toBeVisible();
  await expect(page.getByRole('button', { name: /Really like/ })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await page.keyboard.press('5');
  await expect(page.getByText('Card 2 of 120')).toBeVisible();

  // ArrowRight skips to Card 3 of 120 without rating
  await page.keyboard.press('ArrowRight');
  await expect(page.getByText('Card 3 of 120')).toBeVisible();

  // Switch to Insights & Roster tab and confirm optimistic rater row appears
  await page.getByRole('tab', { name: /Insights & Roster/ }).click();
  await expect(page).toHaveURL(/tab=insights/);
  await expect(page.getByText("Who's Been Asked (Roster)")).toBeVisible();
  await expect(page.locator('table.ledger').first()).toContainText('E2E Tester');

  // Back link returns cleanly to /sims/roles
  await page.getByRole('link', { name: 'Back to Role Explorer' }).click();
  await expect(page).toHaveURL(/\/sims\/roles(?:\?|$)/);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

function isJsonRecord(val: unknown): val is Record<string, unknown> {
  return typeof val === 'object' && val !== null && !Array.isArray(val);
}

test('Test on GPU buttons queue single and batch v10 targets with live feedback on unmeasured configs', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);
  const sentSinglePayloads: Record<string, unknown>[] = [];
  const sentBatchPayloads: Record<string, unknown>[][] = [];
  const mockQueuedRequests: Record<string, unknown>[] = [];
  const solidJsonHeaders = { 'X-Server-Function-Format': '8' };

  await page.route('**/_server/**', async (route) => {
    const url = route.request().url();
    if (url.includes('fetchPriorityRequests-')) {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        headers: solidJsonHeaders,
        body: JSON.stringify(mockQueuedRequests),
      });
      return;
    }
    if (url.includes('submitPriorityTargetRequests-')) {
      const parsed: unknown = JSON.parse(route.request().postData() ?? '[]');
      const rawItems = Array.isArray(parsed) && Array.isArray(parsed[0]) ? parsed[0] : [];
      const items = rawItems.filter(isJsonRecord);
      sentBatchPayloads.push(items);
      const requests = items.map((item, idx) => ({
        id: `e2e-batch-${idx}`,
        axes: item['axes'],
        players: item['players'],
        target: item['target'],
        minGames: item['minGames'] ?? 16,
        requestedAt: new Date().toISOString(),
      }));
      mockQueuedRequests.push(...requests);
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        headers: solidJsonHeaders,
        body: JSON.stringify({
          requests,
          addedCount: requests.length,
          deduplicatedCount: 0,
          pendingCount: mockQueuedRequests.length,
        }),
      });
      return;
    }
    if (url.includes('submitPriorityTargetRequest-')) {
      const parsed: unknown = JSON.parse(route.request().postData() ?? '[]');
      const first: unknown = Array.isArray(parsed) ? parsed[0] : null;
      const item = isJsonRecord(first) ? first : {};
      sentSinglePayloads.push(item);
      const reqObj = {
        id: `e2e-single-${sentSinglePayloads.length}`,
        axes: item['axes'],
        players: item['players'],
        target: item['target'],
        minGames: item['minGames'] ?? 16,
        requestedAt: new Date().toISOString(),
      };
      mockQueuedRequests.push(reqObj);
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        headers: solidJsonHeaders,
        body: JSON.stringify({
          request: reqObj,
          deduplicated: false,
          pendingCount: mockQueuedRequests.length,
        }),
      });
      return;
    }
    await route.continue();
  });

  // Unmeasured v10 config with empty know_how_override + reshuffle deck_exhaustion
  const key =
    'playmat-18|play-then-move|all-three|optional-swap|ricochet|top-deck-power|none|none|hijack4||reshuffle|5|optional|exclude-turn-start|crossroads3|opt';
  await page.goto(`/tuner?key=${encodeURIComponent(key)}`);
  await expect(page.getByRole('button', { name: /Board playmat-18/ })).toBeVisible({
    timeout: 15_000,
  });

  const gpuButtons = page.getByRole('button', { name: 'Test on GPU (16g)' });
  await expect(gpuButtons).toHaveCount(5, { timeout: 15_000 });

  // Single click queues 1 cell and preserves all v10 axes
  await gpuButtons.first().click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(1);
  await expect(page.getByText('1/5 queued for GPU')).toBeVisible();
  expect(sentSinglePayloads).toHaveLength(1);
  const firstAxes = sentSinglePayloads[0]?.['axes'];
  expect(isJsonRecord(firstAxes)).toBe(true);
  if (isJsonRecord(firstAxes)) {
    expect(firstAxes['move_steps']).toBe('5');
    expect(firstAxes['power_use']).toBe('optional');
    expect(firstAxes['fresh_hex']).toBe('exclude-turn-start');
    expect(firstAxes['goal_swap']).toBe('crossroads3');
  }

  // Batch click queues remaining 4 cells in one atomic call
  const batchBtn = page.getByRole('button', { name: 'Test all 4 on GPU (16g)' });
  await expect(batchBtn).toBeVisible();
  await batchBtn.click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(5);
  await expect(page.getByText('5/5 queued for GPU')).toBeVisible();
  expect(sentBatchPayloads).toHaveLength(1);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('Rule Tuner Best buttons jump to distinct rulesets with active states, browser Back/Forward works, and curves stay mounted without layout collapse', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = trackErrors(page);

  await page.goto('/tuner');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.locator('#tuner-target-curves')).toBeVisible({ timeout: 15_000 });

  const bestAiBtn = page.getByRole('button', { name: /Best AI score/ });
  const bestPlayerBtn = page.getByRole('button', { name: /Best BGG Rating/ });
  const bestTradeoffBtn = page.getByRole('button', { name: /Best overall trade-off/ });

  // Jump to Best AI score -> active state highlights and URL updates
  await bestAiBtn.click();
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'true');
  const aiUrl = page.url();

  // Jump to Best BGG Rating -> distinct config & active state shifts
  await bestPlayerBtn.click();
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'false');
  const bggUrl = page.url();
  expect(bggUrl).not.toBe(aiUrl);

  // Jump to Best overall trade-off -> distinct 2P-6P combined leader
  await bestTradeoffBtn.click();
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');
  const tradeoffUrl = page.url();
  expect(tradeoffUrl).not.toBe(bggUrl);

  // Browser Back restores Best BGG Rating natively (no shadow-signal overwrite!)
  await page.goBack();
  await expect(page).toHaveURL(bggUrl);
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');

  // Target curves panel stays mounted (no unmount/collapse jank) when stepping via a neighbor link
  const firstNeighborLink = page.locator('table.ledger tbody tr a').first();
  await expect(firstNeighborLink).toBeVisible();
  await firstNeighborLink.click();
  await expect(page.locator('#tuner-target-curves')).toHaveCount(1);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
