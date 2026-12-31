import {
  CANONICAL_RULESET,
  createGame,
  initEngine,
  PLAYER_COLORS,
  type CoordKey,
  type GameAction,
  type GameState,
  type PlacedCard,
  type PowerName,
  type stepExplorer,
  type TilePos,
} from '@lablife/engine';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import {
  computeDevianceRotationStep,
  computeDimmedBoardKeys,
  computeMoveStepHighlights,
  computePlacementInfo,
  computePlacementPreviews,
  computeStagedBoardCardRotations,
  computeStagedDeviancePairs,
  computeTargetableBoardKeys,
  cycleRotation,
  resolveConfirmStagedAction,
} from './stagingHelpers';

beforeAll(async () => {
  await initEngine();
});

function makeBaseState(overrides: Partial<GameState> = {}): GameState {
  const base = createGame({
    seed: 'staging-helpers-seed',
    players: [
      { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_RULESET,
  });
  return { ...base, ...overrides };
}

function makePowerState(power: PowerName, board: Record<CoordKey, PlacedCard> = {}): GameState {
  return makeBaseState({
    board,
    phase: {
      kind: 'resolve-power',
      pending: {
        power,
        sourceKey: 'played:1',
        chainSources: [],
        chainPowers: [],
        greedDepth: 0,
      },
      isGreedBonus: false,
    },
  });
}

describe('stagingHelpers', () => {
  it('cycles valid rotations forward and backward with wrap-around and falls back mod 6', () => {
    expect(cycleRotation([0, 2, 5], 0, 1)).toBe(2);
    expect(cycleRotation([0, 2, 5], 5, 1)).toBe(0);
    expect(cycleRotation([0, 2, 5], 0, -1)).toBe(5);
    expect(cycleRotation([0, 2, 5], 3, 1)).toBe(0);
    expect(cycleRotation([], 5, 1)).toBe(0);
    expect(cycleRotation([], 0, -1)).toBe(5);
  });

  it('computes placement info across setup-place, play-card, brawn, and choose-turn-order', () => {
    const playState = makeBaseState({
      phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
    });
    const actions: GameAction[] = [
      { type: 'play-card', cardId: 10, coord: { q: 1, r: 0 }, rotation: 0 },
      { type: 'play-card', cardId: 10, coord: { q: 1, r: 0 }, rotation: 2 },
      { type: 'play-card', cardId: 10, coord: { q: 1, r: 0 }, rotation: 2 },
      { type: 'play-card', cardId: 11, coord: { q: 0, r: 1 }, rotation: 4 },
    ];

    expect(
      computePlacementInfo({
        state: playState,
        legalActions: actions,
        selectedHandCardId: null,
        selectedBoardKey1: null,
        chooseOrderPlayActions: [],
      }).coords,
    ).toEqual([]);

    const info = computePlacementInfo({
      state: playState,
      legalActions: actions,
      selectedHandCardId: 10,
      selectedBoardKey1: null,
      chooseOrderPlayActions: [],
    });
    expect(info.coords).toEqual([{ q: 1, r: 0 }]);
    expect(info.validRotationsFor({ q: 1, r: 0 })).toEqual([0, 2]);
    expect(info.validRotationsFor({ q: 0, r: 1 })).toEqual([]);

    // Brawn filters by selectedBoardKey1
    const brawnState = makePowerState('brawn');
    const brawnActions: GameAction[] = [
      { type: 'power-brawn', fromKey: '0,0', toCoord: { q: 2, r: 0 }, rotation: 1 },
      { type: 'power-brawn', fromKey: '0,0', toCoord: { q: 2, r: 0 }, rotation: 4 },
      { type: 'power-brawn', fromKey: '1,0', toCoord: { q: -1, r: 0 }, rotation: 3 },
    ];
    const brawnInfo = computePlacementInfo({
      state: brawnState,
      legalActions: brawnActions,
      selectedHandCardId: null,
      selectedBoardKey1: '0,0',
      chooseOrderPlayActions: [],
    });
    expect(brawnInfo.coords).toEqual([{ q: 2, r: 0 }]);
    expect(brawnInfo.validRotationsFor({ q: 2, r: 0 })).toEqual([1, 4]);

    // Choose-turn-order returns empty when chooseOrderPlayActions is empty, and indexes matching actions when present
    const chooseState = makeBaseState({ phase: { kind: 'choose-turn-order' } });
    expect(
      computePlacementInfo({
        state: chooseState,
        legalActions: [],
        selectedHandCardId: 10,
        selectedBoardKey1: null,
        chooseOrderPlayActions: [],
      }).coords,
    ).toEqual([]);

    const chooseInfo = computePlacementInfo({
      state: chooseState,
      legalActions: [],
      selectedHandCardId: 10,
      selectedBoardKey1: null,
      chooseOrderPlayActions: actions,
    });
    expect(chooseInfo.coords).toEqual([{ q: 1, r: 0 }]);
    expect(chooseInfo.validRotationsFor({ q: 1, r: 0 })).toEqual([0, 2]);
  });

  it('computes staged board card rotations for logic and creativity', () => {
    const logicState = makePowerState('logic');
    const logicActions: GameAction[] = [
      { type: 'power-logic', cardKey: '0,0', rotation: 1 },
      { type: 'power-logic', cardKey: '0,0', rotation: 3 },
      { type: 'power-logic', cardKey: '1,0', rotation: 5 },
    ];
    expect(computeStagedBoardCardRotations(logicState, logicActions, '0,0', null)).toEqual([1, 3]);
    expect(computeStagedBoardCardRotations(logicState, logicActions, null, null)).toEqual([]);

    const creativityState = makePowerState('creativity');
    const creativityActions: GameAction[] = [
      { type: 'power-creativity', handCardId: 5, targetKey: '1,0', rotation: 2 },
      { type: 'power-creativity', handCardId: 5, targetKey: '1,0', rotation: 4 },
      { type: 'power-creativity', handCardId: 6, targetKey: '1,0', rotation: 0 },
    ];
    expect(
      computeStagedBoardCardRotations(creativityState, creativityActions, '1,0', null),
    ).toEqual([]);
    expect(computeStagedBoardCardRotations(creativityState, creativityActions, '1,0', 5)).toEqual([
      2, 4,
    ]);
    expect(computeStagedBoardCardRotations(makePowerState('brawn'), [], '0,0', 5)).toEqual([]);
  });

  it('normalizes staged Deviance rotation pairs regardless of keyA/keyB order', () => {
    const devState = makePowerState('deviance');
    const actions: GameAction[] = [
      { type: 'power-deviance', keyA: '0,0', keyB: '1,0', rotationA: 1, rotationB: 4 },
      { type: 'power-deviance', keyA: '1,0', keyB: '0,0', rotationA: 5, rotationB: 2 },
      { type: 'power-deviance', keyA: '0,0', keyB: '0,1', rotationA: 0, rotationB: 0 },
    ];

    expect(computeStagedDeviancePairs(devState, actions, '0,0', '1,0')).toEqual([
      { rotA: 1, rotB: 4 },
      { rotA: 2, rotB: 5 },
    ]);
    expect(computeStagedDeviancePairs(devState, actions, '0,0', null)).toEqual([]);
  });

  it('filters targetable board keys including Deviance legal partner filtering and Creativity hand selection', () => {
    const devState = makePowerState('deviance');
    const devActions: GameAction[] = [
      { type: 'power-deviance', keyA: '0,0', keyB: '1,0', rotationA: 0, rotationB: 0 },
      { type: 'power-deviance', keyA: '1,0', keyB: '0,1', rotationA: 0, rotationB: 0 },
    ];

    // Before selecting key1: all participating cards are targetable
    expect(
      Array.from(computeTargetableBoardKeys(devState, devActions, null, null)).toSorted(),
    ).toEqual(['0,0', '0,1', '1,0']);
    // After selecting '0,0': ONLY '1,0' is a legal partner (NOT '0,1')
    expect(Array.from(computeTargetableBoardKeys(devState, devActions, '0,0', null))).toEqual([
      '1,0',
    ]);

    const creativityState = makePowerState('creativity');
    const creativityActions: GameAction[] = [
      { type: 'power-creativity', handCardId: 3, targetKey: '0,0', rotation: 0 },
      { type: 'power-creativity', handCardId: 4, targetKey: '1,0', rotation: 0 },
    ];
    expect(
      Array.from(computeTargetableBoardKeys(creativityState, creativityActions, null, 3)),
    ).toEqual(['0,0']);
    expect(
      Array.from(
        computeTargetableBoardKeys(creativityState, creativityActions, null, null),
      ).toSorted(),
    ).toEqual(['0,0', '1,0']);

    const khState = makePowerState('know-how');
    expect(
      Array.from(
        computeTargetableBoardKeys(
          khState,
          [{ type: 'power-know-how', cardKey: '2,-1' }],
          null,
          null,
        ),
      ),
    ).toEqual(['2,-1']);

    const sancBoard: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 42, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '1,0': { cardId: 43, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
    };
    const sancState = makePowerState('know-how', sancBoard);
    expect(
      Array.from(
        computeTargetableBoardKeys(
          sancState,
          [
            { type: 'power-sanctuary', protectSelf: true, target: { kind: 'none' } },
            { type: 'power-sanctuary', protectSelf: false, target: { kind: 'card', cardId: 43 } },
          ],
          null,
          null,
        ),
      ),
    ).toEqual(['1,0']);
  });

  it('computes dimmed board keys and placement previews for staged powers', () => {
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 10, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '1,0': { cardId: 20, coord: { q: 1, r: 0 }, rotation: 3, underStack: [] },
    };

    expect(
      Array.from(computeDimmedBoardKeys(makePowerState('logic', board), '0,0', null, null)),
    ).toEqual(['0,0']);
    expect(
      Array.from(computeDimmedBoardKeys(makePowerState('brawn', board), '0,0', null, null)),
    ).toEqual([]);
    expect(
      Array.from(
        computeDimmedBoardKeys(makePowerState('brawn', board), '0,0', null, { q: 2, r: 0 }),
      ),
    ).toEqual(['0,0']);
    expect(
      Array.from(
        computeDimmedBoardKeys(makePowerState('deviance', board), '0,0', '1,0', null),
      ).toSorted(),
    ).toEqual(['0,0', '1,0']);

    // Deviance previews swap card IDs onto each other's coordinates
    expect(
      computePlacementPreviews({
        state: makePowerState('deviance', board),
        selectedHandCardId: null,
        selectedSlot: null,
        selectedRotation: 2,
        rotation2: 5,
        selectedBoardKey1: '0,0',
        selectedBoardKey2: '1,0',
        stagedDeviancePairs: [{ rotA: 2, rotB: 5 }],
      }),
    ).toEqual([
      { cardId: 20, coord: { q: 0, r: 0 }, rotation: 2 },
      { cardId: 10, coord: { q: 1, r: 0 }, rotation: 5 },
    ]);
  });

  it('steps Deviance rotations keeping partner fixed when possible and falling back across pairs', () => {
    expect(computeDevianceRotationStep([], 'A', 0, 0, 1)).toBeNull();

    const pairs = [
      { rotA: 0 as const, rotB: 1 as const },
      { rotA: 2 as const, rotB: 1 as const },
      { rotA: 4 as const, rotB: 3 as const },
    ];
    // Multiple valid A rotations share rotB = 1 -> cycles A while keeping rotB = 1
    expect(computeDevianceRotationStep(pairs, 'A', 0, 1, 1)).toEqual({ rotA: 2, rotB: 1 });
    // Only one pair has rotB = 3 -> cycles across allA and picks matching pair
    expect(computeDevianceRotationStep(pairs, 'A', 4, 3, 1)).toEqual({ rotA: 0, rotB: 1 });
    // Only one pair has rotA = 2 -> cycles across allB and picks matching pair
    expect(computeDevianceRotationStep(pairs, 'B', 2, 1, 1)).toEqual({ rotA: 4, rotB: 3 });
  });

  it('builds move step highlights for choice, move, dead-end, void, and stop outcomes', () => {
    const pos: TilePos = { cardKey: '0,0', worldEdge: 0, portal: 'outer' };
    const nextPosA: TilePos = { cardKey: '0,0', worldEdge: 1, portal: 'ccw' };
    const nextPosB: TilePos = { cardKey: '0,0', worldEdge: 2, portal: 'cw' };
    const onStep = vi.fn();

    const choiceStep = {
      kind: 'choice',
      options: [
        { branch: 'ccw', next: { pos: nextPosA, facing: 'in' } },
        { branch: 'cw', next: { pos: nextPosB, facing: 'out' } },
      ],
    } as unknown as ReturnType<typeof stepExplorer>;
    const choiceHl = computeMoveStepHighlights(choiceStep, pos, onStep);
    expect(choiceHl.map((h) => [h.kind, h.label, h.pos])).toEqual([
      ['branch', 'A', nextPosA],
      ['branch', 'B', nextPosB],
    ]);
    choiceHl[1]?.onSelect();
    expect(onStep).toHaveBeenCalledWith('cw');

    const moveStep = {
      kind: 'move',
      next: { pos: nextPosA, facing: 'in' },
    } as unknown as ReturnType<typeof stepExplorer>;
    const moveHl = computeMoveStepHighlights(moveStep, pos, onStep);
    expect(moveHl[0]?.kind).toBe('next-step');
    expect(moveHl[0]?.label).toBe('→');
    moveHl[0]?.onSelect();
    expect(onStep).toHaveBeenCalledWith();

    const deadEndHl = computeMoveStepHighlights(
      { kind: 'dead-end' } as unknown as ReturnType<typeof stepExplorer>,
      pos,
      onStep,
    );
    expect(deadEndHl[0]?.kind).toBe('dead-end');
    expect(deadEndHl[0]?.pos).toEqual(pos);

    const voidHl = computeMoveStepHighlights(
      { kind: 'void' } as unknown as ReturnType<typeof stepExplorer>,
      pos,
      onStep,
    );
    expect(voidHl[0]?.kind).toBe('void');
    expect(voidHl[0]?.label).toBe('✦');

    const otherHl = computeMoveStepHighlights(
      { kind: 'unknown' } as unknown as ReturnType<typeof stepExplorer>,
      pos,
      onStep,
    );
    expect(otherHl).toEqual([]);
  });

  it('resolves confirm staged actions across setup, play-card, and all board-staged powers', () => {
    const pos: TilePos = { cardKey: '0,0', worldEdge: 2, portal: 'outer' };
    const draft = { pos, facing: 'in' as const };
    const baseArgs = {
      explorerDraft: null,
      stealthDraft: null,
      selectedSlot: null,
      selectedHandCardId: null,
      selectedRotation: 2 as const,
      rotation2: 4 as const,
      selectedBoardKey1: null,
      selectedBoardKey2: null,
    };

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makeBaseState({ phase: { kind: 'setup-explorer', playerIndex: 0 } }),
        explorerDraft: draft,
      }),
    ).toEqual({ type: 'setup-explorer', pos, facing: 'in' });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makeBaseState({ phase: { kind: 'setup-place', playerIndex: 0 } }),
        selectedSlot: { q: 1, r: 0 },
        selectedHandCardId: 7,
      }),
    ).toEqual({ type: 'setup-place', cardId: 7, coord: { q: 1, r: 0 }, rotation: 2 });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makeBaseState({
          phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
        }),
        selectedSlot: { q: 0, r: 1 },
        selectedHandCardId: 8,
      }),
    ).toEqual({ type: 'play-card', cardId: 8, coord: { q: 0, r: 1 }, rotation: 2 });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makePowerState('stealth'),
        stealthDraft: draft,
      }),
    ).toEqual({ type: 'power-stealth', dest: pos, facing: 'in' });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makePowerState('brawn'),
        selectedBoardKey1: '0,0',
        selectedSlot: { q: 1, r: 0 },
      }),
    ).toEqual({ type: 'power-brawn', fromKey: '0,0', toCoord: { q: 1, r: 0 }, rotation: 2 });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makePowerState('logic'),
        selectedBoardKey1: '0,0',
      }),
    ).toEqual({ type: 'power-logic', cardKey: '0,0', rotation: 2 });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makePowerState('creativity'),
        selectedHandCardId: 9,
        selectedBoardKey1: '1,0',
      }),
    ).toEqual({ type: 'power-creativity', handCardId: 9, targetKey: '1,0', rotation: 2 });

    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makePowerState('deviance'),
        selectedBoardKey1: '0,0',
        selectedBoardKey2: '1,0',
      }),
    ).toEqual({
      type: 'power-deviance',
      keyA: '0,0',
      keyB: '1,0',
      rotationA: 2,
      rotationB: 4,
    });

    // Incomplete drafts return null
    expect(
      resolveConfirmStagedAction({
        ...baseArgs,
        state: makeBaseState({
          phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
        }),
      }),
    ).toBeNull();
  });
});
