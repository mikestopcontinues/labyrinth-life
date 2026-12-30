import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AiSpeed } from '../search';
import { TableMenuBar } from './TableMenuBar';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof TableMenuBar>) {
  const host = document.createElement('div');
  document.body.append(host);
  const dispose = render(view, host);
  disposers.push(() => {
    dispose();
    host.remove();
  });
  return host;
}

afterEach(() => {
  while (disposers.length > 0) {
    disposers.pop()?.();
  }
});

describe('TableMenuBar', () => {
  it('wires undo disabled state, history drawer badge/pressed state, and action callbacks', () => {
    Element.prototype.scrollIntoView = vi.fn();
    window.scrollTo = vi.fn();

    const onUndo = vi.fn();
    const onToggleHistory = vi.fn();
    const onChangeAiSpeed = vi.fn();
    const onToggleHighlightGoals = vi.fn();
    const onOpenHowToPlay = vi.fn();
    const onOpenFeedback = vi.fn();
    const onToggleRulesDrawer = vi.fn();

    const [canUndo, setCanUndo] = createSignal(false);
    const [historyOpen, setHistoryOpen] = createSignal(false);
    const [rulesOpen, setRulesOpen] = createSignal(false);
    const [historyCount, setHistoryCount] = createSignal(0);
    const [aiSpeed] = createSignal<AiSpeed>('normal');

    const host = mount(() => (
      <TableMenuBar
        canUndo={canUndo()}
        historyOpen={historyOpen()}
        historyCount={historyCount()}
        aiSpeed={aiSpeed()}
        highlightGoalMatches={true}
        settingsHref="/settings?kit=kit1"
        homeHref="/"
        activeRulesSummary="Kit 1 · Choice"
        activeRuleDiffCount={2}
        rulesDrawerOpen={rulesOpen()}
        onToggleRulesDrawer={() => {
          onToggleRulesDrawer();
          setRulesOpen((prev) => !prev);
        }}
        onUndo={onUndo}
        onToggleHistory={() => {
          onToggleHistory();
          setHistoryOpen((prev) => !prev);
        }}
        onChangeAiSpeed={onChangeAiSpeed}
        onToggleHighlightGoals={onToggleHighlightGoals}
        onOpenHowToPlay={onOpenHowToPlay}
        onOpenFeedback={onOpenFeedback}
      />
    ));

    const undoBtn = host.querySelector<HTMLButtonElement>('button[aria-label="Undo"]');
    const historyBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Toggle history drawer"]',
    );
    expect(undoBtn?.disabled).toBe(true);
    expect(historyBtn?.getAttribute('aria-pressed')).toBe('false');
    expect(historyBtn?.textContent?.trim()).toBe('');

    setCanUndo(true);
    setHistoryCount(4);
    flush();

    expect(undoBtn?.disabled).toBe(false);
    undoBtn?.click();
    expect(onUndo).toHaveBeenCalledTimes(1);

    expect(historyBtn?.textContent?.trim()).toBe('4');
    historyBtn?.click();
    flush();
    expect(onToggleHistory).toHaveBeenCalledTimes(1);
    expect(historyBtn?.getAttribute('aria-pressed')).toBe('true');

    const rulesBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Toggle active rules drawer"]',
    );
    expect(rulesBtn?.textContent).toContain('2 tweaks');
    expect(rulesBtn?.getAttribute('aria-pressed')).toBe('false');
    rulesBtn?.click();
    flush();
    expect(onToggleRulesDrawer).toHaveBeenCalledTimes(1);
    expect(rulesBtn?.getAttribute('aria-pressed')).toBe('true');

    // Open dropdown menu trigger and inspect controls
    const menuTrigger = host.querySelector<HTMLButtonElement>('button[aria-label="Game menu"]');
    expect(menuTrigger).not.toBeNull();
    menuTrigger?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    flush();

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
    expect(onOpenFeedback).toHaveBeenCalledTimes(1);
  });
});
