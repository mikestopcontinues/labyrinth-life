// import

import { describe, test, expect } from 'vitest';
import { getFill, getStroke, TRANSPARENT, WHITE } from './svgStyles';
import type { FillData, StrokeData } from '@svgdotjs/svg.js';

// test

describe('getFill()', () => {
  type Test = {
    color?: string;
    opacity?: number;
    res: FillData;
  };

  test.each([
    { res: { color: TRANSPARENT, opacity: undefined } },
    { color: WHITE, res: { color: WHITE } },
    { color: WHITE, opacity: 1, res: { color: WHITE, opacity: 1 } },
  ] satisfies Test[])('$res', ({ color, opacity, res }) => {
    expect(getFill(color, opacity)).toEqual(res);
  });
});

describe('getStroke()', () => {
  type Test = {
    color?: string;
    width?: number;
    opacity?: number;
    res: StrokeData;
  };

  test.each([
    {
      res: {
        color: TRANSPARENT,
        linecap: 'round',
        linejoin: 'round',
      },
    },
    {
      color: WHITE,
      res: {
        color: WHITE,
        linecap: 'round',
        linejoin: 'round',
      },
    },
    {
      color: WHITE,
      width: 2,
      res: {
        color: WHITE,
        width: 2,
        linecap: 'round',
        linejoin: 'round',
      },
    },
    {
      color: WHITE,
      width: 2,
      opacity: 1,
      res: {
        color: WHITE,
        width: 2,
        opacity: 1,
        linecap: 'round',
        linejoin: 'round',
      },
    },
  ] satisfies Test[])('$res', ({ color, width, opacity, res }) => {
    expect(getStroke(color, width, opacity)).toEqual(res);
  });
});
