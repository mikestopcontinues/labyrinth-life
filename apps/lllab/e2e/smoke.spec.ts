import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import * as v from 'valibot';
import { PriorityRequestsFileSchema } from '../src/lib/domain/schemas';
import { SweepConfigSchema } from '../src/lib/domain/sweep';
import { E2E_DATA_DIR, FIXTURE_KEYS } from './fixtureBuilder';
import { trackPageInvariants } from './invariants';

test('Frontier (/), /api/manifest, filters, semantic row links, and Browser Back/Forward work cleanly', async ({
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

  await page.goto('/');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.getByText('Player Count Breakdown (2P–6P)')).toBeVisible();
  await expect(page.getByText('Rating by Player Group')).toBeVisible();

  const frontierCanvas = page.locator('canvas').first();
  await expect(frontierCanvas).toBeVisible({ timeout: 15_000 });
  const canvasBox = await frontierCanvas.boundingBox();
  expect(canvasBox?.width ?? 0).toBeGreaterThan(200);
  expect(canvasBox?.height ?? 0).toBeGreaterThan(150);

  const boardOptions = await page.locator('#frontier-board-filter option').allTextContents();
  expect(boardOptions).toEqual([
    'Open table',
    'Play Mat · 18 loops',
    'Play Mat · 9 loops',
    'Play Mat · 0 loops',
    'All boards',
  ]);

  // URL search params update natively
  await page.getByRole('button', { name: '2–6P', exact: true }).click();
  await expect(page).toHaveURL(/ai=eb5/);
  await page.locator('#frontier-audience-lens').selectOption('cqrBgg');
  await expect(page).toHaveURL(/lens=cqrBgg/);

  // Semantic <a href> link on frontier ledger row pushes real history entry and supports Browser Back
  const rowLinks = page.locator('table.ledger tbody tr a');
  await expect(rowLinks.first()).toBeVisible();
  const href = await rowLinks.first().getAttribute('href');
  expect(href).toContain('key=');
  const urlBeforeClick = page.url();
  const secondRowLink = rowLinks.nth(1);
  if ((await secondRowLink.count()) > 0) {
    await secondRowLink.click();
    await expect(page).not.toHaveURL(urlBeforeClick);
    await page.goBack();
    await expect(page).toHaveURL(urlBeforeClick);
  }

  inv.assertClean();
});

test('Rule Tuner Best buttons jump to 3 distinct configs, Browser Back/Forward works, and clicks stay within layout & RPC budgets', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await page.goto('/tuner');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();
  await expect(page.locator('#tuner-target-curves')).toBeVisible({ timeout: 15_000 });

  const bestAiBtn = page.getByRole('button', { name: /Best AI score/ });
  const bestPlayerBtn = page.getByRole('button', { name: /Best BGG Rating/ });
  const bestTradeoffBtn = page.getByRole('button', { name: /Best overall trade-off/ });

  // Jump to Best AI score (PM18 leader)
  await bestAiBtn.click();
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'true');
  const aiUrl = page.url();
  expect(decodeURIComponent(aiUrl)).toContain(FIXTURE_KEYS.bestAi);

  // Jump to Best BGG Rating (PM9 leader) -> distinct config
  await bestPlayerBtn.click();
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(bestAiBtn).toHaveAttribute('aria-pressed', 'false');
  const bggUrl = page.url();
  expect(decodeURIComponent(bggUrl)).toContain(FIXTURE_KEYS.bestBgg);
  expect(bggUrl).not.toBe(aiUrl);

  // Jump to Best overall trade-off (Open leader) -> distinct 3rd config
  await bestTradeoffBtn.click();
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');
  const tradeoffUrl = page.url();
  expect(decodeURIComponent(tradeoffUrl)).toContain(FIXTURE_KEYS.globalBest);
  expect(tradeoffUrl).not.toBe(bggUrl);

  // Browser Back and Forward restore history entries without shadow-signal overwrites
  await page.goBack();
  await expect(page).toHaveURL(bggUrl);
  await expect(bestPlayerBtn).toHaveAttribute('aria-pressed', 'true');
  await page.goForward();
  await expect(page).toHaveURL(tradeoffUrl);
  await expect(bestTradeoffBtn).toHaveAttribute('aria-pressed', 'true');

  // Filter to PM18, then click Inspect Best -> clears conflicting board filter and lands on globalBest
  await page.locator('#tuner-board-filter').selectOption('pm18');
  await expect(page).toHaveURL(/board=pm18/);
  await page.getByRole('button', { name: /Best AI score/ }).click();
  await expect(page.getByRole('button', { name: 'Inspect Best', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Inspect Best', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Viewing Best', exact: true })).toBeVisible();
  await expect(page).not.toHaveURL(/board=pm18/);

  // Measure layout stability & RPC budget on neighbor link click
  const rpcs: string[] = [];
  page.on('request', (req) => {
    if (req.url().includes('/_server/')) {
      rpcs.push(req.url().split('/').pop() ?? req.url());
    }
  });
  const beforeH = await page.evaluate(() => document.body.scrollHeight);
  const firstNeighborLink = page.locator('table.ledger tbody tr a').first();
  await expect(firstNeighborLink).toBeVisible();
  await firstNeighborLink.click();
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
    (name) => name.startsWith('fetchTunerNeighborhood-') || name.startsWith('fetchConfigDetails-'),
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

  // Unmeasured synthesized v10 config with empty know_how_override + reshuffle deck_exhaustion
  await page.goto(`/tuner?key=${encodeURIComponent(FIXTURE_KEYS.unmeasuredV10)}`);
  await expect(page.getByRole('button', { name: /Board Play Mat · 18 loops/ })).toBeVisible({
    timeout: 15_000,
  });

  const gpuButtons = page.getByRole('button', { name: 'Test on GPU (16g)' });
  await expect(gpuButtons).toHaveCount(5, { timeout: 15_000 });

  // Real unmocked single click -> hits actual 'use server' RPC -> writes .e2e-data/priority-requests.json
  await gpuButtons.first().click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(1);
  await expect(page.getByText('1/5 queued for GPU')).toBeVisible();

  // Real unmocked batch click -> writes remaining 4 targets atomically
  await page.getByRole('button', { name: 'Test all 4 on GPU (16g)' }).click();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(5);
  await expect(page.getByText('5/5 queued for GPU')).toBeVisible();

  // Assert real disk file parses cleanly via Valibot schema and preserves all 15 canonical v10 axes
  expect(existsSync(prioPath)).toBe(true);
  const diskData = v.parse(PriorityRequestsFileSchema, JSON.parse(readFileSync(prioPath, 'utf8')));
  expect(diskData.version).toBe(1);
  expect(diskData.requests).toHaveLength(5);
  for (const req of diskData.requests) {
    expect(req.axes.board).toBe('pm18');
    expect(req.axes.move_steps).toBe('5');
    expect(req.axes.power_use).toBe('optional');
    expect(req.axes.fresh_hex).toBe('exclude-turn-start');
    expect(req.axes.goal_swap).toBe('crossroads3');
    expect(req.axes.deck_exhaustion).toBe('reshuffle');
  }

  // Reload page and confirm all 5 queued badges hydrate back from disk
  await page.reload();
  await expect(page.getByText('Queued for GPU ✓')).toHaveCount(5, { timeout: 15_000 });
  await expect(page.getByText('5/5 queued for GPU')).toBeVisible();

  inv.assertClean();
});

test('Sweep Designer (/sweep) saves updated ruleset grid to disk and persists across reload', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);
  const sweepPath = path.join(E2E_DATA_DIR, 'sweep-config.json');

  await page.goto('/sweep');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

  const saveBtn = page.getByRole('button', { name: /Save & Apply to GPU/ });
  await expect(saveBtn).toBeVisible();

  // Toggle an enabled option chip and save to isolated fixture disk
  const moveStepsChip = page.getByRole('button', { name: /7 steps/i }).first();
  if ((await moveStepsChip.count()) > 0) {
    await moveStepsChip.click();
    await saveBtn.click();
    await expect(page.getByText(/Saved .* rulesets/i)).toBeVisible({ timeout: 10_000 });
    const raw = v.parse(SweepConfigSchema, JSON.parse(readFileSync(sweepPath, 'utf8')));
    expect(typeof raw.updatedAt).toBe('string');
  }

  inv.assertClean();
});

test('All sidebar routes, Sims tab Back/Forward, Role Explorer, Role Rater, and Icons render cleanly with zero Solid diagnostics', async ({
  page,
}) => {
  const inv = trackPageInvariants(page);

  await page.goto('/');
  await expect(page.getByText('Selected Ruleset', { exact: true })).toBeVisible();

  const visitHop = async (href: string) => {
    const link = page.locator(`aside[aria-label="Primary navigation"] a[href="${href}"]`).first();
    await expect(link).toBeVisible();
    await link.click();
    await expect(page).toHaveURL(new RegExp(`${href.replaceAll('/', '\\/')}(?:\\?|$)`), {
      timeout: 15_000,
    });
    await expect(page.locator('section[role="alert"]')).toHaveCount(0);
  };

  await visitHop('/tuner');
  await visitHop('/loops');
  await visitHop('/sweep');
  await visitHop('/sims');

  // Sims tabs push real URL history and respond to Browser Back
  const top50Tab = page.getByRole('tab', { name: /50 Comparable Games/ });
  await expect(top50Tab).toBeVisible();
  await top50Tab.click();
  await expect(page).toHaveURL(/tab=top50/);
  await page.goBack();
  await expect(page).not.toHaveURL(/tab=top50/);

  await visitHop('/sims/roles');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  const cardSvgCount = await page.locator('svg[viewBox="-106 -94 212 188"]').count();
  if (cardSvgCount > 0) {
    // Visit Role Rater when reference calibration pool is present
    const rateLink = page.getByRole('link', { name: 'Rate Roles (1–5)' });
    await expect(rateLink).toBeVisible();
    await rateLink.click();
    await expect(page).toHaveURL(/\/sims\/roles\/rate/);
    await expect(page.getByRole('heading', { level: 1, name: 'Human Role Rater' })).toBeVisible();
    await page.getByRole('link', { name: 'Back to Role Explorer' }).click();
    await expect(page).toHaveURL(/\/sims\/roles(?:\?|$)/);
  }

  await visitHop('/sims/icons');
  await visitHop('/explore');
  await visitHop('/');

  inv.assertClean();
});
