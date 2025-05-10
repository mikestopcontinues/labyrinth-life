// import

import type { FillData, StrokeData } from '@svgdotjs/svg.js';
import chroma from 'chroma-js';

// vars

export const TRANSPARENT = 'transparent';
export const WHITE = '#ffffff';
export const BLACK = '#000000';
export const PATH_COLOR = chroma.oklch(0.7675, 0.005, 360 * 8 / 16).css('oklch');

// fns

export const getFill = (
  color: string = TRANSPARENT,
  opacity?: number,
): FillData => {
  return {
    color,
    opacity,
  };
};

export const getStroke = (
  color: string = TRANSPARENT,
  width?: number,
  opacity?: number,
): StrokeData => {
  return {
    color,
    width,
    opacity,
    linecap: 'round',
    linejoin: 'round',
  };
};
