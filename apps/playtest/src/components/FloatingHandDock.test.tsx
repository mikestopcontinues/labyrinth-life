import { createGame } from '@lablife/engine';
import { render } from '@solidjs/web';
import { createSignal, flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { toHandPlayerView } from '../controllers/tableSessionAdapter';
import { FloatingHandDock } from './FloatingHandDock';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof FloatingHandDock>) {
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

describe('FloatingHandDock lifted selected card', () => {
  it('lifts selected card out of the hand lineup, rotates, docks for placement, reopens, and returns to hand', () => {
    const state = createGame({
      seed: 'hand-dock-lift-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]!);
    const [selectedId, setSelectedId] = createSignal<number | null>(player.hand[0] ?? null);
    const onInspect = vi.fn();

    const host = mount(() => (
      <FloatingHandDock
        player={player}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onInspectCard={onInspect}
      />
    ));

    const fan = () => host.querySelector<HTMLElement>('section[aria-label="Mike\'s Hand"]');
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));

    // Clicking a card removes it from the hand fan and lifts it into the focal preview stage
    const firstHandBtn = fan()?.querySelector<HTMLButtonElement>('button');
    firstHandBtn?.click();
    flush();

    expect(fan()?.dataset.handCount).toBe(String(player.hand.length - 1));
    const liftedRegion = host.querySelector<HTMLElement>('[aria-label^="Selected card:"]');
    expect(liftedRegion).not.toBeNull();

    // Rotate clockwise updates rotation CSS variable on lifted card
    const rotCw = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Rotate selected card clockwise"]',
    );
    rotCw?.click();
    flush();
    expect(liftedRegion?.innerHTML).toContain('--lifted-rot: 60deg');

    // "Place on Maze" docks preview to compact chip while keeping maze unobstructed & card selected
    const placeBtn = host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]');
    placeBtn?.click();
    flush();

    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));
    const chip = host.querySelector<HTMLElement>('[aria-label="Selected card ready to place"]');
    expect(chip).not.toBeNull();

    // Reopen lifted preview from compact chip, then return cleanly to hand
    chip?.querySelector<HTMLButtonElement>('button')?.click();
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();

    host.querySelector<HTMLButtonElement>('button[aria-label="Return card to hand"]')?.click();
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).toBeNull();
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));
  });
});
