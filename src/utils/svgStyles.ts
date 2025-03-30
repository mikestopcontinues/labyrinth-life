// import

import type { FillData, StrokeData } from '@svgdotjs/svg.js';

// vars

export const WHITE = '#ffffff';
export const BLACK = '#000000';
export const TRANSPARENT = 'transparent';
export const PATH_COLOR = '#cccccc';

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
