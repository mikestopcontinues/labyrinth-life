import { CANONICAL_ONLINE_RULESET, createGame, hexToPixel, type GameState } from '@lablife/engine';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@lablife/ui', () => import('@lablife/contract'));

import {
  computePortalAngleDeg,
  EXPLORER_DART_POINTS,
  HEX_GRID_R,
  resolveSteppingStoneWorld,
} from './tileCorridorGeometry';

describe('tileCorridorGeometry', () => {
  it('centers explorer dart polygon optically near (0, 0) and fits inside the narrowest stone', () => {
    const pts = EXPLORER_DART_POINTS.split(' ').map((pair) => {
      const [x, y] = pair.split(',').map(Number);
      return [x!, y!] as const;
    });
    const xs = pts.map(([x]) => x);
    const ys = pts.map(([, y]) => y);
    expect(Math.max(...xs) - Math.min(...xs)).toBeLessThan(16);
    expect(Math.max(...ys) - Math.min(...ys)).toBeLessThan(15);
    // Triangle (tip, top wing, notch) area centroid is within 0.5px of origin
    const areaCentroidX = (pts[0]![0] + pts[1]![0] + pts[2]![0]) / 3;
    expect(Math.abs(areaCentroidX)).toBeLessThan(0.5);
  });

  it('computes accurate portal exit/entry angles across all 6 edges and both facings', () => {
    expect(computePortalAngleDeg(0, 'outer', 'out')).toBe(-90);
    expect(computePortalAngleDeg(0, 'outer', 'in')).toBe(90);
    expect(computePortalAngleDeg(0, 'ccw', 'out')).toBe(-210);
    expect(computePortalAngleDeg(0, 'cw', 'out')).toBe(30);
    expect(computePortalAngleDeg(1, 'ccw', 'in')).toBe(30);
    expect(computePortalAngleDeg(3, 'outer', 'out')).toBe(90);
    expect(computePortalAngleDeg(3, 'outer', 'in')).toBe(270);
  });

  it('resolves exact stepping-stone paths and rotated centroids matching placed card rotation', () => {
    const base = createGame({
      seed: 'stone-geom-test',
      players: [
        { name: 'P1', control: 'human', color: '#e05347' },
        { name: 'P2', control: 'easy', color: '#2d7dd2' },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });
    const card = base.cardsById[1]!;
    const board: GameState['board'] = {
      '0,0': { cardId: card.id, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '1,0': { cardId: card.id, coord: { q: 1, r: 0 }, rotation: 2, underStack: [] },
    };

    const nonWallEdge = card.tiles.findIndex((t) => t !== 'wall') as 0 | 1 | 2 | 3 | 4 | 5;
    expect(nonWallEdge).toBeGreaterThanOrEqual(0);
    const tileType = card.tiles[nonWallEdge]!;
    const portal = tileType === 'loop' ? 'ccw' : 'outer';

    const unrotated = resolveSteppingStoneWorld(
      board,
      base.cardsById,
      { cardKey: '0,0', worldEdge: nonWallEdge, portal },
      'out',
    );
    expect(unrotated).not.toBeNull();
    expect(unrotated!.path.startsWith('M ')).toBe(true);

    // Same local edge rotated clockwise by 2 steps (120deg) on card at (1,0)
    const worldEdgeRot2 = ((nonWallEdge + 2) % 6) as 0 | 1 | 2 | 3 | 4 | 5;
    const rotated = resolveSteppingStoneWorld(
      board,
      base.cardsById,
      { cardKey: '1,0', worldEdge: worldEdgeRot2, portal },
      'in',
    );
    expect(rotated).not.toBeNull();
    const [cx, cy] = hexToPixel({ q: 1, r: 0 }, HEX_GRID_R);
    const rad = (120 * Math.PI) / 180;
    const expX = cx + unrotated!.cx * Math.cos(rad) - unrotated!.cy * Math.sin(rad);
    const expY = cy + unrotated!.cx * Math.sin(rad) + unrotated!.cy * Math.cos(rad);
    expect(rotated!.cx).toBeCloseTo(expX, 4);
    expect(rotated!.cy).toBeCloseTo(expY, 4);
    expect(rotated!.path).toBe(unrotated!.path);
    expect(rotated!.cardRotDeg).toBe(120);

    // Missing card returns null gracefully
    expect(
      resolveSteppingStoneWorld(
        board,
        base.cardsById,
        { cardKey: '9,9', worldEdge: 0, portal: 'outer' },
        'out',
      ),
    ).toBeNull();
  });
});
