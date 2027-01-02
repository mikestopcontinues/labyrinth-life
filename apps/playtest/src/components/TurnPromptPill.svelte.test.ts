import { createGame, createRuleset, type GameAction, type GameState } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMountRegistry } from '../test/mount';
import TurnPromptPill from './TurnPromptPill.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

const makeVoidGoalState = (goalSwap: GameState['ruleset']['goalSwap']): GameState => {
  const base = createGame({
    seed: `turn-prompt-void-${goalSwap}`,
    players: [
      { name: 'Mike', control: 'human', color: '#e05347' },
      { name: 'Aria', control: 'az-casual', color: '#0f9aa8' },
    ],
    ruleset: createRuleset({ goalSwap }),
  });
  return {
    ...base,
    activePlayerIndex: 0,
    phase: {
      kind: 'choose-void-goal',
      playerId: 0,
      move: {
        targetPlayerId: 0,
        controllerPlayerId: 0,
        stepsRemaining: 2,
        afterMove: 'end-turn',
        afterMoveIsGreed: false,
        afterMoveGreedDepth: 0,
      },
    },
  };
};

const mountPill = (
  state: GameState,
  legalActions: readonly GameAction[],
  onDispatch: (action: GameAction) => void = vi.fn(),
) => {
  const host = registry.mountHost();
  const instance = mount(TurnPromptPill, {
    target: host,
    props: {
      state,
      interactionMode: { kind: 'live-human' },
      actingPlayer: state.players[0] ?? null,
      errorMsg: null,
      aiSpeed: 'normal',
      aiThinking: false,
      historyLength: 0,
      legalActions,
      currentMoveStep: null,
      selectedHandCardId: null,
      selectedBoardKey1: null,
      selectedBoardKey2: null,
      blurbOverrides: {},
      onDispatch,
      onPlayAgain: vi.fn(),
      onStepAi: vi.fn(),
      onCancelAndPauseAi: vi.fn(),
      onExitReplay: vi.fn(),
      onBranchFromReplay: vi.fn(),
    },
  });
  flushSync();
  registry.track(instance, host);
  return host;
};

describe('TurnPromptPill Void goal-swap prompts', () => {
  it('renders accurate keep-goal-hand prompt and Swap via Hand button without mentioning draw or discard', () => {
    const dispatched: GameAction[] = [];
    const state = makeVoidGoalState('keep-goal-hand');
    const host = mountPill(
      state,
      [
        { type: 'choose-void-goal', swapGoal: false },
        { type: 'choose-void-goal', swapGoal: true },
      ],
      (act) => dispatched.push(act),
    );

    const text = host.textContent ?? '';
    expect(text).toContain('move it to hand and pick another?');
    expect(text.toLowerCase()).not.toContain('draw');
    expect(text.toLowerCase()).not.toContain('discard');

    const buttons = [...host.querySelectorAll('button')];
    const keepBtn = buttons.find((b) => b.textContent?.trim() === 'Keep Goal');
    const swapBtn = buttons.find((b) => b.textContent?.trim() === 'Swap via Hand');
    expect(keepBtn).toBeDefined();
    expect(swapBtn).toBeDefined();

    keepBtn?.click();
    swapBtn?.click();
    expect(dispatched).toEqual([
      { type: 'choose-void-goal', swapGoal: false },
      { type: 'choose-void-goal', swapGoal: true },
    ]);
  });

  it('renders mode-specific copy and Swap Goal button for draw2-pick1, draw1-pick-hand, and blind-top', () => {
    const expected: readonly (readonly [GameState['ruleset']['goalSwap'], string])[] = [
      ['draw2-pick1', 'draw 2 cards and pick 1?'],
      ['draw1-pick-hand', 'draw 1 into hand and pick?'],
      ['blind-top', 'draw the top card blindly?'],
    ];

    for (const [mode, snippet] of expected) {
      const host = mountPill(makeVoidGoalState(mode), [
        { type: 'choose-void-goal', swapGoal: false },
        { type: 'choose-void-goal', swapGoal: true },
      ]);
      expect(host.textContent).toContain(snippet);
      const swapBtn = [...host.querySelectorAll('button')].find(
        (b) => b.textContent?.trim() === 'Swap Goal',
      );
      expect(swapBtn).toBeDefined();
    }
  });

  it('renders disabled-previous-Goal guidance during pick-goal-from-hand', () => {
    const base = makeVoidGoalState('keep-goal-hand');
    const oldGoalId = base.players[0].hand[0];
    const pickState: GameState = {
      ...base,
      phase: {
        kind: 'pick-goal-from-hand',
        playerId: 0,
        disallowCardId: oldGoalId,
        resume: {
          kind: 'void-move',
          move: {
            targetPlayerId: 0,
            controllerPlayerId: 0,
            stepsRemaining: 2,
            afterMove: 'end-turn',
            afterMoveIsGreed: false,
            afterMoveGreedDepth: 0,
          },
        },
      },
    };
    const host = mountPill(pickState, [
      { type: 'pick-goal-from-hand', cardId: base.players[0].hand[1] },
    ]);
    expect(host.textContent).toContain('Pick a new Goal');
    expect(host.textContent).toContain('(your previous Goal is disabled).');
  });
});
