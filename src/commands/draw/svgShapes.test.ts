// import

import { describe, test, expect } from 'vitest';
import {
  createHex,
  createHexBadge,
  createRoundedHex,
  createTriangle,
  getHexPoints,
  getTrianglePoints,
  type HexPoints,
} from './svgShapes';
import { createSvg } from './svg';

// test

describe('getHexPoints()', () => {
  type Test = { r: number; p: boolean; res: HexPoints };

  test.each([
    {
      r: 1200,
      p: false,
      res: [
        [-600, -1039],
        [600, -1039],
        [1200, 0],
        [600, 1039],
        [-600, 1039],
        [-1200, 0],
      ],
    },
    {
      r: 1200,
      p: true,
      res: [
        [0, -1200],
        [1039, -600],
        [1039, 600],
        [0, 1200],
        [-1039, 600],
        [-1039, -600],
      ],
    },
  ] satisfies Test[])('$r, $p => $res', ({ r, p, res }) => {
    getHexPoints(r, p).forEach(([x, y], i) => {
      expect(x).toBeCloseTo(res[i]![0], 0);
      expect(y).toBeCloseTo(res[i]![1], 0);
    });
  });
});

describe('createHex()', () => {
  test('basic test', () => {
    createSvg();

    expect(createHex(1200).attr('points')).toMatchInlineSnapshot(
      `"-600.0000000000006,-1039.2304845413262 600.0000000000001,-1039.2304845413264 1200,-2.9391523179536476e-13 599.9999999999997,1039.2304845413266 -599.9999999999991,1039.230484541327 -1200,4.4087284769304714e-13"`,
    );

    expect(createHex(1200, true).attr('points')).toMatchInlineSnapshot(
      `"7.347880794884119e-14,-1200 1039.2304845413264,-599.9999999999999 1039.2304845413264,599.9999999999999 7.347880794884119e-14,1200 -1039.2304845413264,599.9999999999999 -1039.2304845413264,-600.0000000000001"`,
    );
  });
});

describe('createHexBadge() and createTriangle()', () => {
  test('creates badge polygon and triangle points/polygon', () => {
    createSvg();

    const badge = createHexBadge(100);
    expect(String(badge.attr('points')).split(' ')).toHaveLength(5);

    const triPts = getTrianglePoints(100);
    expect(triPts).toHaveLength(3);
    expect(triPts[0]).toEqual([0, 0]);

    const tri = createTriangle(100);
    expect(String(tri.attr('points')).split(' ')).toHaveLength(3);
  });
});

describe('createRoundedHex()', () => {
  test('builds a 6-arc closed rounded hexagon path and clamps excessive corner radius', () => {
    createSvg();

    const rounded = createRoundedHex(1200, 100);
    const d = String(rounded.attr('d'));
    expect(d.match(/\bA\b/g)).toHaveLength(6);
    expect(d.endsWith('Z')).toBe(true);

    const pointy = createRoundedHex(1200, 100, true);
    expect(String(pointy.attr('d')).match(/\bA\b/g)).toHaveLength(6);

    const clamped = createRoundedHex(100, 999);
    const maxCorner = (100 * Math.sqrt(3)) / 2;
    expect(String(clamped.attr('d'))).toContain(`A ${maxCorner} ${maxCorner}`);
  });

  test('falls back to a straight-edged closed hex path when cornerRadius <= 0', () => {
    createSvg();

    const sharp = createRoundedHex(1200, 0);
    const d = String(sharp.attr('d'));
    expect(d).not.toContain('A ');
    expect(d.match(/\bL\b/g)).toHaveLength(5);
    expect(d.endsWith('Z')).toBe(true);
  });
});
