import { expect, type Page } from '@playwright/test';

const FORBIDDEN_SOLID_DIAGNOSTICS = new Set([
  'UNSTABLE_LIST_IDENTITY',
  'REACTIVITY_HALTED',
  'STRICT_READ_UNTRACKED',
  'UNTRACKED_READ_AFTER_AWAIT',
  'IMMUTABLE_UPDATE_IN_STORE',
  'CAUGHT_REACTIVE_READ',
  'LOADING_ON_OUTSIDE_HOLD',
  'SERVER_WRITE',
  'NO_OWNER_CLEANUP',
  'INVALID_HTML_NESTING',
  'REACTIVE_WRITE_IN_OWNED_SCOPE',
]);

export interface PageInvariantTracker {
  readonly consoleErrors: string[];
  readonly pageErrors: string[];
  readonly solidDiagnostics: string[];
  assertClean(): void;
}

/**
 * Attaches strict browser runtime checks to a Playwright page:
 * fails on any console error, uncaught page error, or app-owned Solid 2.0 reactivity diagnostic.
 * Upstream library diagnostics (`RUN_WITH_ANCESTOR_OWNER` inside `@solidjs/router`, and
 * `EFFECT_RELAY_TEAR` inside `@kobalte/core` Tabs `DomCollectionProvider`) are explicitly scoped out.
 */
export function trackPageInvariants(page: Page): PageInvariantTracker {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const solidDiagnostics: string[] = [];

  page.on('console', (msg) => {
    const text = msg.text();
    if (msg.type() === 'error') {
      consoleErrors.push(text);
      return;
    }
    if (msg.type() === 'warning') {
      const code = /\[([A-Z0-9_]+)\]/.exec(text)?.[1];
      if (!code) return;
      if (FORBIDDEN_SOLID_DIAGNOSTICS.has(code)) {
        solidDiagnostics.push(`[${code}] ${text.split('\n')[0] ?? ''}`);
        return;
      }
      if (code === 'EFFECT_RELAY_TEAR' && !text.includes('DomCollectionProvider')) {
        solidDiagnostics.push(`[${code}] ${text.split('\n')[0] ?? ''}`);
      }
    }
  });

  page.on('pageerror', (err) => {
    pageErrors.push(err.message);
  });

  return {
    consoleErrors,
    pageErrors,
    solidDiagnostics,
    assertClean() {
      expect(consoleErrors, 'Unexpected console.error messages').toEqual([]);
      expect(pageErrors, 'Unexpected uncaught page errors').toEqual([]);
      expect(solidDiagnostics, 'Forbidden Solid 2.0 reactivity diagnostics').toEqual([]);
    },
  };
}
