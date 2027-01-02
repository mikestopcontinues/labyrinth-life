import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import * as v from 'valibot';
import { PriorityRequestsFileSchema } from '../src/lib/domain/schemas';
import { SweepConfigSchema } from '../src/lib/domain/sweep';
import { collectAxeViolations, type AxeViolationSummary } from './axeHelper';
import { E2E_DATA_DIR, FIXTURE_KEYS, FIXTURE_SOLO_CONFIG_IDS } from './fixtureBuilder';
import { trackPageInvariants } from './invariants';

async function gotoHydrated(page: Page, url: string): Promise<void> {
  await page.goto(url);
  await page.waitForSelector('html[data-hydrated="true"]', { timeout: 15_000 });
}

test('Overview (/) summarizes active config across Rules, Sweep, Roles, and Icons', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await gotoHydrated(page, '/');
  await expect(page.getByRole('heading', { level: 1, name: 'Overview' })).toBeVisible();
  await expect(page.locator('#overview-release-convergence')).toBeVisible();
  await expect(page.getByText('Expected 1–6P Box BGG').first()).toBeVisible();
  await expect(page.locator('#overview-gaps')).toBeVisible();
  await expect(
    page.getByRole('heading', { level: 2, name: "Where We're Losing the Most" }),
  ).toBeVisible();
  await expect(page.locator('#overview-opportunities')).toBeVisible();
  await expect(
    page.getByRole('heading', { level: 2, name: 'Best Opportunities to Improve' }),
  ).toBeVisible();
  await expect(page.locator('#overview-release-convergence details')).toHaveCount(0);
  await expect(page.locator('#overview-gaps details')).toHaveCount(0);
  await expect(page.locator('#overview-opportunities details')).toHaveCount(0);
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: 'Active Sweep' })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: 'Roles', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: /Icons & Cards/ })).toBeVisible();
  await expect(page.getByText('(120)')).toHaveCount(0);

  inv.assertClean();
});

test('Rules workbench (/rules) unifies scatter, trade-off table, rule bar, single-rule swaps, target curves, Best buttons, and layout/RPC budgets', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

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

  await gotoHydrated(page, '/rules');
  await expect(page.getByRole('heading', { level: 1, name: 'Multi Rules' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Inspect Best' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Viewing Best' })).toHaveCount(0);
  await expect(page.getByText('Focus/Explore')).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: /Local Peaks/ })).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: /Audience Calibration/ })).toHaveCount(
    0,
  );
  await expect(
    page.getByRole('heading', { level: 2, name: /Single-Rule Alternatives/ }),
  ).toHaveCount(0);

  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByText('Player Count Breakdown (2P–5P)')).toBeVisible();
  await expect(page.getByText('Rating by Player Group')).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Setbacks' })).toHaveCount(0);

  // Zero collapsed disclosures on Multi Rules: both Single-Rule Swaps and Point Target Confidence are top-level plates
  await expect(page.locator('main details')).toHaveCount(0);
  await expect(page.locator('#multi-single-rule-swaps')).toBeVisible();
  await expect(page.locator('#tuner-target-curves')).toBeVisible({ timeout: 15_000 });

  const scatterCanvas = page.locator('canvas').first();
  await expect(scatterCanvas).toBeVisible({ timeout: 15_000 });
  const canvasBox = await scatterCanvas.boundingBox();
  expect(canvasBox?.width ?? 0).toBeGreaterThan(200);
  expect(canvasBox?.height ?? 0).toBeGreaterThan(150);

  const boardOptions = await page.locator('#rules-board-filter option').allTextContents();
  expect(boardOptions).toEqual(['All boards', 'Open Table', 'Playmat (18 Loops)']);
  await expect(page.locator('#rules-board-filter')).toHaveValue('all');

  // Breakout Odds and Y-axis lens switcher removed: BGG Rating only
  await expect(page.locator('#rules-audience-lens')).toHaveCount(0);
  await expect(page.getByRole('columnheader', { name: 'P(≥7.5)' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Δ Breakout' })).toHaveCount(0);
  await expect(page.getByText(/Breakout Odds/)).toHaveCount(0);

  // Point Target Confidence simplified: Confidence-only overlaid view (no metric or layout switches)
  const targetCurvesSection = page.locator('#tuner-target-curves');
  await expect(
    targetCurvesSection.getByRole('heading', { level: 2, name: 'Point Target Confidence' }),
  ).toBeVisible();
  await expect(targetCurvesSection.getByRole('button', { name: 'Combined' })).toHaveCount(0);
  await expect(targetCurvesSection.getByRole('button', { name: 'Turns' })).toHaveCount(0);
  await expect(targetCurvesSection.getByRole('button', { name: 'Tiebreak' })).toHaveCount(0);
  await expect(targetCurvesSection.getByRole('button', { name: 'Stacked' })).toHaveCount(0);
  await expect(targetCurvesSection.getByRole('button', { name: 'Overlaid' })).toHaveCount(0);

  // Canonical 5-category selector bar: Table & Movement, Hazards, Void Swap on Row 1; Endgame Row 2; Powers Row 3
  const controlsSection = page.getByLabel('Active ruleset controls');
  const categoryLabels = await controlsSection.locator('[data-cat-label]').allTextContents();
  expect(categoryLabels).toEqual(['Table & Movement', 'Hazards', 'Void Swap', 'Endgame', 'Powers']);
  const tableBox = await controlsSection
    .locator('[data-cat-label]', { hasText: 'Table & Movement' })
    .boundingBox();
  const hazardsBox = await controlsSection
    .locator('[data-cat-label]', { hasText: 'Hazards' })
    .boundingBox();
  const voidBox = await controlsSection
    .locator('[data-cat-label]', { hasText: 'Void Swap' })
    .boundingBox();
  const endgameBox = await controlsSection
    .locator('[data-cat-label]', { hasText: 'Endgame' })
    .boundingBox();
  const powersBox = await controlsSection
    .locator('[data-cat-label]', { hasText: 'Powers' })
    .boundingBox();
  expect(Math.abs((hazardsBox?.y ?? 0) - (tableBox?.y ?? 999))).toBeLessThan(10);
  expect(voidBox?.x ?? 0).toBeGreaterThan(hazardsBox?.x ?? 999);
  expect(endgameBox?.y ?? 0).toBeGreaterThan((tableBox?.y ?? 0) + 20);
  expect(powersBox?.y ?? 0).toBeGreaterThan((endgameBox?.y ?? 0) + 20);

  // Canonical multi-line formatting: 3 lines per trade-off row, zero raw slugs or selector prefixes
  const firstTradeOffLink = page.locator('table tbody tr a').first();
  const tradeOffRowText = await firstTradeOffLink.innerText();
  expect(tradeOffRowText).not.toContain('draw2-pick1');
  expect(tradeOffRowText).not.toContain('canon3');
  expect(tradeOffRowText).not.toContain('draw3-keep3');
  expect(tradeOffRowText).not.toContain('Luck:');
  expect(tradeOffRowText).not.toContain('Command:');
  expect(tradeOffRowText).not.toContain('Sanctuary:');
  await expect(firstTradeOffLink.locator('[data-rule-line]')).toHaveCount(3);

  const bestAiBtn = page.getByRole('button', { name: /Best AI score/ });
  const bestPlayerBtn = page.getByRole('button', { name: /Best BGG Rating/ });
  const bestTradeoffBtn = page.getByRole('button', { name: /Best overall trade-off/ });

  await bestAiBtn.click();
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'true');
  const aiUrl = page.url();
  expect(decodeURIComponent(aiUrl)).toContain(FIXTURE_KEYS.bestAi);

  await bestPlayerBtn.click();
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'false');
  const bggUrl = page.url();
  expect(decodeURIComponent(bggUrl)).toContain(FIXTURE_KEYS.bestBgg);
  expect(bggUrl).not.toBe(aiUrl);
  // Verify v13 Playtest deep-link carries compact 2-char axis params cleanly (no legacy rx)
  const playtestLink = page.getByRole('link', { name: /Playtest/i }).first();
  await expect(playtestLink).toBeVisible();
  const playtestHref = (await playtestLink.getAttribute('href')) ?? '';
  expect(playtestHref).toContain('ch=three-act-33-66');
  expect(playtestHref).toContain('sh=luck-only');
  expect(playtestHref).toContain('sm=self-and-perim');
  expect(playtestHref).toContain('lk=draw2-keep3');
  expect(playtestHref).not.toContain('rx=');

  await bestTradeoffBtn.click();
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');
  const tradeoffUrl = page.url();
  expect(decodeURIComponent(tradeoffUrl)).toContain(FIXTURE_KEYS.globalBest);
  expect(tradeoffUrl).not.toBe(bggUrl);

  await page.goBack();
  await expect(page).toHaveURL(bggUrl);
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');
  await page.goForward();
  await expect(page).toHaveURL(tradeoffUrl);
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');

  await page.locator('#rules-board-filter').selectOption('pm18');
  await expect(page).toHaveURL(/board=pm18/);
  await page.getByRole('button', { name: /Best AI score/ }).click();
  await expect(page.getByRole('button', { name: 'Inspect Best' })).toHaveCount(0);
  await page.locator('#rules-board-filter').selectOption('all');
  await expect(page).not.toHaveURL(/board=pm18/);
  await bestTradeoffBtn.click();
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');

  // Live Rust target-override rescoring via POST /api/rules/target-overrides
  const overrideResponsePromise = page.waitForResponse(
    (res) =>
      res.url().includes('/api/rules/target-overrides') &&
      res.request().method() === 'POST' &&
      res.status() === 200,
  );
  await targetCurvesSection.getByRole('button', { name: 'Decrease 2P target' }).click();
  await overrideResponsePromise;
  await expect(page.getByText(/Custom targets \(/)).toBeVisible();
  await targetCurvesSection.getByRole('button', { name: 'Reset to T*' }).click();
  await expect(page.getByText(/Custom targets \(/)).toHaveCount(0);

  const rpcs: string[] = [];
  page.on('request', (req) => {
    const url = req.url();
    if (url.includes('/api/rules/tuner') || url.includes('/api/rules/details')) {
      rpcs.push(new URL(url).pathname);
    }
  });

  let markTunerInFlight!: () => void;
  const tunerInFlight = new Promise<void>((resolve) => {
    markTunerInFlight = resolve;
  });
  let releaseTuner!: () => void;
  const tunerGate = new Promise<void>((resolve) => {
    releaseTuner = resolve;
  });
  let beforeH = 0;
  let midH = 0;
  let midCurves = 0;
  await page.route('**/api/rules/tuner', async (route) => {
    markTunerInFlight();
    await tunerGate;
    await route.continue();
  });
  try {
    beforeH = await page.evaluate(() => document.body.scrollHeight);
    const stopSwapBtn = page.getByRole('button', { name: 'Set Hazard Movement to stop' });
    await expect(stopSwapBtn).toBeVisible();
    const tunerResponsePromise = page.waitForResponse(
      (res) => res.url().includes('/api/rules/tuner') && res.status() === 200,
    );
    await stopSwapBtn.click();
    await tunerInFlight;
    midH = await page.evaluate(() => document.body.scrollHeight);
    midCurves = await page.locator('#tuner-target-curves').count();
    releaseTuner();
    await tunerResponsePromise;
  } finally {
    releaseTuner();
    await page.unroute('**/api/rules/tuner');
  }
  const afterCurves = await page.locator('#tuner-target-curves').count();

  expect(midCurves).toBe(1);
  expect(afterCurves).toBe(1);
  expect(beforeH - midH, 'Mid-click layout collapse exceeded 120px budget').toBeLessThanOrEqual(
    120,
  );
  const neighborDetailRpcs = rpcs.filter(
    (pathname) => pathname === '/api/rules/tuner' || pathname === '/api/rules/details',
  );
  expect(
    neighborDetailRpcs.length,
    `Expected exactly 1 detail/neighborhood RPC on uncached selection, got: ${neighborDetailRpcs.join(', ')}`,
  ).toBe(1);

  inv.assertClean();
});

test('Test on GPU (unmocked) writes canonical v13 priority-requests.json to disk and persists across reload', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);
  const prioPath = path.join(E2E_DATA_DIR, 'priority-requests.json');

  await gotoHydrated(page, `/rules?key=${encodeURIComponent(FIXTURE_KEYS.unmeasuredV13)}`);
  await expect(
    page.getByRole('button', { name: /Board Topology: Playmat \(18 Loops\)/ }),
  ).toBeVisible({
    timeout: 15_000,
  });

  const gpuButtons = page.getByRole('button', { name: 'Test on GPU (16g)' });
  await expect(gpuButtons).toHaveCount(4, { timeout: 15_000 });

  await gpuButtons.first().click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(1);
  await expect(page.getByText('1/4 queued for GPU')).toBeVisible();

  await page.getByRole('button', { name: 'Test all 3 on GPU (16g)' }).click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(4);
  await expect(page.getByText('4/4 queued for GPU')).toBeVisible();

  expect(existsSync(prioPath)).toBe(true);
  const diskData = v.parse(PriorityRequestsFileSchema, JSON.parse(readFileSync(prioPath, 'utf8')));
  expect(diskData.version).toBe(1);
  expect(diskData.requests).toHaveLength(4);
  for (const req of diskData.requests) {
    expect(req.axes.board).toBe('pm18');
    expect(req.axes.hazard_move).toBe('ricochet');
    expect(req.axes.fresh_hex).toBe('once-per-turn');
    expect(req.axes.goal_swap).toBe('draw1-pick-hand');
    expect(req.axes.stealth_mode).toBe('local-teleport');
    expect(req.axes.charm_mode).toBe('peek-and-swap');
    expect(req.axes.chapters_mode).toBe('midlife-50');
    expect(req.axes.side_hustle_mode).toBe('greed-only');
    expect(req.axes.greed_reinvention).toBe('on');
  }

  await page.reload();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(4, { timeout: 15_000 });
  await expect(page.getByText('4/4 queued for GPU')).toBeVisible();

  inv.assertClean();
});

test('Progress (/rules/progress) combines convergence chart with Sweep config, uses canonical v13 labels, and saves updated grid to disk', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);
  const sweepPath = path.join(E2E_DATA_DIR, 'sweep-config.json');

  await gotoHydrated(page, '/rules/progress');
  await expect(page.getByRole('heading', { level: 1, name: 'Multi Progress' })).toBeVisible();

  // Convergence figure kept; legacy loop logs and Live Data Files removed
  await expect(page.getByRole('heading', { level: 2, name: /Data Files/ })).toHaveCount(0);

  // Canonical 5-category Sweep sections in exact order (+ Sampler & GPU Budget)
  const progressHeadings = await page.locator('main h2').allTextContents();
  expect(progressHeadings.filter((h) => h !== 'Search Convergence')).toEqual([
    'Table & Movement',
    'Hazards',
    'Void Swap',
    'Powers',
    'Endgame',
    'Sampler & GPU Budget',
  ]);

  // Declutter checks: no Presets, no Estimated Coverage, no coherence checkbox, no Batch Size, Sampler expanded
  await expect(page.getByText('Presets', { exact: true })).toHaveCount(0);
  await expect(page.getByText(/Estimated Coverage/)).toHaveCount(0);
  await expect(page.locator('#sweep-require-coherent')).toHaveCount(0);
  await expect(page.locator('#sweep-batch-games')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Only 1', exact: true })).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: 'Sampler & GPU Budget' })).toBeVisible();
  await expect(page.locator('#sweep-max-cell-n')).toBeVisible();

  // Canonical v13 movement, sanctuary, command, and stealth labels
  await expect(page.getByRole('checkbox', { name: /Bounce Both/ })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Canonical 5/ })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Self & Card/ })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Local Teleport/ })).toBeVisible();

  // Option-family performance & confidence micro-indicators render from mp-sweep.sqlite
  await expect(page.locator('[data-confidence]').first()).toBeVisible();

  const saveBtn = page.getByRole('button', { name: /Save & Apply to GPU/ });
  await expect(saveBtn).toBeVisible();

  const pm18Chip = page.getByRole('checkbox', { name: /Playmat \(18 Loops\)/i });
  await expect(pm18Chip).toBeVisible();
  await pm18Chip.click();
  await saveBtn.click();
  await expect(page.getByText(/Saved .* rulesets/i)).toBeVisible({ timeout: 10_000 });
  const raw = v.parse(SweepConfigSchema, JSON.parse(readFileSync(sweepPath, 'utf8')));
  expect(typeof raw.updatedAt).toBe('string');
  expect(raw.constraints.requireCoherent).toBe(true);

  inv.assertClean();
});

test('All top-level sidebar categories (Rules, Roles, Style, Reports) render cleanly with zero collapsed views', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await gotoHydrated(page, '/');
  await expect(page.getByRole('heading', { level: 1, name: 'Overview' })).toBeVisible();

  const visitHop = async (href: string) => {
    const link = page.locator(`aside[aria-label="Primary navigation"] a[href="${href}"]`).first();
    await expect(link).toBeVisible();
    await link.click();
    await expect(page).toHaveURL(new RegExp(`${href.replaceAll('/', '\\/')}(?:\\?|$)`), {
      timeout: 15_000,
    });
    await expect(page.locator('section[role="alert"]')).toHaveCount(0);
  };

  await visitHop('/rules');
  await expect(page.locator('main details')).toHaveCount(0);
  await visitHop('/rules/progress');
  await expect(page.locator('main details')).toHaveCount(0);
  await visitHop('/rules/solo');
  await expect(page.getByRole('heading', { level: 1, name: 'Solo Rules' })).toBeVisible();
  await expect(page.locator('main details')).toHaveCount(0);
  await expect(page.locator('#solo-all-modes-pareto')).toBeVisible();
  await expect(page.locator('#solo-all-modes-pareto canvas').first()).toBeVisible({
    timeout: 15_000,
  });
  await expect(
    page.locator('#solo-all-modes-pareto').getByText('Best 2-Mode Box Pair'),
  ).toBeVisible();
  await expect(page.locator('#solo-single-knob-swaps')).toBeVisible();
  const deckSwapRow = page
    .locator('#solo-single-knob-swaps tbody tr', { hasText: 'Clock' })
    .first();
  await expect(deckSwapRow).toBeVisible();
  await deckSwapRow.click();
  await expect(page).toHaveURL(
    new RegExp(`config=${encodeURIComponent(FIXTURE_SOLO_CONFIG_IDS.usurperTight)}`),
  );
  await expect(page.getByRole('heading', { level: 2, name: /e2e-tight-clock/i })).toBeVisible();
  await page.locator('#solo-single-knob-swaps tbody tr', { hasText: 'Clock' }).click();
  await expect(page).toHaveURL(
    new RegExp(`config=${encodeURIComponent(FIXTURE_SOLO_CONFIG_IDS.usurper)}`),
  );
  await expect(page.getByRole('heading', { level: 2, name: 'All Tested Configs' })).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: 'Deep Diagnostics' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Play v7 preset', exact: true })).toHaveAttribute(
    'href',
    /\/play\?mode=solo&solo=usurpers-wake$/,
  );
  await expect(
    page.locator('table tbody tr a[aria-label="Play v7 preset: Usurper\'s Wake in Playtest"]'),
  ).toHaveAttribute('href', /\/play\?mode=solo&solo=usurpers-wake$/);
  await page.getByRole('button', { name: 'No Honor Among Thieves', exact: true }).click();
  await expect(page.getByRole('link', { name: /^Play (?:v7|Wave 1)(?: preset)?$/ })).toHaveCount(0);
  await expect(
    page.locator('aside[aria-label="Primary navigation"] a[href="/rules/ablations"]'),
  ).toHaveCount(0);

  await visitHop('/rules/solo/progress');
  await expect(page.getByRole('heading', { level: 1, name: 'Solo Progress' })).toBeVisible();
  const sweepCfgRes = await page.request.get('/api/solo/sweep-config');
  expect(sweepCfgRes.status()).toBe(200);
  const sweepCfgJson: unknown = await sweepCfgRes.json();
  expect(sweepCfgJson).toMatchObject({
    cosmoHost: null,
    autoSync: { enabled: false },
  });
  await expect(page.locator('main details')).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: 'All Tested Configs' })).toHaveCount(0);
  await expect(
    page.getByRole('heading', { level: 2, name: 'Explorer Budget & Balance' }),
  ).toBeVisible();
  await expect(page.locator('aside[aria-label="Primary navigation"] a[href="/solo"]')).toHaveCount(
    0,
  );
  await expect(
    page.locator('aside[aria-label="Primary navigation"] a[href="/rules/top"]'),
  ).toHaveCount(0);
  await expect(
    page.locator('aside[aria-label="Primary navigation"] a[href="/rules/tuner"]'),
  ).toHaveCount(0);
  await expect(
    page.locator('aside[aria-label="Primary navigation"] a[href="/rules/sweep"]'),
  ).toHaveCount(0);

  // Roles -> Cards: zero hardcoded (120) in nav/heading, no Deck Health tab, no calibration studies
  await visitHop('/roles/cards');
  await expect(
    page.getByRole('heading', { level: 1, name: 'Role Cards', exact: true }),
  ).toBeVisible();
  await expect(
    page.locator('aside[aria-label="Primary navigation"]').getByText('(120)'),
  ).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Deck Health', exact: true })).toHaveCount(0);
  await expect(
    page.getByRole('heading', { level: 2, name: 'Role Calibration Studies' }),
  ).toHaveCount(0);

  // Roles -> Deck Health: Deck Health + collapsed Calibration Studies live ONLY here
  await visitHop('/roles/health');
  await expect(page.getByRole('heading', { level: 1, name: 'Deck Health' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open Cards', exact: true })).toBeVisible();
  await expect(page.getByText('(120)')).toHaveCount(0);
  await expect(
    page.getByRole('heading', { level: 2, name: 'Role Calibration Studies' }),
  ).toBeHidden();
  await page.locator('summary', { hasText: 'Calibration studies & backtests' }).click();
  await expect(
    page.getByRole('heading', { level: 2, name: 'Role Calibration Studies' }),
  ).toBeVisible();

  // Roles -> Role Rater: dedicated rating stage without collapsed Insights tab
  await visitHop('/roles/rater');
  await expect(page.getByRole('heading', { level: 1, name: 'Role Rater' })).toBeVisible();
  await expect(page.locator('[role="tablist"]')).toHaveCount(0);

  // Roles -> Rater Insights: dedicated standalone page
  await visitHop('/roles/insights');
  await expect(page.getByRole('heading', { level: 1, name: 'Rater Insights' })).toBeVisible();
  await expect(page.locator('#human-role-insights')).toBeVisible();

  // Style -> Overview: 16 powers, 8 cards, legibility audit collapsed by default
  await visitHop('/style/overview');
  await expect(page.getByRole('heading', { level: 1, name: 'Style Overview' })).toBeVisible();
  await expect(
    page.getByRole('heading', { level: 2, name: /Card Legibility & Contrast/ }),
  ).toBeHidden();
  await page
    .locator('summary', { hasText: 'Card legibility, contrast & rotational audit' })
    .click();
  await expect(
    page.getByRole('heading', { level: 2, name: /Card Legibility & Contrast/ }),
  ).toBeVisible();

  // Style -> Icon Config: presets, 16-power grid, 4-per-row icon selector (no ergonomics or toggles)
  await visitHop('/style/icons');
  await expect(page.getByRole('heading', { level: 1, name: 'Icon Config' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Rounded corners/i })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Balanced line weight/i })).toHaveCount(0);
  await expect(
    page.getByRole('heading', { level: 2, name: /Card Legibility & Contrast/ }),
  ).toHaveCount(0);
  await expect(page.locator('button[aria-label*="option"][aria-pressed="true"]')).toHaveCount(1);

  // Top-level Reports dropdown includes Rules, built-in Audience Calibration, & Audience reports
  await visitHop('/reports');
  const reportsSelect = page.locator('#reports-select');
  await expect(reportsSelect).toBeVisible();
  const reportOpts = await reportsSelect.locator('option').allTextContents();
  expect(reportOpts).toEqual([
    'Decoupled Target Curve Audit',
    'v10 Self-Play Calibration Summary',
    'Audience Calibration & Market Comparables',
    '5-Game Replay Fatigue Notes',
    'CQR v2 Market Backtest Notes',
  ]);
  await reportsSelect.selectOption('audience-calibration');
  await expect(page).toHaveURL(/\/reports\/audience-calibration$/);
  await expect(page.getByRole('heading', { level: 2, name: /Audience Calibration/ })).toBeVisible();
  await reportsSelect.selectOption('audience-cqr-v2');
  await expect(page).toHaveURL(/\/reports\/audience-cqr-v2$/);
  await expect(page.getByText('Audience report body A.')).toBeVisible();

  await gotoHydrated(page, '/reports/solo-rules');
  const dupIds = await page.evaluate(() => {
    const seen = new Set<string>();
    const dups: string[] = [];
    for (const el of document.querySelectorAll('[id]')) {
      if (seen.has(el.id)) dups.push(el.id);
      seen.add(el.id);
    }
    return dups;
  });
  expect(dupIds).toEqual([]);

  await visitHop('/');

  // Verify bare parent routes redirect cleanly instead of rendering empty <main>
  await gotoHydrated(page, '/roles');
  await expect(page).toHaveURL(/\/roles\/cards$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Role Cards' })).toBeVisible();

  await gotoHydrated(page, '/style');
  await expect(page).toHaveURL(/\/style\/overview$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Style Overview' })).toBeVisible();

  inv.assertClean();
});

test('Reload persistence works across /rules/solo (?config=), /roles/cards (draft localStorage), /roles/rater (rating persistence), and /style/icons (selection persistence)', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  // 1. /rules/solo/progress hides All Tested Configs and renders live continuous sweep editor;
  //    /rules/solo?config= persists across reload.
  await gotoHydrated(page, '/rules/solo/progress');
  await expect(page.getByRole('heading', { level: 1, name: 'Solo Progress' })).toBeVisible();
  await expect(page.getByText('All Tested Configs')).toHaveCount(0);
  const shSwitch = page.getByRole('switch', {
    name: 'Enable Shadow Hunt in continuous testing',
  });
  await expect(shSwitch).toBeVisible({ timeout: 15_000 });
  const impactBefore = await page.getByLabel('Live solo sweep impact summary').textContent();
  await shSwitch.click();
  await expect(page.getByLabel('Live solo sweep impact summary')).not.toHaveText(
    impactBefore ?? '',
  );

  await gotoHydrated(
    page,
    `/rules/solo?config=${encodeURIComponent(FIXTURE_SOLO_CONFIG_IDS.thieves)}`,
  );
  await expect(page).toHaveURL(
    new RegExp(`/rules/solo\\?config=${encodeURIComponent(FIXTURE_SOLO_CONFIG_IDS.thieves)}`),
  );
  await expect(page.getByRole('heading', { level: 1, name: 'Solo Rules' })).toBeVisible();

  await page.reload();
  await expect(page).toHaveURL(
    new RegExp(`config=${encodeURIComponent(FIXTURE_SOLO_CONFIG_IDS.thieves)}`),
  );
  await expect(page.getByRole('heading', { level: 2, name: /e2e-contender/i })).toBeVisible();

  // 2. /roles/cards (custom draft persists in localStorage across reload)
  await gotoHydrated(page, '/roles/cards');
  await expect(page.getByRole('heading', { level: 1, name: 'Role Cards' })).toBeVisible();
  const firstTextarea = page.locator('textarea[id^="copy-"]').first();
  await expect(firstTextarea).toBeVisible({ timeout: 15_000 });
  const targetTextareaId = await firstTextarea.getAttribute('id');
  expect(targetTextareaId).toBeTruthy();
  const customDraft = 'clockwork\ncartographer';
  await firstTextarea.fill(customDraft);
  await expect
    .poll(async () =>
      page.evaluate(() => localStorage.getItem('lllab-role-explorer-state-v1') ?? ''),
    )
    .toContain('clockwork\\ncartographer');

  await page.reload();
  const reloadedTextarea = page.locator(`#${targetTextareaId!}`);
  await expect(reloadedTextarea).toHaveValue(customDraft, { timeout: 15_000 });

  // 3. /roles/rater (rating persistence writes to isolated .e2e-data/audience/human-role-ratings.json and survives reload)
  // Allow this isolated E2E fixture run (port 4184 -> .e2e-data) to exercise POST /api/roles/rater
  await page.addInitScript(() => {
    Object.defineProperty(Navigator.prototype, 'webdriver', {
      configurable: true,
      get: () => false,
    });
  });
  await gotoHydrated(page, '/roles/rater');
  await expect(page.getByRole('heading', { level: 1, name: 'Role Rater' })).toBeVisible();
  const nameInput = page.locator('#human-rater-name');
  await expect(nameInput).toBeVisible({ timeout: 15_000 });
  await nameInput.fill('E2E Rater');
  await nameInput.press('Enter');
  await expect(page).toHaveURL(/rater=E2E\+Rater|rater=E2E%20Rater/);

  const ratePostPromise = page.waitForResponse(
    (res) =>
      res.url().includes('/api/roles/rater') &&
      res.request().method() === 'POST' &&
      res.status() === 200,
  );
  await page
    .getByRole('group', { name: 'Rate this role from 1 to 5' })
    .getByRole('button')
    .nth(3)
    .click();
  await ratePostPromise;
  await expect(page.getByText(/E2E Rater: 1\//)).toBeVisible();

  await page.reload();
  await expect(page.locator('#human-rater-name')).toHaveValue('E2E Rater', { timeout: 15_000 });
  await expect(page.getByText(/E2E Rater: 1\//)).toBeVisible();
  await expect(page.getByRole('button', { name: /E2E Rater.*\(1\)/ })).toBeVisible();
  const ratingsDiskPath = path.join(E2E_DATA_DIR, 'audience', 'human-role-ratings.json');
  expect(existsSync(ratingsDiskPath)).toBe(true);
  const persistedRatings = v.parse(
    v.object({
      ratings: v.array(v.object({ raterName: v.string(), rating1To5: v.number() })),
    }),
    JSON.parse(readFileSync(ratingsDiskPath, 'utf8')),
  );
  expect(persistedRatings.ratings).toHaveLength(1);
  expect(persistedRatings.ratings[0]).toMatchObject({ raterName: 'E2E Rater', rating1To5: 4 });

  // 4. /style/icons (power + custom candidate selection persists across reload)
  await gotoHydrated(page, '/style/icons');
  await expect(page.getByRole('heading', { level: 1, name: 'Icon Config' })).toBeVisible();
  const logicCandidatesPromise = page.waitForResponse(
    (res) => res.url().includes('/api/icons/candidates/logic') && res.status() === 200,
  );
  await page.getByRole('button', { name: /^logic\b/i }).click();
  await expect(page).toHaveURL(/power=logic/);
  await logicCandidatesPromise;

  const targetOption = page.locator('button[aria-label^="#2 "][aria-label*="logic option"]');
  await expect(targetOption).toBeVisible({ timeout: 15_000 });
  await targetOption.click();
  await expect(page).toHaveURL(/set=CUSTOM/);
  await expect(
    page.locator('button[aria-label^="#2 "][aria-label*="logic option"][aria-pressed="true"]'),
  ).toHaveCount(1);

  await page.reload();
  await expect(page).toHaveURL(/power=logic/);
  await expect(page).toHaveURL(/set=CUSTOM/);
  await expect(page.getByRole('button', { name: /^logic\b/i })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(
    page.locator('button[aria-label^="#2 "][aria-label*="logic option"][aria-pressed="true"]'),
  ).toHaveCount(1);

  inv.assertClean();
});

test('Ablations live inside Reports (/reports/ablations) and /rules/ablations alias continues to work', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await gotoHydrated(page, '/');
  await expect(page.getByRole('heading', { level: 1, name: 'Overview' })).toBeVisible();
  await expect(
    page.locator('aside[aria-label="Primary navigation"] a[href="/rules/ablations"]'),
  ).toHaveCount(0);

  await page.locator('aside[aria-label="Primary navigation"] a[href="/reports"]').first().click();
  await expect(page).toHaveURL(/\/reports$/);
  await page.getByRole('link', { name: 'Ablations Archive' }).click();

  await expect(page).toHaveURL(/\/reports\/ablations(?:\?|$)/, { timeout: 15_000 });
  await expect(page.getByRole('heading', { level: 1, name: 'Ablations Archive' })).toBeVisible();
  await expect(page.getByText('No ablation studies yet')).toHaveCount(0);

  // Paired CRN ablation table and selected variant detail render fixture data
  const expSelect = page.locator('#ablation-experiment-select');
  await expect(expSelect).toBeVisible();
  await expect(
    page.getByRole('heading', { level: 2, name: 'E2E Wave-B Mechanic Ablations' }),
  ).toBeVisible();
  await expect(page.getByText('Open Market (3) + Mid-Stride', { exact: true })).toBeVisible();
  await expect(page.getByText('Blind Deck Baseline', { exact: true })).toBeVisible();
  await expect(
    page.getByRole('heading', {
      level: 2,
      name: /Selected Variant · Open Market \(3\) \+ Mid-Stride/,
    }),
  ).toBeVisible();

  // Clicking another variant row updates the detail plate and URL
  await page.locator('table tbody tr', { hasText: 'PM9 · Last Lap Finale' }).first().click();
  await expect(page).toHaveURL(/variant=e2e-pm9-lastlap/);
  await expect(
    page.getByRole('heading', { level: 2, name: /Selected Variant · PM9 · Last Lap Finale/ }),
  ).toBeVisible();

  // Switching study selector to CQR counterfactual renders scenarios table & chart canvas
  await expSelect.selectOption('e2e-cqr-framing');
  await expect(page).toHaveURL(/exp=e2e-cqr-framing/);
  await expect(
    page.getByRole('heading', { level: 2, name: 'E2E Box Framing CQR Counterfactuals' }),
  ).toBeVisible();
  await expect(page.getByText('1–6P + Twin Explorers 2P', { exact: true })).toBeVisible();
  await expect(page.locator('canvas').first()).toBeVisible({ timeout: 15_000 });

  // Direct /rules/ablations alias stays functional
  await gotoHydrated(page, '/rules/ablations');
  await expect(page.getByRole('heading', { level: 1, name: 'Ablations' })).toBeVisible();
  await expect(page.locator('#ablation-experiment-select')).toBeVisible();

  inv.assertClean();
});

test('LLLab routes pass WCAG 2.1 AA axe-core checks', async ({ page }) => {
  const inv = trackPageInvariants(page);

  const routes = [
    { path: '/', heading: 'Overview' },
    { path: '/rules', heading: 'Multi Rules' },
    { path: '/rules/progress', heading: 'Multi Progress' },
    { path: '/rules/solo', heading: 'Solo Rules' },
    { path: '/rules/solo/progress', heading: 'Solo Progress' },
    { path: '/roles/cards', heading: 'Role Cards' },
    { path: '/roles/health', heading: 'Deck Health' },
    { path: '/roles/rater', heading: 'Role Rater' },
    { path: '/roles/insights', heading: 'Rater Insights' },
    { path: '/style/overview', heading: 'Style Overview' },
    { path: '/style/icons', heading: 'Icon Config' },
    { path: '/reports/ablations', heading: 'Ablations Archive' },
  ] as const;

  const failures: { path: string; violations: AxeViolationSummary[] }[] = [];
  const checkRouteAt = async (index: number): Promise<void> => {
    const route = routes[index];
    if (!route) return;
    await gotoHydrated(page, route.path);
    await expect(page.getByRole('heading', { level: 1, name: route.heading })).toBeVisible({
      timeout: 15_000,
    });
    const violations = await collectAxeViolations(page);
    if (violations.length > 0) failures.push({ path: route.path, violations });
    await checkRouteAt(index + 1);
  };
  await checkRouteAt(0);

  expect(
    failures,
    `Axe violations across LLLab routes:\n${JSON.stringify(failures, null, 2)}`,
  ).toEqual([]);

  inv.assertClean();
});
