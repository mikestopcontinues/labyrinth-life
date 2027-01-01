import { expect, type Page } from '@playwright/test';

export interface PageInvariantTracker {
  readonly consoleErrors: string[];
  readonly pageErrors: string[];
  readonly svelteWarnings: string[];
  assertClean(): void;
}

/**
 * Attaches strict browser runtime checks to a Playwright page:
 * fails on any console error, uncaught page error, or Svelte 5 runtime warning.
 */
export function trackPageInvariants(page: Page): PageInvariantTracker {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const svelteWarnings: string[] = [];

  page.on('console', (msg) => {
    const text = msg.text();
    if (msg.type() === 'error') {
      consoleErrors.push(text);
      return;
    }
    if (msg.type() === 'warning' && (text.includes('[svelte]') || text.includes('svelte.dev/e/'))) {
      svelteWarnings.push(text.split('\n')[0] ?? text);
    }
  });

  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  return {
    consoleErrors,
    pageErrors,
    svelteWarnings,
    assertClean() {
      expect(consoleErrors, 'Unexpected console.error messages').toEqual([]);
      expect(pageErrors, 'Unexpected uncaught page errors').toEqual([]);
      expect(svelteWarnings, 'Unexpected Svelte 5 runtime warnings').toEqual([]);
    },
  };
}
