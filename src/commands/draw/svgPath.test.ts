// import

import { describe, test, expect } from 'vitest';
import { SvgPath } from './svgPath';
import type { PathCommand } from '@svgdotjs/svg.js';
import { unseeded } from 'utils/random';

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

    expect(path.toString()).toMatchInlineSnapshot(
      `"M 0 0 m 1 1 L 2 2 l 3 3 H 4 h 5 V 6 v 7 C 8 9 10 11 12 13 c 14 15 16 17 18 19 S 20 21 22 23 s 24 25 26 27 Q 28 29 30 31 q 32 33 34 35 T 36 37 t 38 39 A 40 41 42 43 44 45 46 a 47 48 49 50 51 52 53 Z"`,
    );
    expect(path.toJson()).toMatchInlineSnapshot(
      `"["M 0 0","m 1 1","L 2 2","l 3 3","H 4","h 5","V 6","v 7","C 8 9 10 11 12 13","c 14 15 16 17 18 19","S 20 21 22 23","s 24 25 26 27","Q 28 29 30 31","q 32 33 34 35","T 36 37","t 38 39","A 40 41 42 43 44 45 46","a 47 48 49 50 51 52 53","Z"]"`,
    );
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
  ] satisfies ByAngleTest[])('*ByAngle($angle) => $res', ({ angle, distance, res }) => {
    const meth = unseeded.flip() ? 'moveByAngle' : 'lineByAngle';
    const path = new SvgPath().moveTo(0, 0)[meth](angle, distance);
    const cmd = path.toArray().at(-1)!;

    for (const [v, val] of cmd.entries()) {
      if (typeof val === 'number') {
        expect(val).toBeCloseTo(res[v - 1] as number);
      }
    }
  });

  type ByTurnTest = { angle: number; distance: number; res: [number, number] };
  test.each([
    { angle: 0, distance: 1, res: [0, 1] },
    { angle: 45, distance: 1, res: [-0.7071, 0.7071] },
    { angle: 90, distance: 1, res: [-1, 0] },
    { angle: 135, distance: 1, res: [-0.7071, -0.7071] },
    { angle: 180, distance: 1, res: [0, -1] },
    { angle: 225, distance: 1, res: [0.7071, -0.7071] },
    { angle: 270, distance: 1, res: [1, 0] },
    { angle: 315, distance: 1, res: [0.7071, 0.7071] },
    { angle: 360, distance: 1, res: [0, 1] },
  ] satisfies ByTurnTest[])('*ByTurn($angle) => $res', ({ angle, distance, res }) => {
    const meth = unseeded.flip() ? 'moveByTurn' : 'lineByTurn';
    const path = new SvgPath().moveTo(0, 0).moveTo(0, 1)[meth](angle, distance);
    const cmd = path.toArray().at(-1)!;

    for (const [v, val] of cmd.entries()) {
      if (typeof val === 'number') {
        expect(val).toBeCloseTo(res[v - 1] as number);
      }
    }
  });

  type ByTowardTest = { x: number; y: number; distance: number; res: [number, number] };
  test.each([
    { x: 0, y: 100, distance: 1, res: [0, 1] },
    { x: -100, y: 101, distance: 1, res: [-0.7071, 0.7071] },
    { x: -100, y: 1, distance: 1, res: [-1, 0] },
    { x: -100, y: -99, distance: 1, res: [-0.7071, -0.7071] },
    { x: 0, y: -100, distance: 1, res: [0, -1] },
    { x: 100, y: -99, distance: 1, res: [0.7071, -0.7071] },
    { x: 100, y: 1, distance: 1, res: [1, 0] },
    { x: 100, y: 101, distance: 1, res: [0.7071, 0.7071] },
    { x: 0, y: 100, distance: 1, res: [0, 1] },
  ] satisfies ByTowardTest[])('*ByToward($x, $y) => $res', ({ x, y, distance, res }) => {
    const meth = unseeded.flip() ? 'moveByToward' : 'lineByToward';
    const path = new SvgPath().moveTo(0, 0).moveTo(0, 1)[meth](x, y, distance);
    const cmd = path.toArray().at(-1)!;

    for (const [v, val] of cmd.entries()) {
      if (typeof val === 'number') {
        expect(val).toBeCloseTo(res[v - 1] as number);
      }
    }
  });

  test('throws error on invalid start command', () => {
    expect(() => new SvgPath().lineTo(0, 0)).toThrow();
    expect(() => new SvgPath([['l', 0, 0]])).toThrow();
  });

  test('always matching close commands properly', () => {
    const path = new SvgPath()
      .moveTo(0, 0)
      .closePath()
      .closePath()
      .lineByAngle(0, 5)
      .closePath()
      .closePath()
      .moveByAngle(180, 10)
      .closePath()
      .closePath()
      .lineByAngle(0, 15)
      .closePath()
      .closePath();
    const clone = new SvgPath(
      path.toArray().map((cmd) => {
        return [cmd[0] === 'Z' ? 'z' : cmd[0], ...cmd.slice(1)] as PathCommand;
      }),
    );

    expect(path.toString()).toMatchInlineSnapshot(
      `"M 0 0 Z Z l 5 0 Z Z m -10 1.2246467991473533e-15 Z Z l 15 0 Z Z"`,
    );
    expect(clone.toString()).toMatchInlineSnapshot(
      `"M 0 0 z z l 5 0 z z m -10 1.2246467991473533e-15 z z l 15 0 z z"`,
    );
  });

  test('tracks current point accurately after absolute arc and relative h/v commands', () => {
    // After M 10 20 -> A ... 10 30, point should be (10, 30), so moving toward (20, 30) goes +x (angle 0)
    const afterArc = new SvgPath()
      .moveTo(10, 20)
      .ellipticalArcCurveTo(5, 5, 0, 0, 1, 10, 30)
      .lineByToward(20, 30, 1);
    const arcStep = afterArc.toArray().at(-1)!;
    expect(arcStep[0]).toBe('l');
    expect(arcStep[1]).toBeCloseTo(1);
    expect(arcStep[2]).toBeCloseTo(0);

    // After M 10 20 -> h 5 -> v 10, point should be (15, 30), so moving toward (15, 40) goes +y (angle 90)
    const afterHv = new SvgPath()
      .moveTo(10, 20)
      .horizontalLineBy(5)
      .verticalLineBy(10)
      .lineByToward(15, 40, 1);
    const hvStep = afterHv.toArray().at(-1)!;
    expect(hvStep[0]).toBe('l');
    expect(hvStep[1]).toBeCloseTo(0);
    expect(hvStep[2]).toBeCloseTo(1);
  });
});
