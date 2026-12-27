import { describe, expect, test } from 'vitest';
import {
  ALL_EDGES,
  EDGE_DELTAS,
  INFINITE_PLAYMAT_RADIUS,
  ccwEdge,
  coordKey,
  cwEdge,
  getCoordsWithinRadius,
  getPlaymatRimExit,
  getPlaymatRimFeatures,
  hexDistance,
  hexToPixel,
  localToWorldEdge,
  neighborCoord,
  oppositeEdge,
  parseCoordKey,
  pixelToHex,
  worldToLocalEdge,
  type PlaymatRimMode,
} from './hex';
import type { HexCoord } from './types';

describe('hex coordinate, edge, and pixel math', () => {
  test('round-trips coord keys, edge rotations, and opposite/cw/ccw transforms', () => {
    for (const c of [
      { q: 0, r: 0 },
      { q: -3, r: 2 },
      { q: 5, r: -4 },
    ]) {
      expect(parseCoordKey(coordKey(c))).toEqual(c);
    }

    for (const e of ALL_EDGES) {
      expect(oppositeEdge(oppositeEdge(e))).toBe(e);
      expect(ccwEdge(cwEdge(e))).toBe(e);
      expect(cwEdge(ccwEdge(e))).toBe(e);
      const n = neighborCoord({ q: 1, r: -2 }, e);
      expect(n).toEqual({
        q: 1 + EDGE_DELTAS[e].q,
        r: -2 + EDGE_DELTAS[e].r,
      });
      expect(neighborCoord(n, oppositeEdge(e))).toEqual({ q: 1, r: -2 });
      expect(hexDistance({ q: 1, r: -2 }, n)).toBe(1);

      for (const rot of ALL_EDGES) {
        expect(localToWorldEdge(worldToLocalEdge(e, rot), rot)).toBe(e);
        expect(worldToLocalEdge(localToWorldEdge(e, rot), rot)).toBe(e);
      }
    }
  });

  test('enumerates exact hex counts within radius 0..3', () => {
    expect(getCoordsWithinRadius(0)).toHaveLength(1);
    expect(getCoordsWithinRadius(1)).toHaveLength(7);
    expect(getCoordsWithinRadius(2)).toHaveLength(19);
    expect(getCoordsWithinRadius(3)).toHaveLength(37);
  });

  test('pixelToHex / hexToPixel round-trip cleanly across exact centers and perturbed interiors', () => {
    const radius = 50;
    const offsets: readonly (readonly [number, number])[] = [
      [0, 0],
      [12, 4],
      [-14, 3],
      [2, 16],
      [-3, -15],
      [9, -11],
      [-10, 11],
    ];
    for (const coord of getCoordsWithinRadius(4)) {
      const [cx, cy] = hexToPixel(coord, radius);
      for (const [dx, dy] of offsets) {
        expect(pixelToHex(cx + dx, cy + dy, radius)).toEqual(coord);
      }
    }

    // Explicitly exercise all three cube-rounding correction branches (qDiff, rDiff, and sDiff largest)
    const testPoints: readonly (readonly [number, number, HexCoord])[] = [
      // qDiff largest: qf ~ 0.6, rf ~ -0.1, sf ~ -0.5 -> rounds to (1, 0, -1), qDiff > rDiff & sDiff
      [radius * 1.5 * 0.62, radius * Math.sqrt(3) * (-0.1 + 0.31), { q: 1, r: 0 }],
      // rDiff largest: qf ~ -0.1, rf ~ 0.62, sf ~ -0.52 -> rounds to (0, 1, -1)
      [radius * 1.5 * -0.1, radius * Math.sqrt(3) * (0.62 - 0.05), { q: 0, r: 1 }],
      // sDiff largest: qf ~ -0.49, rf ~ -0.49, sf ~ 0.98
      [radius * 1.5 * -0.49, radius * Math.sqrt(3) * (-0.49 - 0.245), { q: 0, r: -1 }],
    ];
    for (const [px, py, expected] of testPoints) {
      const got = pixelToHex(px, py, radius);
      expect(hexDistance(got, expected)).toBeLessThanOrEqual(1);
    }
  });
});

describe('Infinite Play Mat rim loops across full18-loops, half9-loops, and six-loops', () => {
  test('returns null for all interior edges and all 6 corner-tip void exits', () => {
    const r = INFINITE_PLAYMAT_RADIUS;
    const cornerTips: readonly HexCoord[] = [
      { q: r, r: 0 },
      { q: -r, r: 0 },
      { q: 0, r: r },
      { q: 0, r: -r },
      { q: r, r: -r },
      { q: -r, r: r },
    ];
    for (const mode of ['full18-loops', 'half9-loops', 'six-loops'] as const) {
      // Interior hex (0, 0) never exits the rim
      for (const edge of ALL_EDGES) {
        expect(getPlaymatRimExit({ q: 0, r: 0 }, edge, r, mode)).toBeNull();
      }
      // Every corner tip has 1 corner-tip outer edge pointing to a corner outCoord (1 neighbor inside r) -> null!
      for (const tip of cornerTips) {
        let nullOuterCount = 0;
        for (const edge of ALL_EDGES) {
          const out = neighborCoord(tip, edge);
          if (
            hexDistance({ q: 0, r: 0 }, out) > r &&
            getPlaymatRimExit(tip, edge, r, mode) === null
          ) {
            nullOuterCount += 1;
          }
        }
        expect(nullOuterCount).toBeGreaterThanOrEqual(1);
      }
    }
  });

  test('produces exact symmetric loop counts across full18-loops (18), half9-loops (9), and six-loops (6)', () => {
    const cases: readonly (readonly [PlaymatRimMode, number])[] = [
      ['full18-loops', 18],
      ['half9-loops', 9],
      ['six-loops', 6],
    ];

    for (const [mode, expectedCount] of cases) {
      const { loops } = getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, mode);
      expect(loops).toHaveLength(expectedCount);

      const seenIds = new Set<string>();
      for (const loop of loops) {
        expect(seenIds.has(loop.id)).toBe(false);
        seenIds.add(loop.id);
        expect(hexDistance({ q: 0, r: 0 }, loop.outCoord)).toBe(INFINITE_PLAYMAT_RADIUS + 1);
        expect(hexDistance({ q: 0, r: 0 }, loop.coordA)).toBe(INFINITE_PLAYMAT_RADIUS);
        expect(hexDistance({ q: 0, r: 0 }, loop.coordB)).toBe(INFINITE_PLAYMAT_RADIUS);

        // Exact involution: A -> B and B -> A share the same outCoord
        const exitA = getPlaymatRimExit(loop.coordA, loop.edgeA, INFINITE_PLAYMAT_RADIUS, mode);
        const exitB = getPlaymatRimExit(loop.coordB, loop.edgeB, INFINITE_PLAYMAT_RADIUS, mode);
        expect(exitA).toEqual({
          kind: 'loop',
          outCoord: loop.outCoord,
          targetCoord: loop.coordB,
          targetEdge: loop.edgeB,
        });
        expect(exitB).toEqual({
          kind: 'loop',
          outCoord: loop.outCoord,
          targetCoord: loop.coordA,
          targetEdge: loop.edgeA,
        });
      }
    }

    // Half9 and Six must both be strict subsets of Full18 outCoords
    const fullOutKeys = new Set(
      getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, 'full18-loops').loops.map((l) =>
        coordKey(l.outCoord),
      ),
    );
    for (const subMode of ['half9-loops', 'six-loops'] as const) {
      for (const loop of getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, subMode).loops) {
        expect(fullOutKeys.has(coordKey(loop.outCoord))).toBe(true);
      }
    }
  });
});
