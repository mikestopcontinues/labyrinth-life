import {
  coordKey,
  createGame,
  initEngine,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type GameState,
} from '@labyrinth-life/engine';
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
    ruleset: RULESET_PRESETS[0],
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
  it('returns empty overlays when no Sanctuary or Ward is active', () => {
    const state = makeTwoPlayerState();
    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(0);
    expect(visuals.playerBadges.size).toBe(0);
  });

  it('computes 7-hex Sanctuary ring and inhabitant protection for Kit 1 (perimeter-and-inhabitants)', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      players: [
        {
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
          perimeterProtectsInhabitants: true,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    // Center (0,0) + 6 adjacent hexes = 7 hexes total
    expect(visuals.shieldedHexes.size).toBe(7);
    expect(visuals.shieldedHexes.get(coordKey({ q: 0, r: 0 }))?.isAnchor).toBe(true);
    expect(visuals.shieldedHexes.get(coordKey({ q: 1, r: 0 }))?.isAnchor).toBe(false);
    expect(visuals.shieldedHexes.get(coordKey({ q: 1, r: 0 }))?.remainingTurns).toBe(2);

    // Both Alice (owner at 0,0) and Bob (inhabitant at adjacent 1,0) have explorer protection
    expect(visuals.playerBadges.get(0)?.isExplorerShielded).toBe(true);
    expect(visuals.playerBadges.get(0)?.hasPerimeterRing).toBe(true);
    expect(visuals.playerBadges.get(0)?.label).toContain('Ring + Foes');

    expect(visuals.playerBadges.get(1)?.isExplorerShielded).toBe(true);
    expect(visuals.playerBadges.get(1)?.hasPerimeterRing).toBe(false);
    expect(visuals.playerBadges.get(1)?.label).toBe('In Sanctuary');
  });

  it('excludes expired shields when untilTurn <= state.turn', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      turn: 5,
      players: [
        {
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
          perimeterProtectsInhabitants: true,
          wardUntilTurn: 5,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(0);
    expect(visuals.playerBadges.size).toBe(0);
  });

  it('tracks Kit 2 perimeter-only ring without shielding explorers inside it', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      players: [
        {
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
          perimeterProtectsInhabitants: false,
        },
        base.players[1]!,
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.size).toBe(7);
    expect(visuals.playerBadges.get(0)?.hasPerimeterRing).toBe(true);
    expect(visuals.playerBadges.get(0)?.isExplorerShielded).toBe(false);
    expect(visuals.playerBadges.get(1)).toBeUndefined();
  });

  it('tracks direct self-shield and Avatar Ward badges', () => {
    const base = makeTwoPlayerState();
    const state: GameState = {
      ...base,
      players: [
        {
          ...base.players[0]!,
          wardUntilTurn: 5,
        },
        {
          ...base.players[1]!,
          sabotageImmuneUntilTurn: 5,
        },
      ],
    };

    const visuals = computeShieldVisuals(state);
    expect(visuals.playerBadges.get(0)?.isExplorerShielded).toBe(true);
    expect(visuals.playerBadges.get(0)?.label).toBe('Warded');
    expect(visuals.playerBadges.get(1)?.isExplorerShielded).toBe(true);
    expect(visuals.playerBadges.get(1)?.label).toBe('Shielded');
  });
});
