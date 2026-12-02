// import

import { describe, test, expect } from 'vitest';
import {
  degToRad,
  lineExtendBy,
  pointAngle,
  pointDistance,
  pointTravel,
  pointMean,
  radToDeg,
  getPythagorean,
  type Point,
  getSineEdge,
  getCosineEdge,
  getTangentEdge,
  roundPoint,
  getPolygonPoints,
  getStarPoints,
  getBoundingBoxCenter,
} from './geometry';

// test

describe('degToRad()', () => {
  type Test = { val: number; res: number };

  test.each([
    { val: -30, res: -Math.PI / 6 },
    { val: 0, res: 0 },
    { val: 90, res: Math.PI / 2 },
    { val: 180, res: Math.PI },
    { val: 270, res: (Math.PI * 3) / 2 },
    { val: 360, res: Math.PI * 2 },
    { val: 720, res: Math.PI * 4 },
  ] satisfies Test[])('$val => $res', ({ val, res }) => {
    expect(degToRad(val)).toBeCloseTo(res);
  });
});

describe('radToDeg()', () => {
  type Test = { val: number; res: number };

  test.each([
    { val: -Math.PI / 6, res: -30 },
    { val: 0, res: 0 },
    { val: Math.PI / 2, res: 90 },
    { val: Math.PI, res: 180 },
    { val: (Math.PI * 3) / 2, res: 270 },
    { val: Math.PI * 2, res: 360 },
    { val: Math.PI * 4, res: 720 },
  ] satisfies Test[])('$val => $res', ({ val, res }) => {
    expect(radToDeg(val)).toBeCloseTo(res);
  });
});

describe('roundPoint()', () => {
  type Test = { p: Point; digits: number; res: Point };

  test.each([
    { p: [0, 0], digits: 0, res: [0, 0] },
    { p: [0.1234, 0.5678], digits: 0, res: [0, 1] },
    { p: [0.1234, 0.5678], digits: 1, res: [0.1, 0.6] },
    { p: [0.1234, 0.5678], digits: 2, res: [0.12, 0.57] },
    { p: [0.1234, 0.5678], digits: 3, res: [0.123, 0.568] },
    { p: [0.1234, 0.5678], digits: 4, res: [0.1234, 0.5678] },
  ] satisfies Test[])('$p, $digits => $res', ({ p, digits, res }) => {
    expect(roundPoint(p, digits)).toEqual(res);
  });
});

describe('pointAngle()', () => {
  type Test = { p1: Point; p2: Point; res: number };

  test.each([
    { p1: [0, 0], p2: [0, 0], res: 0 },
    { p1: [0, 0], p2: [1, 0], res: 0 },
    { p1: [0, 0], p2: [0, 1], res: Math.PI / 2 },
    { p1: [0, 0], p2: [1, 1], res: Math.PI / 4 },
    { p1: [1, 1], p2: [1, 1], res: 0 },
    { p1: [0, 0], p2: [-1, 0], res: Math.PI },
    { p1: [0, 0], p2: [0, -1], res: -Math.PI / 2 },
    { p1: [0, 0], p2: [-1, -1], res: (-Math.PI * 3) / 4 },
  ] satisfies Test[])('$p1, $p2 => $res', ({ p1, p2, res }) => {
    expect(pointAngle(p1, p2, 'rad')).toBeCloseTo(res);
  });

  test.each([
    { p1: [0, 0], p2: [0, 0], res: 0 },
    { p1: [0, 0], p2: [1, 0], res: 0 },
    { p1: [0, 0], p2: [0, 1], res: 90 },
    { p1: [0, 0], p2: [1, 1], res: 45 },
    { p1: [1, 1], p2: [1, 1], res: 0 },
    { p1: [0, 0], p2: [-1, 0], res: 180 },
    { p1: [0, 0], p2: [0, -1], res: -90 },
    { p1: [0, 0], p2: [-1, -1], res: -135 },
  ] satisfies Test[])('$p1, $p2 => $res', ({ p1, p2, res }) => {
    expect(pointAngle(p1, p2, Math.random() > 0.5 ? 'deg' : undefined)).toBeCloseTo(res);
  });
});

describe('pointDistance()', () => {
  type Test = { p1: Point; p2: Point; res: number };

  test.each([
    { p1: [0, 0], p2: [0, 0], res: 0 },
    { p1: [0, 0], p2: [1, 0], res: 1 },
    { p1: [0, 0], p2: [0, 1], res: 1 },
    { p1: [0, 0], p2: [1, 1], res: Math.SQRT2 },
    { p1: [1, 1], p2: [4, 5], res: 5 },
    { p1: [1, 1], p2: [1, 1], res: 0 },
  ] satisfies Test[])('$p1, $p2 => $res', ({ p1, p2, res }) => {
    expect(pointDistance(p1, p2)).toBeCloseTo(res);
  });
});

describe('pointMean()', () => {
  type Test = { points: Point[]; res: Point };

  test.each([
    {
      points: [
        [0, 0],
        [0, 0],
      ],
      res: [0, 0],
    },
    {
      points: [
        [0, 0],
        [1, 0],
      ],
      res: [0.5, 0],
    },
    {
      points: [
        [0, 0],
        [0, 1],
      ],
      res: [0, 0.5],
    },
    {
      points: [
        [0, 0],
        [1, 1],
      ],
      res: [0.5, 0.5],
    },
    {
      points: [
        [1, 1],
        [4, 5],
      ],
      res: [2.5, 3],
    },
    {
      points: [
        [1, 1],
        [1, 1],
      ],
      res: [1, 1],
    },

    {
      points: [
        [0, 0],
        [1, 0],
        [0, 1],
      ],
      res: [1 / 3, 1 / 3],
    },
    {
      points: [
        [0, 0],
        [1, 0],
        [0, 1],
        [1, 1],
      ],
      res: [0.5, 0.5],
    },
  ] satisfies Test[])('$points => $res', ({ points, res }) => {
    const [x, y] = pointMean(...points);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('pointTravel()', () => {
  type Test = { p1: Point; p2: Point; weight: number; res: Point };

  test.each([
    { p1: [0, 0], p2: [0, 0], weight: 0, res: [0, 0] },
    { p1: [0, 0], p2: [0, 0], weight: 1, res: [0, 0] },
    { p1: [0, 0], p2: [1, 0], weight: 0, res: [0, 0] },
    { p1: [0, 0], p2: [1, 0], weight: 1, res: [1, 0] },
    { p1: [0, 0], p2: [1, 0], weight: 0.5, res: [0.5, 0] },
    { p1: [0, 0], p2: [1, 0], weight: 0.25, res: [0.25, 0] },
    { p1: [0, 0], p2: [1, 0], weight: 0.75, res: [0.75, 0] },
    { p1: [0, 0], p2: [1, 1], weight: 0.5, res: [0.5, 0.5] },
    { p1: [1, 1], p2: [4, 5], weight: 0.5, res: [2.5, 3] },

    { p1: [0, 0], p2: [1, 1], weight: 1.5, res: [1.5, 1.5] },
    { p1: [0, 0], p2: [1, 1], weight: -0.5, res: [-0.5, -0.5] },
  ] satisfies Test[])('$p1, $p2, $weight => $res', ({ p1, p2, weight, res }) => {
    const [x, y] = pointTravel(p1, p2, weight);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('lineExtendBy()', () => {
  type Test = { p1: Point; p2: Point; distance: number; res: Point };

  test.each([
    { p1: [0, 0], p2: [0, 0], distance: 0, res: [0, 0] },
    { p1: [0, 0], p2: [0, 0], distance: 1, res: [1, 0] },
    { p1: [0, 0], p2: [1, 0], distance: 0, res: [1, 0] },
    { p1: [0, 0], p2: [1, 0], distance: 1, res: [2, 0] },
    { p1: [0, 0], p2: [1, 0], distance: 0.5, res: [1.5, 0] },
    { p1: [0, 0], p2: [1, 0], distance: 0.25, res: [1.25, 0] },
    { p1: [0, 0], p2: [1, 0], distance: 0.75, res: [1.75, 0] },

    { p1: [0, 0], p2: [-1, -1], distance: 2, res: [-2.414, -2.414] },
    { p1: [2, 4], p2: [5, 8], distance: 3, res: [6.8, 10.4] },
    { p1: [3, 4], p2: [8, 4], distance: 5, res: [13, 4] },
    { p1: [10, 10], p2: [7, 7], distance: 1.4142, res: [6, 6] },
    { p1: [-5, 10], p2: [3, -2], distance: 2, res: [4.109, -3.663] },
  ] satisfies Test[])('$p1, $p2, $distance => $res', ({ p1, p2, distance, res }) => {
    const [x, y] = lineExtendBy(p1, p2, distance);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('getPythagorean()', () => {
  type Test = { a?: number; b?: number; c?: number; res: number };
  type ErrTest = { a?: number; b?: number; c?: number; err: string };

  test.each([
    { a: 3, b: 4, c: undefined, res: 5 },
    { a: 4, b: 3, c: undefined, res: 5 },
    { a: 3, b: 3, c: undefined, res: Math.hypot(3, 3) },
    { a: 5, b: undefined, c: 13, res: 12 },
    { a: undefined, b: 12, c: 13, res: 5 },
  ] satisfies Test[])('$a, $b, $c => $res', ({ a, b, c, res }) => {
    expect(getPythagorean(a, b, c)).toBeCloseTo(res);
  });

  test.each([
    { a: 1, b: 1, c: 2, err: 'two sides must be' },
    { a: 1, b: undefined, c: undefined, err: 'two sides must be' },
    { a: undefined, b: 1, c: undefined, err: 'two sides must be' },
    { a: undefined, b: undefined, c: undefined, err: 'two sides must be' },
    { a: 2, b: undefined, c: 2, err: 'must be less than' },
    { a: undefined, b: 2, c: 2, err: 'must be less than' },
  ] as ErrTest[])('$a, $b, $c => throws "$err"', ({ a, b, c, err }) => {
    expect(() => getPythagorean(a, b, c)).toThrow(err);
  });
});

describe('getSineEdge()', () => {
  type Test = { angle: number; o?: number; h?: number; res: number };

  test.each([
    { angle: 30, o: undefined, h: 10, res: 5 },
    { angle: 30, o: 5, h: undefined, res: 10 },
    { angle: 45, o: undefined, h: 10, res: 7.071 },
    { angle: 45, o: 7.07, h: undefined, res: 10 },
    { angle: 90, o: 10, h: undefined, res: 10 },
  ] satisfies Test[])('$angle, $o, $h => $res', ({ angle, o, h, res }) => {
    expect(getSineEdge(angle, o, h)).toBeCloseTo(res);
  });

  test('throws when neither o nor h is defined', () => {
    expect(() => getSineEdge(30)).toThrow('Exactly one side must be defined');
  });
});

describe('getCosineEdge()', () => {
  type Test = { angle: number; a?: number; h?: number; res: number };

  test.each([
    { angle: 30, a: undefined, h: 10, res: 8.66 },
    { angle: 30, a: 8.66, h: undefined, res: 10 },
    { angle: 45, a: undefined, h: 10, res: 7.071 },
    { angle: 45, a: 7.07, h: undefined, res: 10 },
    { angle: 60, a: 5, h: undefined, res: 10 },
  ] satisfies Test[])('$angle, $a, $o => $res', ({ angle, a, h, res }) => {
    expect(getCosineEdge(angle, a, h)).toBeCloseTo(res);
  });

  test('throws when neither a nor h is defined', () => {
    expect(() => getCosineEdge(30)).toThrow('Exactly one side must be defined');
  });
});

describe('getTangentEdge()', () => {
  type Test = { angle: number; o?: number; a?: number; res: number };

  test.each([
    { angle: 30, o: undefined, a: 10, res: 17.3205 },
    { angle: 30, o: 17.3205, a: undefined, res: 10 },
    { angle: 45, o: undefined, a: 10, res: 10 },
    { angle: 45, o: 10, a: undefined, res: 10 },
    { angle: 60, o: undefined, a: 10, res: 5.7735 },
  ] satisfies Test[])('$angle, $a, $o => $res', ({ angle, a, o, res }) => {
    expect(getTangentEdge(angle, a, o)).toBeCloseTo(res);
  });

  test('throws when neither a nor o is defined', () => {
    expect(() => getTangentEdge(30)).toThrow('Exactly one side must be defined');
  });
});

describe('getPolygonPoints()', () => {
  test('generates regular polygon vertices around center', () => {
    const pts = getPolygonPoints([10, 20], 4, 5);
    expect(pts).toHaveLength(4);
    expect(pts[0]![0]).toBeCloseTo(10);
    expect(pts[0]![1]).toBeCloseTo(15);
    expect(pts[1]![0]).toBeCloseTo(15);
    expect(pts[1]![1]).toBeCloseTo(20);
  });

  test('throws when sides < 3', () => {
    expect(() => getPolygonPoints([0, 0], 2, 10)).toThrow('at least 3 sides');
  });
});

describe('getStarPoints()', () => {
  test('alternates outer and inner radii for 2 * sides vertices', () => {
    const pts = getStarPoints([0, 0], 5, 5, 10);
    expect(pts).toHaveLength(10);
    expect(pointDistance([0, 0], pts[0]!)).toBeCloseTo(10);
    expect(pointDistance([0, 0], pts[1]!)).toBeCloseTo(5);
  });

  test('throws when sides < 3', () => {
    expect(() => getStarPoints([0, 0], 2, 5, 10)).toThrow('at least three sides');
  });
});

describe('getBoundingBoxCenter()', () => {
  test('returns midpoint of min/max bounds', () => {
    expect(
      getBoundingBoxCenter([
        [0, 0],
        [10, 0],
        [4, 20],
      ]),
    ).toEqual([5, 10]);
  });
});
