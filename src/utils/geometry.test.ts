// import

import { describe, test, expect } from 'vitest';
import { degToRad, lineExtendBy, pointAngle, pointDistance, pointInterpolate, pointMean, radToDeg, getPythagorean, type Point, getSineEdge, getCosineEdge, getTangentEdge } from './geometry';

// test

describe('degToRad()', () => {
  type Tests = Array<{ val: number; res: number }>;

  test.each([
    { val: -30, res: -Math.PI / 6 },
    { val: 0, res: 0 },
    { val: 90, res: Math.PI / 2 },
    { val: 180, res: Math.PI },
    { val: 270, res: Math.PI * 3 / 2 },
    { val: 360, res: Math.PI * 2 },
    { val: 720, res: Math.PI * 4 },
  ] satisfies Tests)('$val => $res', ({ val, res }) => {
    expect(degToRad(val)).toBeCloseTo(res);
  });
});

describe('radToDeg()', () => {
  type Tests = Array<{ val: number; res: number }>;

  test.each([
    { val: -Math.PI / 6, res: -30 },
    { val: 0, res: 0 },
    { val: Math.PI / 2, res: 90 },
    { val: Math.PI, res: 180 },
    { val: Math.PI * 3 / 2, res: 270 },
    { val: Math.PI * 2, res: 360 },
    { val: Math.PI * 4, res: 720 },
  ] satisfies Tests)('$val => $res', ({ val, res }) => {
    expect(radToDeg(val)).toBeCloseTo(res);
  });
});

describe('pointAngle()', () => {
  type Tests = Array<{ p1: Point; p2: Point; res: number }>;

  test.each([
    { p1: [0, 0], p2: [0, 0], res: 0 },
    { p1: [0, 0], p2: [1, 0], res: 0 },
    { p1: [0, 0], p2: [0, 1], res: Math.PI / 2 },
    { p1: [0, 0], p2: [1, 1], res: Math.PI / 4 },
    { p1: [1, 1], p2: [1, 1], res: 0 },
    { p1: [0, 0], p2: [-1, 0], res: Math.PI },
    { p1: [0, 0], p2: [0, -1], res: -Math.PI / 2 },
    { p1: [0, 0], p2: [-1, -1], res: -Math.PI * 3 / 4 },
  ] satisfies Tests)('$p1, $p2 => $res', ({ p1, p2, res }) => {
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
  ] satisfies Tests)('$p1, $p2 => $res', ({ p1, p2, res }) => {
    expect(
      pointAngle(p1, p2, Math.random() > 0.5 ? 'deg' : undefined),
    ).toBeCloseTo(res);
  });
});

describe('pointDistance()', () => {
  type Tests = Array<{ p1: Point; p2: Point; res: number }>;

  test.each([
    { p1: [0, 0], p2: [0, 0], res: 0 },
    { p1: [0, 0], p2: [1, 0], res: 1 },
    { p1: [0, 0], p2: [0, 1], res: 1 },
    { p1: [0, 0], p2: [1, 1], res: Math.SQRT2 },
    { p1: [1, 1], p2: [4, 5], res: 5 },
    { p1: [1, 1], p2: [1, 1], res: 0 },
  ] satisfies Tests)('$p1, $p2 => $res', ({ p1, p2, res }) => {
    expect(pointDistance(p1, p2)).toBeCloseTo(res);
  });
});

describe('pointMean()', () => {
  type Tests = Array<{ points: Point[]; res: Point }>;

  test.each([
    { points: [[0, 0], [0, 0]], res: [0, 0] },
    { points: [[0, 0], [1, 0]], res: [0.5, 0] },
    { points: [[0, 0], [0, 1]], res: [0, 0.5] },
    { points: [[0, 0], [1, 1]], res: [0.5, 0.5] },
    { points: [[1, 1], [4, 5]], res: [2.5, 3] },
    { points: [[1, 1], [1, 1]], res: [1, 1] },

    { points: [[0, 0], [1, 0], [0, 1]], res: [1 / 3, 1 / 3] },
    { points: [[0, 0], [1, 0], [0, 1], [1, 1]], res: [0.5, 0.5] },
  ] satisfies Tests)('$points => $res', ({ points, res }) => {
    const [x, y] = pointMean(...points);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('pointInterpolate()', () => {
  type Tests = Array<{ p1: Point; p2: Point; weight: number; res: Point }>;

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
  ] satisfies Tests)('$p1, $p2, $weight => $res', ({ p1, p2, weight, res }) => {
    const [x, y] = pointInterpolate(p1, p2, weight);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('lineExtendBy()', () => {
  type Tests = Array<{ p1: Point; p2: Point; distance: number; res: Point }>;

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
  ] satisfies Tests)('$p1, $p2, $distance => $res', ({ p1, p2, distance, res }) => {
    const [x, y] = lineExtendBy(p1, p2, distance);

    expect(x).toBeCloseTo(res[0]);
    expect(y).toBeCloseTo(res[1]);
  });
});

describe('getPythagorean()', () => {
  type Tests = Array<{ a?: number; b?: number; c?: number; res: number }>;
  type ErrTests = Array<{ a?: number; b?: number; c?: number; err: string }>;

  test.each([
    { a: 3, b: 4, c: undefined, res: 5 },
    { a: 5, b: undefined, c: 13, res: 12 },
    { a: undefined, b: 12, c: 13, res: 5 },
  ] satisfies Tests)('$a, $b, $c => $res', ({ a, b, c, res }) => {
    expect(getPythagorean(a, b, c)).toBeCloseTo(res);
  });

  test.each([
    { a: 1, b: 1, c: 2, err: 'two sides must be' },
    { a: 1, b: undefined, c: undefined, err: 'two sides must be' },
    { a: undefined, b: 1, c: undefined, err: 'two sides must be' },
    { a: undefined, b: undefined, c: undefined, err: 'two sides must be' },
    { a: 2, b: undefined, c: 2, err: 'must be less than' },
    { a: undefined, b: 2, c: 2, err: 'must be less than' },
  ] as ErrTests)('$a, $b, $c => throws "$err"', ({ a, b, c, err }) => {
    expect(() => getPythagorean(a, b, c)).toThrow(err);
  });
});

describe('getSineEdge()', () => {
  type Tests = Array<{ angle: number; o?: number; h?: number; res: number }>;

  test.each([
    { angle: 30, o: undefined, h: 10, res: 5 },
    { angle: 30, o: 5, h: undefined, res: 10 },
    { angle: 45, o: undefined, h: 10, res: 7.071 },
    { angle: 45, o: 7.07, h: undefined, res: 10 },
    { angle: 90, o: 10, h: undefined, res: 10 },
  ] satisfies Tests)('$angle, $o, $h => $res', ({ angle, o, h, res }) => {
    expect(getSineEdge(angle, o, h)).toBeCloseTo(res);
  });
});

describe('getCosineEdge()', () => {
  type Tests = Array<{ angle: number; a?: number; h?: number; res: number }>;

  test.each([
    { angle: 30, a: undefined, h: 10, res: 8.66 },
    { angle: 30, a: 8.66, h: undefined, res: 10 },
    { angle: 45, a: undefined, h: 10, res: 7.071 },
    { angle: 45, a: 7.07, h: undefined, res: 10 },
    { angle: 60, a: 5, h: undefined, res: 10 },
  ] satisfies Tests)('$angle, $a, $o => $res', ({ angle, a, h, res }) => {
    expect(getCosineEdge(angle, a, h)).toBeCloseTo(res);
  });
});

describe('getTangentEdge()', () => {
  type Tests = Array<{ angle: number; o?: number; a?: number; res: number }>;

  test.each([
    { angle: 30, o: undefined, a: 10, res: 17.3205 },
    { angle: 30, o: 17.3205, a: undefined, res: 10 },
    { angle: 45, o: undefined, a: 10, res: 10 },
    { angle: 45, o: 10, a: undefined, res: 10 },
    { angle: 60, o: undefined, a: 10, res: 5.7735 },
  ] satisfies Tests)('$angle, $a, $o => $res', ({ angle, a, o, res }) => {
    expect(getTangentEdge(angle, a, o)).toBeCloseTo(res);
  });
});
