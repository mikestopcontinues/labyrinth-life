import { AxeBuilder } from '@axe-core/playwright';
import { expect, type Page } from '@playwright/test';

/**
 * Waits for finite animations only (skipping infinite CSS pulses / dashed loops)
 * and asserts zero WCAG 2.1 A/AA violations via @axe-core/playwright.
 */
export async function expectNoAxeViolations(page: Page, contextLabel: string): Promise<void> {
  await page.evaluate(async () => {
    const finite = document
      .getAnimations()
      .filter((a) => a.effect?.getComputedTiming().iterations !== Infinity);
    await Promise.all(finite.map((a) => a.finished.catch(() => {})));
  });

  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
    .analyze();

  const summary = results.violations.map((v) => ({
    id: v.id,
    impact: v.impact,
    help: v.help,
    nodes: v.nodes.map((n) => ({ target: n.target, summary: n.failureSummary })),
  }));

  expect(
    summary,
    `Axe violations on ${contextLabel}:\n${JSON.stringify(summary, null, 2)}`,
  ).toEqual([]);
}
