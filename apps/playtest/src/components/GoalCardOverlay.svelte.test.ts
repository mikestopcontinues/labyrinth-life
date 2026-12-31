import { createGame } from '@lablife/engine';
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMountRegistry } from '../test/mount';
import GoalCardOverlay from './GoalCardOverlay.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('GoalCardOverlay (bits-ui Dialog)', () => {
  it('mounts as an accessible modal dialog, closes on Escape, and restores focus to the trigger', async () => {
    window.scrollTo = vi.fn();
    const state = createGame({
      seed: 'goal-overlay-dialog-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const basePlayer = state.players[0];
    const card = state.cardsById[basePlayer.hand[0]];
    const player = { ...basePlayer, goalCardId: card.id };

    const host = registry.mountHost();
    const trigger = document.createElement('button');
    trigger.type = 'button';
    trigger.dataset.trigger = 'true';
    trigger.textContent = 'Open Goal';
    const slot = document.createElement('div');
    host.append(trigger, slot);

    let overlayInstance: Record<string, unknown> | null = null;
    const closeOverlay = () => {
      if (!overlayInstance) return;
      const inst = overlayInstance;
      overlayInstance = null;
      void unmount(inst);
    };
    trigger.addEventListener('click', () => {
      if (overlayInstance) return;
      overlayInstance = mount(GoalCardOverlay, {
        target: slot,
        props: {
          player,
          card,
          targetPoints: state.targetPoints,
          ruleset: state.ruleset,
          titleOverrides: {},
          blurbOverrides: {},
          onClose: closeOverlay,
        },
      });
      flushSync();
    });
    registry.trackCleanup(() => {
      closeOverlay();
      host.remove();
    });

    trigger.focus();
    trigger.click();
    flushSync();

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.getAttribute('aria-label')).toContain("Mike's Goal card:");
    expect(dialog?.textContent).toContain(`${String(player.score)}/${String(state.targetPoints)}`);
    expect(dialog?.querySelector('button[aria-label="Close goal card"]')).not.toBeNull();

    dialog?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flushSync();
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(trigger);
    });
  });
});
