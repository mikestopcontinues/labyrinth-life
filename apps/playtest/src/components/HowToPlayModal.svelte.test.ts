import { createRuleset } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMountRegistry } from '../test/mount';
import HowToPlayModal from './HowToPlayModal.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('HowToPlayModal', () => {
  it('renders Open Table v13 rules copy tailored to draw2-pick1 goalSwap and closes via Got it', () => {
    window.scrollTo = vi.fn();
    const onClose = vi.fn();
    const ruleset = createRuleset({
      board: 'open',
      goalSwap: 'draw2-pick1',
    });

    const host = registry.mountHost();
    const instance = mount(HowToPlayModal, {
      target: host,
      props: {
        ruleset,
        targetPoints: 18,
        onClose,
      },
    });
    flushSync();
    registry.track(instance, host);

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

    const host1 = registry.mountHost();
    const inst1 = mount(HowToPlayModal, {
      target: host1,
      props: { ruleset, onClose },
    });
    flushSync();
    registry.track(inst1, host1);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog?.textContent).toContain('Playmat 18 Loops · v13 Rules');
    expect(dialog?.textContent).toContain('swap blindly for the top card of the deck');
    expect(dialog?.textContent).toContain('24 points');

    const closeBtn = document.querySelector<HTMLButtonElement>('button[aria-label="Close"]');
    expect(closeBtn).not.toBeNull();
    closeBtn?.click();
    expect(onClose).toHaveBeenCalledTimes(1);

    const draw1 = createRuleset({ goalSwap: 'draw1-pick-hand' });
    const host2 = registry.mountHost();
    const inst2 = mount(HowToPlayModal, {
      target: host2,
      props: { ruleset: draw1, targetPoints: 20, onClose: vi.fn() },
    });
    flushSync();
    registry.track(inst2, host2);
    expect(document.body.textContent).toContain('promote any hand card as your new Goal');
  });

  it('renders keep-goal-hand Void swap copy without claiming a draw or discard', () => {
    const keepGoal = createRuleset({ goalSwap: 'keep-goal-hand' });
    const host = registry.mountHost();
    const inst = mount(HowToPlayModal, {
      target: host,
      props: { ruleset: keepGoal, targetPoints: 20, onClose: vi.fn() },
    });
    flushSync();
    registry.track(inst, host);

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    const step3Text =
      [...(dialog?.querySelectorAll('section') ?? [])].find((sec) =>
        sec.textContent?.includes('Movement, scoring & hazards'),
      )?.textContent ?? '';
    expect(step3Text).toContain(
      'take your current Goal into your hand and pick a different hand card as your new Goal',
    );
    expect(step3Text.toLowerCase()).not.toContain('draw');
    expect(step3Text.toLowerCase()).not.toContain('discard');
  });
});
