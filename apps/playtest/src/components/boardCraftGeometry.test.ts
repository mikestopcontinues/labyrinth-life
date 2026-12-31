import { STANDARD_CARD_LAYOUT } from '@lablife/contract';
import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  hexToPixel,
  PLAYER_COLORS,
  type GameState,
} from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import {
  buildExtrudedPawnGeometry,
  computeBoardInteractionHighlights,
  computePieceParallaxOffset,
  SHARED_BORDER_GRID_R,
} from './boardCraftGeometry';
import { HEX_GRID_R } from './tileCorridorGeometry';

describe('boardCraftGeometry', () => {
  it('locks HEX_GRID_R to frontStrokeCenterRadius so adjacent cards share one 1x border centerline', () => {
    expect(HEX_GRID_R).toBe(SHARED_BORDER_GRID_R);
    expect(HEX_GRID_R).toBe(STANDARD_CARD_LAYOUT.frontStrokeCenterRadius);

    // Adjacent flat-top white faces are separated by exactly one card border band (~5.7735px)
    const [ax, ay] = hexToPixel({ q: 0, r: 0 }, HEX_GRID_R);
    const [bx, by] = hexToPixel({ q: 1, r: 0 }, HEX_GRID_R);
    const centerDist = Math.hypot(bx - ax, by - ay);
    const innerApothem = (STANDARD_CARD_LAYOUT.innerRadius * Math.sqrt(3)) / 2;
    const seamWidth = centerDist - 2 * innerApothem;
    const singleBorderBand =
      (STANDARD_CARD_LAYOUT.outerRadius - STANDARD_CARD_LAYOUT.innerRadius) * (Math.sqrt(3) / 2);
    expect(seamWidth).toBeCloseTo(singleBorderBand, 6);
  });

  it('computes clamped pan-aware perspective parallax that flips left-to-right and lifts active pawns', () => {
    const left = computePieceParallaxOffset(100, 450, 1440, 900, false);
    const right = computePieceParallaxOffset(1340, 450, 1440, 900, false);
    const centerRest = computePieceParallaxOffset(720, 450, 1440, 900, false);
    const centerActive = computePieceParallaxOffset(720, 450, 1440, 900, true);
    const extreme = computePieceParallaxOffset(-5000, -5000, 1440, 900, true);

    expect(left.px).toBeLessThan(0);
    expect(right.px).toBeGreaterThan(0);
    expect(left.px).toBeCloseTo(-right.px, 4);
    expect(centerRest.px).toBeCloseTo(0, 4);
    expect(centerActive.py).toBeLessThan(centerRest.py);
    expect(centerActive.shadowOpacity).toBeGreaterThan(centerRest.shadowOpacity);

    // Clamped strictly within [-2.6, 2.6] x [-3.8, 0.9]
    expect(extreme.px).toBe(-2.6);
    expect(extreme.py).toBe(-3.8);
  });

  it('builds painter-sorted 2.5D extruded pawn facets with finite coordinates across all 6 facings', () => {
    for (const angle of [-90, -30, 30, 90, 150, 210]) {
      const geom = buildExtrudedPawnGeometry('#e05347', angle, -2.5, -3.1);
      expect(geom.walls).toHaveLength(4);
      for (const wall of geom.walls) {
        expect(wall.d).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L .* Z$/);
      }
      expect(geom.leftFaceFill).not.toBe(geom.rightFaceFill);
      expect(geom.ridgeLineD).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L /);
    }
  });

  it('classifies placement vs movement highlights, hides obstructing opponents, and computes route filaments', () => {
    const base = createGame({
      seed: 'board-craft-highlights',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });
    const card0 = base.cardsById[1]!;
    const card1 = base.cardsById[2]!;
    const e0 = card0.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p0 = card0.tiles[e0] === 'loop' ? ('ccw' as const) : ('outer' as const);
    const e1 = card1.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const p1 = card1.tiles[e1] === 'loop' ? ('ccw' as const) : ('outer' as const);

    const state: GameState = {
      ...base,
      activePlayerIndex: 0,
      board: {
        '0,0': { cardId: card0.id, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
        '1,0': { cardId: card1.id, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
      },
      players: [
        {
          ...base.players[0]!,
          explorer: { pos: { cardKey: '0,0', worldEdge: e0, portal: p0 }, facing: 'out' },
        },
        {
          ...base.players[1]!,
          explorer: { pos: { cardKey: '1,0', worldEdge: e1, portal: p1 }, facing: 'in' },
        },
      ],
    };

    // Placement mode never hides opponents or emits route filaments
    const placement = computeBoardInteractionHighlights(state, [
      {
        pos: { cardKey: '0,0', worldEdge: e0, portal: p0 },
        kind: 'explorer-start',
        onSelect: vi.fn(),
      },
    ]);
    expect(placement.isPlacementMode).toBe(true);
    expect(placement.isMovementMode).toBe(false);
    expect(placement.eligibleCardKeys.has('0,0')).toBe(true);
    expect(placement.eligibleCardKeys.has('1,0')).toBe(false);
    expect(placement.hiddenExplorerIds.size).toBe(0);
    expect(placement.routeFilaments).toHaveLength(0);

    // Movement mode hides obstructing opponent on reachable card and draws route filament
    const movement = computeBoardInteractionHighlights(state, [
      { pos: { cardKey: '1,0', worldEdge: e1, portal: p1 }, kind: 'next-step', onSelect: vi.fn() },
    ]);
    expect(movement.isMovementMode).toBe(true);
    expect(movement.hiddenExplorerIds.has(1)).toBe(true);
    expect(movement.hiddenExplorerIds.has(0)).toBe(false);
    expect(movement.routeFilaments).toHaveLength(1);
    expect(movement.routeFilaments[0]?.kind).toBe('next-step');
  });
});
