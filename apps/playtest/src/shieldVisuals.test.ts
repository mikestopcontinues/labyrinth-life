import {
  coordKey,
  createGame,
  initEngine,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type GameState,
} from '@lablife/engine';
import { beforeAll, describe, expect, it } from 'vitest';
import { computeShieldVisuals } from './shieldVisuals';

beforeAll(async () => {
  await initEngine();
});

const makeTwoPlayerState = (): GameState => {
  const base = createGame({
    seed: 'shield-visual-test',
    players: [
      { name: 'Alice', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Bob', control: 'medium', color: PLAYER_COLORS[1]! },
    ],
    ruleset: RULESET_PRESETS[0]!.spec,
  });
  const card0 = base.players[0]!.hand[0]!;
  const card1 = base.players[1]!.hand[0]!;
  return {
    ...base,
    turn: 3,
    board: {
      '0,0': { cardId: card0, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '1,0': { cardId: card1, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
    },
    players: [
      {
        ...base.players[0]!,
        explorer: { pos: { cardKey: '0,0', worldEdge: 0, portal: 'outer' }, facing: 'out' },
      },
      {
        ...base.players[1]!,
        explorer: { pos: { cardKey: '1,0', worldEdge: 0, portal: 'outer' }, facing: 'out' },
      },
    ],
  };
};

describe('computeShieldVisuals', () => {
  it('returns empty overlays when no Sanctuary shield is active', () => {
    const state = makeTwoPlayerState();
    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(0);
    expect(visuals.playerBadges.size).toBe(0);
  });

  it('computes 7-hex Sanctuary perimeter ring overlay and remaining turns', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      players: [
        {
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(7);
    expect(visuals.shieldedHexes.get(coordKey({ q: 0, r: 0 }))).toMatchObject({
      isAnchor: true,
      scope: 'perimeter',
      remainingTurns: 2,
    });
    expect(visuals.shieldedHexes.get(coordKey({ q: 1, r: 0 }))).toMatchObject({
      isAnchor: false,
      scope: 'perimeter',
      remainingTurns: 2,
    });

    expect(visuals.playerBadges.get(0)?.hasPerimeterRing).toBe(true);
    expect(visuals.playerBadges.get(0)?.isExplorerShielded).toBe(false);
    expect(visuals.playerBadges.get(0)?.label).toBe('Sanctuary: 7-Card Ring');
    expect(visuals.playerBadges.get(1)).toBeUndefined();
  });

  it('places a Single-Card Sanctuary anchor crest strictly on the shielded card hex', () => {
    const base = makeTwoPlayerState();
    const targetCardId = base.board['1,0']!.cardId;
    const state: GameState = {
      ...base,
      players: [
        {
          ...base.players[0]!,
          shieldedCardId: targetCardId,
          cardShieldUntilTurn: 6,
          sabotageImmuneUntilTurn: 6,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(1);
    expect(visuals.shieldedHexes.get(coordKey({ q: 1, r: 0 }))).toMatchObject({
      isAnchor: true,
      scope: 'card',
      remainingTurns: 3,
    });
    expect(visuals.playerBadges.get(0)).toMatchObject({
      isExplorerShielded: true,
      hasPerimeterRing: false,
      shieldedCardId: targetCardId,
      label: 'Sanctuary: Card Shield · Self',
    });
  });

  it('excludes expired perimeter, card, and self shields when untilTurn <= state.turn', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      turn: 5,
      players: [
        {
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
          shieldedCardId: base.board['1,0']!.cardId,
          cardShieldUntilTurn: 5,
          sabotageImmuneUntilTurn: 5,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(0);
    expect(visuals.playerBadges.size).toBe(0);
  });

  it('tracks direct self-shield badge when sabotageImmuneUntilTurn > turn', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      players: [
        base.players[0]!,
        {
          ...base.players[1]!,
          sabotageImmuneUntilTurn: 5,
        },
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(0);
    expect(visuals.playerBadges.get(1)?.isExplorerShielded).toBe(true);
    expect(visuals.playerBadges.get(1)?.label).toBe('Sanctuary: Shielded');
  });
});
