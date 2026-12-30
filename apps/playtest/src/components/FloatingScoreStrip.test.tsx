import { createGame } from '@lablife/engine';
import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FloatingScoreStrip } from './FloatingScoreStrip';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof FloatingScoreStrip>) {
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
      players: base.players.map((p, idx) => ({ ...p, goalCardId: cardIds[idx]! })),
    };
    const onSelectPlayerGoal = vi.fn();

    const host = mount(() => (
      <FloatingScoreStrip
        state={state}
        aiThinking={false}
        isReplayMode={false}
        onSelectPlayerGoal={onSelectPlayerGoal}
      />
    ));

    // No dropdown trigger exists; each player pill is directly clickable
    expect(host.querySelector('[aria-label="View player scores and goals"]')).toBeNull();
    const playerBtns = host.querySelectorAll<HTMLButtonElement>('button');
    expect(playerBtns).toHaveLength(2);

    const chips = host.querySelectorAll('[data-goal-power]');
    expect(chips).toHaveLength(4);
    expect(chips[0]?.textContent?.trim()).toMatch(/^[A-Z]{3}$/);

    playerBtns[1]?.click();
    expect(onSelectPlayerGoal).toHaveBeenCalledWith(1);
  });
});
