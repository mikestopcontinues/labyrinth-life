import { createGame, type EdgeIdx } from '@lablife/engine';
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
  it('lifts selected card out of the hand lineup, drives real rotation, docks for placement, reopens, and returns to hand', () => {
    const state = createGame({
      seed: 'hand-dock-lift-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]!);
    const [selectedId, setSelectedId] = createSignal<number | null>(player.hand[0] ?? null);
    const [rotation, setRotation] = createSignal<EdgeIdx>(0);
    const onRotate = vi.fn((delta: -1 | 1) => {
      setRotation((prev) => ((prev + delta + 6) % 6) as EdgeIdx);
    });
    const onInspect = vi.fn();

    const host = mount(() => (
      <FloatingHandDock
        player={player}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        selectedRotation={rotation()}
        interactionResetKey="s1|1|0|play-card"
        canLift={true}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onRotate={onRotate}
        onInspectCard={onInspect}
      />
    ));

    const fan = () => host.querySelector<HTMLElement>('section[aria-label="Mike\'s Hand"]');
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));

    // Clicking a card removes it from the hand fan and lifts it into the focal preview stage
    fan()?.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();

    expect(fan()?.dataset.handCount).toBe(String(player.hand.length - 1));
    const liftedRegion = host.querySelector<HTMLElement>('[aria-label^="Selected card:"]');
    expect(liftedRegion).not.toBeNull();

    // Rotate clockwise invokes real onRotate and reflects updated controlled selectedRotation
    host
      .querySelector<HTMLButtonElement>('button[aria-label="Rotate selected card clockwise"]')
      ?.click();
    flush();
    expect(onRotate).toHaveBeenCalledTimes(1);
    expect(onRotate).toHaveBeenCalledWith(1);
    expect(rotation()).toBe(1);
    expect(liftedRegion?.innerHTML).toContain('--lifted-rot: 60deg');

    // "Place on Maze" docks preview to compact chip while keeping card selected & rotated
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flush();

    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));
    expect(rotation()).toBe(1);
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

  it('clears docked chip when played card leaves hand and auto-selection shifts to hand[0]', () => {
    const state = createGame({
      seed: 'hand-dock-ghost-chip-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const basePlayer = toHandPlayerView(state.players[0]!);
    const [hand, setHand] = createSignal<readonly number[]>(basePlayer.hand);
    const [selectedId, setSelectedId] = createSignal<number | null>(basePlayer.hand[0] ?? null);

    const host = mount(() => (
      <FloatingHandDock
        player={{ ...basePlayer, hand: hand() }}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        selectedRotation={0}
        interactionResetKey="s1|1|0|play-card"
        canLift={true}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onRotate={vi.fn()}
        onInspectCard={vi.fn()}
      />
    ));

    // Lift and dock card[0]
    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flush();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();

    // Simulate playing card[0] so hand[0] auto-selects the next card
    const remaining = basePlayer.hand.slice(1);
    setHand(remaining);
    setSelectedId(remaining[0] ?? null);
    flush();

    expect(host.querySelector('[aria-label="Selected card ready to place"]')).toBeNull();
  });

  it('clears lifted and docked preview when turn passes to opponent or match resets', () => {
    const state = createGame({
      seed: 'hand-dock-reset-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]!);
    const [canLift, setCanLift] = createSignal(true);
    const [resetKey, setResetKey] = createSignal('0|seed-a|1|0|play-card');
    const [selectedId, setSelectedId] = createSignal<number | null>(player.hand[0] ?? null);

    const host = mount(() => (
      <FloatingHandDock
        player={player}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        selectedRotation={0}
        interactionResetKey={resetKey()}
        canLift={canLift()}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onRotate={vi.fn()}
        onInspectCard={vi.fn()}
      />
    ));

    // Opponent turn dismisses lifted card
    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    setCanLift(false);
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();

    // Re-enter human turn, dock card, then trigger Play Again reset key
    setCanLift(true);
    flush();
    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flush();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();

    setResetKey('1|seed-b|0|0|setup-goal');
    flush();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).toBeNull();
  });

  it('respects modifier reload shortcuts, rotates exactly once on Q/E/R, and stops Escape propagation', () => {
    const state = createGame({
      seed: 'hand-dock-kbd-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]!);
    const [selectedId, setSelectedId] = createSignal<number | null>(player.hand[0] ?? null);
    const onRotate = vi.fn();
    const siblingListener = vi.fn();
    // Register pre-existing bubble-phase page listener BEFORE mounting FloatingHandDock
    window.addEventListener('keydown', siblingListener);
    disposers.push(() => window.removeEventListener('keydown', siblingListener));

    const host = mount(() => (
      <FloatingHandDock
        player={player}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        selectedRotation={0}
        interactionResetKey="s1|1|0|play-card"
        canLift={true}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onRotate={onRotate}
        onInspectCard={vi.fn()}
      />
    ));

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();

    // Cmd+R / Ctrl+R must NEVER be prevented or rotate
    const metaR = new KeyboardEvent('keydown', { key: 'r', metaKey: true, cancelable: true });
    window.dispatchEvent(metaR);
    expect(metaR.defaultPrevented).toBe(false);
    expect(onRotate).not.toHaveBeenCalled();

    const ctrlR = new KeyboardEvent('keydown', { key: 'r', ctrlKey: true, cancelable: true });
    window.dispatchEvent(ctrlR);
    expect(ctrlR.defaultPrevented).toBe(false);
    expect(onRotate).not.toHaveBeenCalled();

    // Single 'e' and 'q' keypresses invoke onRotate once and stop sibling propagation
    siblingListener.mockClear();
    const keyE = new KeyboardEvent('keydown', { key: 'e', cancelable: true });
    window.dispatchEvent(keyE);
    expect(keyE.defaultPrevented).toBe(true);
    expect(onRotate).toHaveBeenCalledTimes(1);
    expect(onRotate).toHaveBeenLastCalledWith(1);
    expect(siblingListener).not.toHaveBeenCalled();

    const keyQ = new KeyboardEvent('keydown', { key: 'q', cancelable: true });
    window.dispatchEvent(keyQ);
    expect(onRotate).toHaveBeenCalledTimes(2);
    expect(onRotate).toHaveBeenLastCalledWith(-1);
    expect(siblingListener).not.toHaveBeenCalled();

    // Escape closes lifted card in capture phase and stops pre-registered page listener
    const keyEsc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
    window.dispatchEvent(keyEsc);
    flush();
    expect(keyEsc.defaultPrevented).toBe(true);
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(siblingListener).not.toHaveBeenCalled();
  });

  it('keeps lifted card open when tapping its hex body at 60deg rotation, docks on backdrop click, and allows Place on Maze', () => {
    const state = createGame({
      seed: 'hand-dock-hit-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]!);
    const [selectedId, setSelectedId] = createSignal<number | null>(player.hand[0] ?? null);
    const [rotation, setRotation] = createSignal<EdgeIdx>(1); // 60deg rotated flat-top hex

    const host = mount(() => (
      <FloatingHandDock
        player={player}
        cardsById={state.cardsById}
        selectedHandCardId={selectedId()}
        selectedRotation={rotation()}
        interactionResetKey="s1|1|0|play-card"
        canLift={true}
        elevated={false}
        isReplayMode={false}
        titleOverrides={{}}
        blurbOverrides={{}}
        onSelectHandCard={(id) => setSelectedId(id)}
        onRotate={(delta) => setRotation((prev) => ((prev + delta + 6) % 6) as EdgeIdx)}
        onInspectCard={vi.fn()}
      />
    ));

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flush();

    const liftedRegion = host.querySelector<HTMLElement>('[aria-label^="Selected card:"]');
    expect(liftedRegion).not.toBeNull();
    expect(liftedRegion?.innerHTML).toContain('--lifted-rot: 60deg');

    // Clicking or pointerdown on the hex body must NOT dock or close the lifted card
    const cardBody = host.querySelector<SVGPathElement>('[data-lifted-card-body="true"]');
    expect(cardBody).not.toBeNull();
    cardBody?.dispatchEvent(new Event('pointerdown', { bubbles: true, cancelable: true }));
    cardBody?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).toBeNull();

    // Clicking the backdrop outside the card docks it cleanly
    liftedRegion?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    const chip = host.querySelector<HTMLElement>('[aria-label="Selected card ready to place"]');
    expect(chip).not.toBeNull();

    // Reopen rotated 60deg and confirm "Place on Maze" still docks with rotation preserved
    chip?.querySelector<HTMLButtonElement>('button')?.click();
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flush();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();
    expect(rotation()).toBe(1);
  });
});
