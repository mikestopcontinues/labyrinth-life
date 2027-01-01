import { createGame } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMountRegistry } from '../test/mount';
import FloatingScoreStrip from './FloatingScoreStrip.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('FloatingScoreStrip goal power pills', () => {
  it('renders colored 3-letter goal power pills inline for every player and calls onSelectPlayerGoal directly', () => {
    const base = createGame({
      seed: 'score-bar-goals-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#2d7dd2' },
      ],
    });
    const cardIds = Object.keys(base.cardsById).map(Number);
    const state = {
      ...base,
      players: base.players.map((p, idx) => ({ ...p, goalCardId: cardIds[idx] })),
    };
    const onSelectPlayerGoal = vi.fn();

    const host = registry.mountHost();
    const instance = mount(FloatingScoreStrip, {
      target: host,
      props: {
        state,
        aiThinking: false,
        isReplayMode: false,
        onSelectPlayerGoal,
      },
    });
    flushSync();
    registry.track(instance, host);

    expect(host.querySelector('[aria-label="View player scores and goals"]')).toBeNull();
    const playerBtns = host.querySelectorAll<HTMLButtonElement>('button');
    expect(playerBtns).toHaveLength(2);

    const chips = host.querySelectorAll('[data-goal-power]');
    expect(chips).toHaveLength(4);
    expect(chips[0]?.textContent?.trim()).toMatch(/^[A-Z]{3}$/);

    playerBtns[1]?.click();
    expect(onSelectPlayerGoal).toHaveBeenCalledWith(1);
  });

  it('never renames the Sanctuary defense slot power to SAN in goal chips', () => {
    const base = createGame({
      seed: 'score-bar-sanctuary-name-test',
      players: [
        { name: 'Mike', control: 'human', color: '#e05347' },
        { name: 'Aria', control: 'easy', color: '#2d7dd2' },
      ],
    });
    const knowHowCard = Object.values(base.cardsById).find((c) => c.powers.includes('know-how'));
    expect(knowHowCard).toBeDefined();
    const state = {
      ...base,
      players: base.players.map((p) => ({ ...p, goalCardId: knowHowCard!.id })),
    };

    const host = registry.mountHost();
    const instance = mount(FloatingScoreStrip, {
      target: host,
      props: {
        state,
        aiThinking: false,
        isReplayMode: false,
        onSelectPlayerGoal: vi.fn(),
      },
    });
    flushSync();
    registry.track(instance, host);

    const knowHowChip = host.querySelector('[data-goal-power="know-how"]');
    expect(knowHowChip).not.toBeNull();
    expect(knowHowChip?.textContent?.trim()).toBe('KNO');
    expect(knowHowChip?.getAttribute('title')).toBe('KNOW-HOW');
  });
});
