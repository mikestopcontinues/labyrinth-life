import { createRuleset } from '@lablife/engine';
import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import HowToPlayModal from './HowToPlayModal';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof HowToPlayModal>) {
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

describe('HowToPlayModal', () => {
  it('renders turn-order and scoring copy tailored to the active ruleset and closes via Got it', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const ruleset = createRuleset({
      name: 'Choice Primer Rules',
      turnOrderMode: 'choice-per-turn',
      matchPoints: 3,
      mismatchPoints: -1,
      deadEndPenalty: -1,
      voidPoints: -1,
      voidBehavior: 'optional-swap',
    });

    mount(() => <HowToPlayModal ruleset={ruleset} targetPoints={18} onClose={onClose} />);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('How to Play');
    expect(dialog?.textContent).toContain('Choice Primer Rules');
    expect(dialog?.textContent).toContain('choose whether to Move first or Play a Card first');
    expect(dialog?.textContent).toContain('+3');
    expect(dialog?.textContent).toContain('non-match -1');
    expect(dialog?.textContent).toContain('optionally swap your Goal');
    expect(dialog?.textContent).toContain('18 points');

    const gotItBtn = [...document.querySelectorAll('button')].find(
      (btn) => btn.textContent?.trim() === 'Got it',
    );
    expect(gotItBtn).toBeDefined();
    gotItBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('renders play-then-move and keep-goal variants and closes via dialog close button', () => {
    const onClose = vi.fn();
    const ruleset = createRuleset({
      turnOrderMode: 'play-then-move',
      mismatchPoints: 0,
      voidBehavior: 'keep-goal',
    });

    mount(() => <HowToPlayModal ruleset={ruleset} onClose={onClose} />);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog?.textContent).toContain('place a card and use one of its powers first');
    expect(dialog?.textContent).toContain('reorient while keeping your Goal');
    expect(dialog?.textContent).toContain('20 points');

    const closeBtn = document.querySelector<HTMLButtonElement>('button[aria-label="Close"]');
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
