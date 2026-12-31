import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AiSpeed } from '../search';
import { createMountRegistry } from '../test/mount';
import TableMenuBar from './TableMenuBar.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('TableMenuBar', () => {
  it('wires undo disabled state, history drawer badge/pressed state, and action callbacks', async () => {
    Element.prototype.scrollIntoView = vi.fn();
    window.scrollTo = vi.fn();

    const onUndo = vi.fn();
    const onToggleHistory = vi.fn();
    const onChangeAiSpeed = vi.fn();
    const onToggleHighlightGoals = vi.fn();
    const onOpenHowToPlay = vi.fn();
    const onOpenFeedback = vi.fn();
    const onToggleRulesDrawer = vi.fn();

    let canUndo = $state(false);
    let historyOpen = $state(false);
    let rulesOpen = $state(false);
    let historyCount = $state(0);
    const aiSpeed: AiSpeed = 'normal';

    const host = registry.mountHost();
    const instance = mount(TableMenuBar, {
      target: host,
      props: {
        get canUndo() {
          return canUndo;
        },
        get historyOpen() {
          return historyOpen;
        },
        get historyCount() {
          return historyCount;
        },
        aiSpeed,
        highlightGoalMatches: true,
        settingsHref: '/settings?kit=kit1',
        homeHref: '/',
        activeRulesSummary: 'Kit 1 · Choice',
        activeRuleDiffCount: 2,
        get rulesDrawerOpen() {
          return rulesOpen;
        },
        onToggleRulesDrawer: () => {
          onToggleRulesDrawer();
          rulesOpen = !rulesOpen;
        },
        onUndo,
        onToggleHistory: () => {
          onToggleHistory();
          historyOpen = !historyOpen;
        },
        onChangeAiSpeed,
        onToggleHighlightGoals,
        onOpenHowToPlay,
        onOpenFeedback,
      },
    });
    flushSync();
    registry.track(instance, host);

    const undoBtn = host.querySelector<HTMLButtonElement>('button[aria-label="Undo"]');
    const historyBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Toggle history drawer"]',
    );
    expect(undoBtn?.disabled).toBe(true);
    expect(historyBtn?.getAttribute('aria-pressed')).toBe('false');
    expect(historyBtn?.textContent?.trim()).toBe('');

    canUndo = true;
    historyCount = 4;
    flushSync();

    expect(undoBtn?.disabled).toBe(false);
    undoBtn?.click();
    expect(onUndo).toHaveBeenCalledTimes(1);

    expect(historyBtn?.textContent?.trim()).toBe('4');
    historyBtn?.click();
    flushSync();
    expect(onToggleHistory).toHaveBeenCalledTimes(1);
    expect(historyBtn?.getAttribute('aria-pressed')).toBe('true');

    const rulesBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label*="toggle active rules drawer"]',
    );
    expect(rulesBtn?.textContent).toContain('2 tweaks');
    expect(rulesBtn?.getAttribute('aria-pressed')).toBe('false');
    rulesBtn?.click();
    flushSync();
    expect(onToggleRulesDrawer).toHaveBeenCalledTimes(1);
    expect(rulesBtn?.getAttribute('aria-pressed')).toBe('true');

    const menuTrigger = host.querySelector<HTMLButtonElement>('button[aria-label="Game menu"]');
    expect(menuTrigger).not.toBeNull();
    menuTrigger?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    flushSync();

    const menu = document.querySelector<HTMLElement>('[role="menu"]');
    expect(menu).not.toBeNull();
    expect(menu?.textContent).toContain('Kit 1 · Choice');

    const fastBtn = [...document.querySelectorAll('button')].find(
      (btn) => btn.textContent?.trim() === 'Fast',
    );
    fastBtn?.click();
    expect(onChangeAiSpeed).toHaveBeenCalledWith('fast');

    const settingsLink = document.querySelector<HTMLAnchorElement>('a[href="/settings?kit=kit1"]');
    const homeLink = document.querySelector<HTMLAnchorElement>('a[href="/"]');
    expect(settingsLink?.textContent).toContain('Rules & New Game');
    expect(homeLink?.textContent).toContain('Title Screen');

    const rateItem = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (item) => item.textContent?.trim() === 'Rate Match',
    );
    expect(rateItem).toBeDefined();
    rateItem?.click();
    await vi.waitFor(() => {
      expect(onOpenFeedback).toHaveBeenCalledTimes(1);
    });
  });
});
