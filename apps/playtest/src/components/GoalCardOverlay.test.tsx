import { createGame } from '@lablife/engine';
import { render } from '@solidjs/web';
import { createSignal, flush, Show } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { GoalCardOverlay } from './GoalCardOverlay';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof Show>) {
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

describe('GoalCardOverlay (Kobalte Dialog)', () => {
  it('mounts as an accessible modal dialog, closes on Escape, and restores focus to the trigger', async () => {
    window.scrollTo = vi.fn();
    const state = createGame({
      seed: 'goal-overlay-dialog-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const basePlayer = state.players[0]!;
    const card = state.cardsById[basePlayer.hand[0]!]!;
    const player = { ...basePlayer, goalCardId: card.id };
    const [open, setOpen] = createSignal(false);

    const host = mount(() => (
      <div>
        <button type="button" data-trigger="true" onClick={() => setOpen(true)}>
          Open Goal
        </button>
        <Show when={open()}>
          <GoalCardOverlay
            player={player}
            card={card}
            targetPoints={state.targetPoints}
            ruleset={state.ruleset}
            titleOverrides={{}}
            blurbOverrides={{}}
            onClose={() => setOpen(false)}
          />
        </Show>
      </div>
    ));

    const trigger = host.querySelector<HTMLButtonElement>('[data-trigger="true"]')!;
    trigger.focus();
    trigger.click();
    flush();

    const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
    expect(dialog).not.toBeNull();
    expect(dialog?.getAttribute('aria-label')).toContain("Mike's Goal card:");
    expect(dialog?.textContent).toContain(`${String(player.score)}/${String(state.targetPoints)}`);
    expect(dialog?.querySelector('button[aria-label="Close goal card"]')).not.toBeNull();

    // Close via Escape on the dialog and verify focus restores to trigger
    dialog?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flush();
    await vi.waitFor(() => {
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(trigger);
    });
  });
});
