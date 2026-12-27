import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import * as v from 'valibot';
import { PriorityRequestsFileSchema } from '../src/lib/domain/schemas';
import { SweepConfigSchema } from '../src/lib/domain/sweep';
import { E2E_DATA_DIR, FIXTURE_KEYS } from './fixtureBuilder';
import { trackPageInvariants } from './invariants';

test('Overview (/) summarizes active config across Rules, Sweep, Roles, and Icons', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1, name: 'Overview' })).toBeVisible();
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: 'Active Sweep' })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: 'Roles (120)' })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2, name: /Icons & Cards/ })).toBeVisible();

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

  await page.goto('/rules');
  await expect(page.getByRole('heading', { level: 1, name: 'Rules' })).toBeVisible();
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
  await expect(page.locator('#tuner-target-curves')).toBeVisible({ timeout: 15_000 });

  const scatterCanvas = page.locator('canvas').first();
  await expect(scatterCanvas).toBeVisible({ timeout: 15_000 });
  const canvasBox = await scatterCanvas.boundingBox();
  expect(canvasBox?.width ?? 0).toBeGreaterThan(200);
  expect(canvasBox?.height ?? 0).toBeGreaterThan(150);

  const boardOptions = await page.locator('#rules-board-filter option').allTextContents();
  expect(boardOptions).toEqual([
    'All boards',
    'Open table',
    'Play Mat · 18 loops',
    'Play Mat · 9 loops',
  ]);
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

  // Canonical 5-category selector bar in exact order, pure value names (no selector prefixes)
  const controlsSection = page.getByLabel('Active ruleset controls');
  const categoryLabels = await controlsSection.locator('.eyebrow').allTextContents();
  expect(categoryLabels).toEqual(['Board & Turn', 'Hazards', 'Void & Market', 'Powers', 'Endgame']);

  // Canonical multi-line formatting: 3 lines per trade-off row, zero raw slugs or selector prefixes
  const firstTradeOffLink = page.locator('table tbody tr a').first();
  const tradeOffRowText = await firstTradeOffLink.innerText();
  expect(tradeOffRowText).not.toContain('physical-only');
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
  // Verify Wave-A/B Playtest deep-link carries Open Market & Twin Explorers cleanly
  const playtestLink = page.getByRole('link', { name: /Playtest/i }).first();
  await expect(playtestLink).toBeVisible();
  const playtestHref = (await playtestLink.getAttribute('href')) ?? '';
  expect(playtestHref).toContain('marketMode%3Aopen3');
  expect(playtestHref).toContain('twoPlayerMode%3Atwin-explorers-sum');
  expect(playtestHref).toContain('players=2');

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
  await expect(page.getByRole('button', { name: 'Inspect Best', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Inspect Best', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Viewing Best', exact: true })).toBeVisible();
  await expect(page).not.toHaveURL(/board=pm18/);

  const rpcs: string[] = [];
  page.on('request', (req) => {
    const url = req.url();
    if (url.includes('/api/rules/tuner') || url.includes('/api/rules/details')) {
      rpcs.push(new URL(url).pathname);
    }
  });
  const beforeH = await page.evaluate(() => document.body.scrollHeight);
  const secondTradeoffLink = page.locator('table tbody tr a').nth(1);
  await expect(secondTradeoffLink).toBeVisible();
  await secondTradeoffLink.click();
  await page.waitForTimeout(80);
  const midH = await page.evaluate(() => document.body.scrollHeight);
  const midCurves = await page.locator('#tuner-target-curves').count();
  await page.waitForTimeout(500);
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
    `Expected <= 1 detail/neighborhood RPC per click, got: ${neighborDetailRpcs.join(', ')}`,
  ).toBeLessThanOrEqual(1);

  inv.assertClean();
});

test('Test on GPU (unmocked) writes canonical v10 priority-requests.json to disk and persists across reload', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);
  const prioPath = path.join(E2E_DATA_DIR, 'priority-requests.json');

  await page.goto(`/rules?key=${encodeURIComponent(FIXTURE_KEYS.unmeasuredV10)}`);
  await expect(page.getByRole('button', { name: /Board: Play Mat · 18 loops/ })).toBeVisible({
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
    expect(req.axes.move_steps).toBe('5');
    expect(req.axes.power_use).toBe('optional');
    expect(req.axes.fresh_hex).toBe('exclude-turn-start');
    expect(req.axes.goal_swap).toBe('crossroads3');
    expect(req.axes.deck_exhaustion).toBe('reshuffle');
  }

  await page.reload();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(4, { timeout: 15_000 });
  await expect(page.getByText('4/4 queued for GPU')).toBeVisible();

  inv.assertClean();
});

test('Progress (/rules/progress) combines convergence chart with Sweep config, uses canonical hazard labels, and saves updated grid to disk', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);
  const sweepPath = path.join(E2E_DATA_DIR, 'sweep-config.json');

  await page.goto('/rules/progress');
  await expect(page.getByRole('heading', { level: 1, name: 'Progress' })).toBeVisible();

  // Convergence figure kept; legacy loop logs and Live Data Files removed
  await expect(page.getByRole('heading', { level: 2, name: /Data Files/ })).toHaveCount(0);

  // Canonical 5-category Sweep sections in exact order (#02–#07; #01 Convergence shown when >=2 points)
  const progressHeadings = await page.locator('main h2').allTextContents();
  expect(progressHeadings.filter((h) => h !== 'Search Convergence')).toEqual([
    'Board & Turn',
    'Hazards',
    'Void & Market',
    'Powers',
    'Endgame',
    'Sampler & GPU Budget',
  ]);

  // Declutter checks: no Presets, no Estimated Coverage, no coherence checkbox, no Batch Size, #06 expanded
  await expect(page.getByText('Presets', { exact: true })).toHaveCount(0);
  await expect(page.getByText(/Estimated Coverage/)).toHaveCount(0);
  await expect(page.locator('#sweep-require-coherent')).toHaveCount(0);
  await expect(page.locator('#sweep-batch-games')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Only 1', exact: true })).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 2, name: 'Sampler & GPU Budget' })).toBeVisible();
  await expect(page.locator('#sweep-max-cell-n')).toBeVisible();

  // Canonical hazard, movement, sanctuary, and command labels
  await expect(page.getByRole('checkbox', { name: /Walls & Void.*0 \/ −1 \/ −1/ })).toBeVisible();
  await expect(
    page.getByRole('checkbox', { name: /Mismatch & Walls.*−1 \/ −1 \/ 0/ }),
  ).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Mismatch.*−1 \/ 0 \/ 0/ })).toBeVisible();
  await expect(
    page.getByRole('checkbox', { name: /Mismatch, Walls, & Void.*−1 \/ −1 \/ −1/ }),
  ).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Canonical \(5\)/ })).toBeVisible();
  await expect(page.getByRole('checkbox', { name: /Ring & Pawns/ })).toBeVisible();

  const saveBtn = page.getByRole('button', { name: /Save & Apply to GPU/ });
  await expect(saveBtn).toBeVisible();

  const pm18Chip = page.getByRole('checkbox', { name: /Play Mat · 18 loops/i });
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

  await page.goto('/');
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
  await visitHop('/rules/progress');
  await visitHop('/rules/solo');
  await expect(page.getByRole('heading', { level: 1, name: 'Solo (1P)' })).toBeVisible();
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

  // Roles -> Cards (120): no Deck Health tab, no calibration studies
  await visitHop('/roles/cards');
  await expect(page.getByRole('heading', { level: 1, name: 'Role Cards (120)' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Deck Health', exact: true })).toHaveCount(0);
  await expect(
    page.getByRole('heading', { level: 2, name: 'Role Calibration Studies' }),
  ).toHaveCount(0);

  // Roles -> Deck Health: Deck Health + Role Calibration Studies live ONLY here
  await visitHop('/roles/health');
  await expect(page.getByRole('heading', { level: 1, name: 'Deck Health' })).toBeVisible();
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

  // Style -> Overview: 16 powers (no metadata text), 8 cards, Card Legibility & Contrast
  await visitHop('/style/overview');
  await expect(page.getByRole('heading', { level: 1, name: 'Style Overview' })).toBeVisible();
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
  await expect(page.locator('button[aria-label*="option #"][aria-pressed="true"]')).toHaveCount(1);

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

  await visitHop('/');

  // Verify bare parent routes redirect cleanly instead of rendering empty <main>
  await page.goto('/roles');
  await expect(page).toHaveURL(/\/roles\/cards$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Role Cards (120)' })).toBeVisible();

  await page.goto('/style');
  await expect(page).toHaveURL(/\/style\/overview$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Style Overview' })).toBeVisible();

  inv.assertClean();
});
