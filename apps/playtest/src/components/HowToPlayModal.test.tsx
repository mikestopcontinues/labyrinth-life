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
  it('renders Open Table v13 rules copy tailored to draw2-pick1 goalSwap and closes via Got it', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const ruleset = createRuleset({
      board: 'open',
      goalSwap: 'draw2-pick1',
    });

    mount(() => <HowToPlayModal ruleset={ruleset} targetPoints={18} onClose={onClose} />);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.textContent).toContain('How to Play');
    expect(dialog?.textContent).toContain('Open Table · v13 Rules');
    expect(dialog?.textContent).toContain('choose whether to Move first or Play a Card first');
    expect(dialog?.textContent).toContain('+3');
    expect(dialog?.textContent).toContain('draw 2 cards, keep 1');
    expect(dialog?.textContent).toContain('18 points');

    const gotItBtn = [...document.querySelectorAll('button')].find(
      (btn) => btn.textContent?.trim() === 'Got it',
    );
    expect(gotItBtn).toBeDefined();
    gotItBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('renders Playmat 18 Loops and blind-top / draw1-pick-hand variants and closes via dialog close button', () => {
    const onClose = vi.fn();
    const ruleset = createRuleset({
      board: 'pm18',
      goalSwap: 'blind-top',
    });

    mount(() => <HowToPlayModal ruleset={ruleset} onClose={onClose} />);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog?.textContent).toContain('Playmat 18 Loops · v13 Rules');
    expect(dialog?.textContent).toContain('swap blindly for the top card of the deck');
    expect(dialog?.textContent).toContain('24 points');

    const closeBtn = document.querySelector<HTMLButtonElement>('button[aria-label="Close"]');
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);

    const draw1 = createRuleset({ goalSwap: 'draw1-pick-hand' });
    mount(() => <HowToPlayModal ruleset={draw1} targetPoints={20} onClose={vi.fn()} />);
    expect(document.body.textContent).toContain('promote any hand card as your new Goal');
  });
});
