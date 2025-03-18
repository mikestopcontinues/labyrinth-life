// import

import { describe, test, expect } from 'vitest';
import { SvgPath } from './svgPath';
import type { PathCommand } from '@svgdotjs/svg.js';

// test

describe('new SvgPath()', () => {
  test('basic methods passthrough values', () => {
    const path = new SvgPath()
      .moveTo(0, 0)
      .moveBy(1, 1)
      .lineTo(2, 2)
      .lineBy(3, 3)
      .horizontalLineTo(4)
      .horizontalLineBy(5)
      .verticalLineTo(6)
      .verticalLineBy(7)
      .cubicBezierCurveTo(8, 9, 10, 11, 12, 13)
      .cubicBezierCurveBy(14, 15, 16, 17, 18, 19)
      .smoothCubicBezierCurveTo(20, 21, 22, 23)
      .smoothCubicBezierCurveBy(24, 25, 26, 27)
      .quadraticBezierCurveTo(28, 29, 30, 31)
      .quadraticBezierCurveBy(32, 33, 34, 35)
      .smoothQuadraticBezierCurveTo(36, 37)
      .smoothQuadraticBezierCurveBy(38, 39)
      .ellipticalArcCurveTo(40, 41, 42, 43, 44, 45, 46)
      .ellipticalArcCurveBy(47, 48, 49, 50, 51, 52, 53)
      .closePath();

    expect(path.toString()).toMatchInlineSnapshot(`"M 0 0 m 1 1 L 2 2 l 3 3 H 4 h 5 V 6 v 7 C 8 9 10 11 12 13 c 14 15 16 17 18 19 S 20 21 22 23 s 24 25 26 27 Q 28 29 30 31 q 32 33 34 35 T 36 37 t 38 39 A 40 41 42 43 44 45 46 a 47 48 49 50 51 52 53 Z"`);
    expect(path.toJson()).toMatchInlineSnapshot(`"["M 0 0","m 1 1","L 2 2","l 3 3","H 4","h 5","V 6","v 7","C 8 9 10 11 12 13","c 14 15 16 17 18 19","S 20 21 22 23","s 24 25 26 27","Q 28 29 30 31","q 32 33 34 35","T 36 37","t 38 39","A 40 41 42 43 44 45 46","a 47 48 49 50 51 52 53","Z"]"`);
  });

  test('.clone() returns a new instance with the same path', () => {
    const path1 = new SvgPath().moveTo(0, 0).lineTo(1, 1);
    const path2 = path1.clone();

    expect(path1.toString()).toBe(path2.toString());
    expect(path1).not.toBe(path2);
  });

  type ByAngleTest = { angle: number; distance: number; res: [number, number] };
  test.each([
    { angle: 0, distance: 1, res: [1, 0] },
    { angle: 45, distance: 1, res: [0.7071, 0.7071] },
    { angle: 90, distance: 1, res: [0, 1] },
    { angle: 135, distance: 1, res: [-0.7071, 0.7071] },
    { angle: 180, distance: 1, res: [-1, 0] },
    { angle: 225, distance: 1, res: [-0.7071, -0.7071] },
    { angle: 270, distance: 1, res: [0, -1] },
    { angle: 315, distance: 1, res: [0.7071, -0.7071] },
    { angle: 360, distance: 1, res: [1, 0] },
  ] satisfies ByAngleTest[])('*ByAngle() methods work', ({ angle, distance, res }) => {
    const path = new SvgPath()
      .moveTo(0, 0)
      .moveByAngle(angle, distance)
      .lineByAngle(angle, distance);

    for (const cmd of path.toArray().slice(1)) {
      for (const [v, val] of cmd.entries()) {
        if (typeof val === 'number') {
          expect(val).toBeCloseTo(res[v - 1] as number);
        }
      }
    }
  });
});
