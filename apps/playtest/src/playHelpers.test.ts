import {
  CANONICAL_RULESET,
  createGame,
  PLAYER_COLORS,
  type GameAction,
  type GameState,
} from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  appendHistoryEntry,
  appendHistorySequence,
  findLegalDevianceAction,
  getDevianceTargetableKeys,
  isCardKnownToPlayer,
  MAX_HISTORY_STEPS,
  reuseImmutableCardsById,
  shouldIgnoreGlobalShortcut,
  sliceHistoryAndActions,
  type HistoryEntry,
} from './playHelpers';

const makeBaseState = (overrides: Partial<GameState> = {}): GameState => {
  const base = createGame({
    seed: 'helper-unit-seed',
    players: [
      { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_RULESET,
  });
  return { ...base, ...overrides };
};

describe('playHelpers', () => {
  it('slices recordedActions accurately past MAX_HISTORY_STEPS = 160', () => {
    const baseState = makeBaseState();
    let history: HistoryEntry[] = [];
    const actions: GameAction[] = [];

    for (let i = 0; i < 200; i += 1) {
      const action: GameAction = { type: 'step-move' };
      history = appendHistoryEntry(history, { ...baseState, turn: i }, actions.length);
      actions.push(action);
    }

    expect(history).toHaveLength(MAX_HISTORY_STEPS);
    expect(history[0]?.actionCount).toBe(40);
    expect(history[MAX_HISTORY_STEPS - 1]?.actionCount).toBe(199);

    const undoOne = sliceHistoryAndActions(history, actions, history.length - 1);
    expect(undoOne?.nextHistory).toHaveLength(MAX_HISTORY_STEPS - 1);
    expect(undoOne?.nextActions).toHaveLength(199);
    expect(undoOne?.targetState.turn).toBe(199);

    const branchEarliest = sliceHistoryAndActions(history, actions, 0);
    expect(branchEarliest?.nextHistory).toHaveLength(0);
    expect(branchEarliest?.nextActions).toHaveLength(40);
    expect(branchEarliest?.targetState.turn).toBe(40);

    const seqHistory = appendHistorySequence(history, [
      { state: { ...baseState, turn: 200 }, actionCount: 200 },
      { state: { ...baseState, turn: 201 }, actionCount: 201 },
    ]);
    expect(seqHistory).toHaveLength(MAX_HISTORY_STEPS);
    expect(seqHistory[seqHistory.length - 1]?.actionCount).toBe(201);
  });

  it('decodes Charm Peek & Swap handKnownBy visibility bitmasks accurately', () => {
    expect(isCardKnownToPlayer(undefined, 0, 0)).toBe(false);
    expect(isCardKnownToPlayer([0b0010, 0b0101], 0, 0)).toBe(false);
    expect(isCardKnownToPlayer([0b0010, 0b0101], 0, 1)).toBe(true);
    expect(isCardKnownToPlayer([0b0010, 0b0101], 1, 0)).toBe(true);
    expect(isCardKnownToPlayer([0b0010, 0b0101], 1, 2)).toBe(true);
    expect(isCardKnownToPlayer([0b0010, 0b0101], 1, 1)).toBe(false);
    expect(isCardKnownToPlayer([0b1111], 0, -1)).toBe(false);
    expect(isCardKnownToPlayer([0b1111], 0, 8)).toBe(false);
  });

  it('filters Deviance targetable board keys strictly to legal pairs once key1 is chosen', () => {
    const actions: GameAction[] = [
      { type: 'power-deviance', keyA: '0,0', keyB: '1,0', rotationA: 0, rotationB: 0 },
      { type: 'power-deviance', keyA: '1,0', keyB: '0,1', rotationA: 0, rotationB: 0 },
    ];

    expect([...getDevianceTargetableKeys(actions, null)].toSorted()).toEqual(['0,0', '0,1', '1,0']);
    expect([...getDevianceTargetableKeys(actions, '0,0')]).toEqual(['1,0']);
    expect([...getDevianceTargetableKeys(actions, '1,0')].toSorted()).toEqual(['0,0', '0,1']);

    expect(findLegalDevianceAction(actions, '0,0', '1,0')).toBeDefined();
    expect(findLegalDevianceAction(actions, '1,0', '0,0')).toBeDefined();
    expect(findLegalDevianceAction(actions, '0,0', '0,1')).toBeUndefined();
  });

  it('guards global keyboard shortcuts against modifiers, defaultPrevented, and interactive controls', () => {
    expect(
      shouldIgnoreGlobalShortcut({
        key: 'Escape',
        code: 'Escape',
        defaultPrevented: true,
        metaKey: true,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(false);

    expect(
      shouldIgnoreGlobalShortcut({
        key: 'h',
        code: 'KeyH',
        defaultPrevented: true,
        metaKey: false,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(true);

    expect(
      shouldIgnoreGlobalShortcut({
        key: 'r',
        code: 'KeyR',
        defaultPrevented: false,
        metaKey: true,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(true);

    expect(
      shouldIgnoreGlobalShortcut({
        key: ' ',
        code: 'Space',
        defaultPrevented: false,
        metaKey: false,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(false);
  });

  it('reuses canonical cardsById reference across deserialized WASM states', () => {
    const base = makeBaseState();
    const clonedCards = { ...base.cardsById };
    const deserialized: GameState = { ...base, turn: 5, cardsById: clonedCards };

    const normalized = reuseImmutableCardsById(deserialized, base.cardsById);
    expect(normalized.cardsById).toBe(base.cardsById);
    expect(normalized.turn).toBe(5);
    expect(reuseImmutableCardsById(normalized, base.cardsById)).toBe(normalized);
  });
});
