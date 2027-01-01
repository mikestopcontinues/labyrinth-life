import { createGame, type EdgeIdx } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { toHandPlayerView } from '../controllers/tableSessionAdapter';
import { createMountRegistry } from '../test/mount';
import FloatingHandDock from './FloatingHandDock.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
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
    const player = toHandPlayerView(state.players[0]);
    let selectedId = $state<number | null>(player.hand[0] ?? null);
    let rotation = $state<EdgeIdx>(0);
    const onRotate = vi.fn((delta: -1 | 1) => {
      rotation = ((rotation + delta + 6) % 6) as EdgeIdx;
    });
    const onInspect = vi.fn();

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        player,
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        get selectedRotation() {
          return rotation;
        },
        interactionResetKey: 's1|1|0|play-card',
        canLift: true,
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate,
        onInspectCard: onInspect,
      },
    });
    flushSync();
    registry.track(instance, host);

    const fan = () => host.querySelector<HTMLElement>('section[aria-label="Mike\'s Hand"]');
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));

    fan()?.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();

    expect(fan()?.dataset.handCount).toBe(String(player.hand.length - 1));
    const liftedRegion = host.querySelector<HTMLElement>('[aria-label^="Selected card:"]');
    expect(liftedRegion).not.toBeNull();

    host
      .querySelector<HTMLButtonElement>('button[aria-label="Rotate selected card clockwise"]')
      ?.click();
    flushSync();
    expect(onRotate).toHaveBeenCalledTimes(1);
    expect(onRotate).toHaveBeenCalledWith(1);
    expect((() => rotation)()).toBe(1);
    expect(liftedRegion?.innerHTML).toContain('--lifted-rot: 60deg');

    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flushSync();

    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(fan()?.dataset.handCount).toBe(String(player.hand.length));
    expect((() => rotation)()).toBe(1);
    const chip = host.querySelector<HTMLElement>('[aria-label="Selected card ready to place"]');
    expect(chip).not.toBeNull();

    chip?.querySelector<HTMLButtonElement>('button')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();

    host.querySelector<HTMLButtonElement>('button[aria-label="Return card to hand"]')?.click();
    flushSync();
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
    const basePlayer = toHandPlayerView(state.players[0]);
    let hand = $state.raw<readonly number[]>(basePlayer.hand);
    let selectedId = $state<number | null>(basePlayer.hand[0] ?? null);

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        get player() {
          return { ...basePlayer, hand };
        },
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        selectedRotation: 0,
        interactionResetKey: 's1|1|0|play-card',
        canLift: true,
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate: vi.fn(),
        onInspectCard: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();

    const remaining = basePlayer.hand.slice(1);
    hand = remaining;
    selectedId = remaining[0] ?? null;
    flushSync();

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
    const player = toHandPlayerView(state.players[0]);
    let canLift = $state(true);
    let resetKey = $state('0|seed-a|1|0|play-card');
    let selectedId = $state<number | null>(player.hand[0] ?? null);

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        player,
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        selectedRotation: 0,
        get interactionResetKey() {
          return resetKey;
        },
        get canLift() {
          return canLift;
        },
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate: vi.fn(),
        onInspectCard: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    canLift = false;
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();

    canLift = true;
    flushSync();
    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();

    resetKey = '1|seed-b|0|0|setup-goal';
    flushSync();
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
    const player = toHandPlayerView(state.players[0]);
    let selectedId = $state<number | null>(player.hand[0] ?? null);
    const onRotate = vi.fn();
    const siblingListener = vi.fn();
    window.addEventListener('keydown', siblingListener);
    registry.trackCleanup(() => window.removeEventListener('keydown', siblingListener));

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        player,
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        selectedRotation: 0,
        interactionResetKey: 's1|1|0|play-card',
        canLift: true,
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate,
        onInspectCard: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();

    const metaR = new KeyboardEvent('keydown', { key: 'r', metaKey: true, cancelable: true });
    window.dispatchEvent(metaR);
    expect(metaR.defaultPrevented).toBe(false);
    expect(onRotate).not.toHaveBeenCalled();

    const ctrlR = new KeyboardEvent('keydown', { key: 'r', ctrlKey: true, cancelable: true });
    window.dispatchEvent(ctrlR);
    expect(ctrlR.defaultPrevented).toBe(false);
    expect(onRotate).not.toHaveBeenCalled();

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

    const keyEsc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
    window.dispatchEvent(keyEsc);
    flushSync();
    expect(keyEsc.defaultPrevented).toBe(true);
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(siblingListener).not.toHaveBeenCalled();

    // When a dialog or menu is open, Escape must bubble through instead of being trapped by the hand dock
    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    for (const role of ['dialog', 'menu'] as const) {
      const overlay = document.createElement('div');
      overlay.setAttribute('role', role);
      document.body.appendChild(overlay);
      try {
        siblingListener.mockClear();
        const modalEsc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
        window.dispatchEvent(modalEsc);
        flushSync();
        expect(modalEsc.defaultPrevented).toBe(false);
        expect(siblingListener).toHaveBeenCalledTimes(1);
        expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
      } finally {
        overlay.remove();
      }
    }
  });

  it('keeps lifted card open when tapping its hex body at 60deg rotation, docks on backdrop click, and allows Place on Maze', () => {
    const state = createGame({
      seed: 'hand-dock-hit-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]);
    let selectedId = $state<number | null>(player.hand[0] ?? null);
    let rotation = $state<EdgeIdx>(1);

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        player,
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        get selectedRotation() {
          return rotation;
        },
        interactionResetKey: 's1|1|0|play-card',
        canLift: true,
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate: (delta: -1 | 1) => {
          rotation = ((rotation + delta + 6) % 6) as EdgeIdx;
        },
        onInspectCard: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();

    const liftedRegion = host.querySelector<HTMLElement>('[aria-label^="Selected card:"]');
    expect(liftedRegion).not.toBeNull();
    expect(liftedRegion?.innerHTML).toContain('--lifted-rot: 60deg');

    const cardBody = host.querySelector<SVGPathElement>('[data-lifted-card-body="true"]');
    expect(cardBody).not.toBeNull();
    cardBody?.dispatchEvent(new Event('pointerdown', { bubbles: true, cancelable: true }));
    cardBody?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).toBeNull();

    liftedRegion?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    const chip = host.querySelector<HTMLElement>('[aria-label="Selected card ready to place"]');
    expect(chip).not.toBeNull();

    chip?.querySelector<HTMLButtonElement>('button')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();
    host.querySelector<HTMLButtonElement>('button[aria-label="Place on Maze"]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).toBeNull();
    expect(host.querySelector('[aria-label="Selected card ready to place"]')).not.toBeNull();
    expect((() => rotation)()).toBe(1);
  });

  it('yields Escape and Q/E/R shortcuts when an overlay drawer is open over a lifted card', () => {
    const state = createGame({
      seed: 'hand-dock-overlay-guard',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#0f9aa8' },
      ],
    });
    const player = toHandPlayerView(state.players[0]);
    let selectedId = $state<number | null>(player.hand[0] ?? null);
    let rotation = $state<EdgeIdx>(0);
    const onRotate = vi.fn((delta: -1 | 1) => {
      rotation = ((rotation + delta + 6) % 6) as EdgeIdx;
    });

    const host = registry.mountHost();
    const instance = mount(FloatingHandDock, {
      target: host,
      props: {
        player,
        cardsById: state.cardsById,
        get selectedHandCardId() {
          return selectedId;
        },
        get selectedRotation() {
          return rotation;
        },
        interactionResetKey: 's1|1|0|play-card',
        canLift: true,
        elevated: false,
        isReplayMode: false,
        blurbOverrides: {},
        onSelectHandCard: (id: number) => {
          selectedId = id;
        },
        onRotate,
        onInspectCard: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    host.querySelector<HTMLButtonElement>('button[aria-pressed]')?.click();
    flushSync();
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();

    // Simulate an open drawer carrying `data-playtest-overlay="true"`.
    const drawer = document.createElement('aside');
    drawer.setAttribute('data-playtest-overlay', 'true');
    host.appendChild(drawer);

    const escEvent = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    });
    window.dispatchEvent(escEvent);
    expect(escEvent.defaultPrevented).toBe(false);
    expect(host.querySelector('[aria-label^="Selected card:"]')).not.toBeNull();

    const rotEvent = new KeyboardEvent('keydown', { key: 'e', bubbles: true, cancelable: true });
    window.dispatchEvent(rotEvent);
    expect(rotEvent.defaultPrevented).toBe(false);
    expect(onRotate).not.toHaveBeenCalled();

    // Removing the drawer restores Escape & Q/E/R handling on the lifted card.
    drawer.remove();
    const rotAfter = new KeyboardEvent('keydown', { key: 'e', bubbles: true, cancelable: true });
    window.dispatchEvent(rotAfter);
    expect(rotAfter.defaultPrevented).toBe(true);
    expect(onRotate).toHaveBeenCalledTimes(1);
  });
});
