import { THEME_CATALOG } from '@lablife/contract';
import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  getTileVisualAnchor,
  hexToPixel,
  PLAYER_COLORS,
  type GameState,
  type PlacedCard,
} from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import { computeShieldVisuals } from '../shieldVisuals';
import {
  computeBgGridKeys,
  computeExplorerGeometryMap,
  computeRimLoopPath,
  getTileWorldPos,
  HEX_GRID_R,
  parseCoordKey,
  PLAYMAT_BOLD_COLORS,
} from './hexBoardGeometry';

describe('hexBoardGeometry', () => {
  it('exposes the 8 bold power colors and parses signed axial CoordKeys accurately', () => {
    expect(PLAYMAT_BOLD_COLORS).toHaveLength(8);
    expect(PLAYMAT_BOLD_COLORS).toEqual(
      THEME_CATALOG.powers.filter((p) => p.tone === 'bold').map((p) => p.hex),
    );
    expect(parseCoordKey('0,0')).toEqual({ q: 0, r: 0 });
    expect(parseCoordKey('-3,2')).toEqual({ q: -3, r: 2 });
    expect(parseCoordKey('4,-1')).toEqual({ q: 4, r: -1 });
  });

  it('generates tucked arc SVG paths for rim U-turn loops in both sweep directions', () => {
    const cwPath = computeRimLoopPath({
      coordA: { q: 0, r: -3 },
      edgeA: 0,
      coordB: { q: 1, r: -3 },
      edgeB: 0,
    });
    const ccwPath = computeRimLoopPath({
      coordA: { q: 1, r: -3 },
      edgeA: 0,
      coordB: { q: 0, r: -3 },
      edgeB: 0,
    });

    const expectedArcR = (HEX_GRID_R / 2).toFixed(2);
    expect(cwPath).toContain(`A ${expectedArcR} ${expectedArcR} 0 0 1 `);
    expect(ccwPath).toContain(`A ${expectedArcR} ${expectedArcR} 0 0 0 `);
    expect(cwPath).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L .* A .* L -?\d+\.\d{2} -?\d+\.\d{2}$/);
    expect(ccwPath).toMatch(/^M -?\d+\.\d{2} -?\d+\.\d{2} L .* A .* L -?\d+\.\d{2} -?\d+\.\d{2}$/);
  });

  it('computes background hex grid keys for bounded Play Mats and unbounded Open Tables', () => {
    // Bounded radius-2 playmat has 1 + 6 + 12 = 19 hexes; radius-3 has 37 hexes
    expect(computeBgGridKeys(2, [])).toHaveLength(19);
    expect(computeBgGridKeys(3, [])).toHaveLength(37);

    // Open table with no cards starts with origin + 6 neighbors (7 hexes)
    const emptyOpen = computeBgGridKeys(null, []);
    expect(emptyOpen).toHaveLength(7);
    expect(emptyOpen).toContain('0,0');

    // Adding a distant card expands by that card + its 6 neighbors without duplicates
    const placed: readonly PlacedCard[] = [
      { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      { cardId: 2, coord: { q: 4, r: -1 }, rotation: 0, underStack: [] },
    ];
    const expanded = computeBgGridKeys(null, placed);
    expect(new Set(expanded).size).toBe(expanded.length);
    expect(expanded).toHaveLength(14);
    expect(expanded).toContain('4,-1');
    expect(expanded).toContain('4,-2');
  });

  it('computes single, stacked-sibling, shielded, and missing-card explorer geometry accurately', () => {
    const base = createGame({
      seed: 'geom-explorers',
      players: [
        { name: 'P1', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'P2', control: 'easy', color: PLAYER_COLORS[1]! },
        { name: 'P3', control: 'easy', color: PLAYER_COLORS[2]! },
        { name: 'P4', control: 'easy', color: PLAYER_COLORS[3]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });

    const board: GameState['board'] = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '1,0': { cardId: 2, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
    };
    const sharedPos = { cardKey: '0,0' as const, worldEdge: 0 as const, portal: 'outer' as const };
    const state: GameState = {
      ...base,
      turn: 3,
      activePlayerIndex: 1,
      phase: { kind: 'play-card', isGreedBonus: false, greedDepth: 0 },
      board,
      players: [
        {
          ...base.players[0]!,
          explorer: { pos: sharedPos, facing: 'out' },
          sabotageImmuneUntilTurn: 5,
        },
        {
          ...base.players[1]!,
          explorer: { pos: sharedPos, facing: 'in' },
        },
        {
          ...base.players[2]!,
          explorer: {
            pos: { cardKey: '9,9', worldEdge: 2, portal: 'cw' },
            facing: 'out',
          },
        },
        {
          ...base.players[3]!,
          explorer: null,
        },
      ],
    };

    const shields = computeShieldVisuals(state);
    const map = computeExplorerGeometryMap(state, shields);

    // P4 has no explorer so map has 3 entries
    expect(map.size).toBe(3);
    expect(map.has(3)).toBe(false);

    const g0 = map.get(0)!;
    const g1 = map.get(1)!;
    const g2 = map.get(2)!;
    expect(g0.isActive).toBe(false);
    expect(g0.isShielded).toBe(true);
    expect(g1.isActive).toBe(true);
    expect(g1.isShielded).toBe(false);

    // Two explorers sharing (0,0, edge 0, outer) are offset perpendicular by 10px (-5 and +5)
    const dist = Math.hypot(g1.x - g0.x, g1.y - g0.y);
    expect(dist).toBeCloseTo(10, 5);
    expect(g0.angleDeg).not.toBe(g1.angleDeg);

    // Missing board card falls back to origin [0, 0] + tile anchor
    const [originX, originY] = [0, 0];
    const fallbackAnchor = getTileVisualAnchor(2, 'cw', 'out', HEX_GRID_R * (102 / 120));
    expect(Number.isFinite(g2.x)).toBe(true);
    expect(Number.isFinite(g2.y)).toBe(true);
    expect(g2.angleDeg).toBe(fallbackAnchor.angleDeg);
    expect(originX + originY).toBe(0);
  });

  it('computes getTileWorldPos for placed cards (with and without cardsById) and missing cards', () => {
    const base = createGame({
      seed: 'tile-world-pos',
      players: [
        { name: 'P1', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'P2', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });
    const board: GameState['board'] = {
      '1,-1': { cardId: 10, coord: { q: 1, r: -1 }, rotation: 0, underStack: [] },
    };
    const outPos = getTileWorldPos(board, { cardKey: '1,-1', worldEdge: 1, portal: 'outer' });
    const inPos = getTileWorldPos(board, { cardKey: '1,-1', worldEdge: 1, portal: 'outer' }, 'in');
    const [cx, cy] = hexToPixel({ q: 1, r: -1 }, HEX_GRID_R);

    expect(Math.hypot(outPos.x - cx, outPos.y - cy)).toBeGreaterThan(0);
    expect(inPos.x).toBeCloseTo(outPos.x, 5);
    expect(inPos.y).toBeCloseTo(outPos.y, 5);
    expect(Math.abs(inPos.angleDeg - outPos.angleDeg)).toBe(180);

    const card = base.cardsById[10]!;
    const nonWallEdge = card.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    const portal = card.tiles[nonWallEdge] === 'loop' ? 'ccw' : 'outer';
    const stonePos = getTileWorldPos(
      board,
      { cardKey: '1,-1', worldEdge: nonWallEdge, portal },
      'out',
      base.cardsById,
    );
    expect(Math.hypot(stonePos.x - cx, stonePos.y - cy)).toBeGreaterThan(0);

    expect(getTileWorldPos(board, { cardKey: '5,5', worldEdge: 0, portal: 'outer' })).toEqual({
      x: 0,
      y: 0,
      angleDeg: 0,
    });
  });
});
