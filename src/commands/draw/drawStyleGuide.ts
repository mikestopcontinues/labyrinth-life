// import

import type { Svg } from '@svgdotjs/svg.js';
import type { PackData } from 'model/packData';
import { createCardSvg, type DrawCardOpts } from './drawBaseCard';
import { createGamePower } from './drawGameCard';

// vars

// fns

// export

export const drawStyleGuide = (
  opts: DrawCardOpts,
  data: PackData,
): Svg => {
  const svg = createCardSvg(opts);
  const colors = data.cardColorById;

  for (const power of data.gamePowers) {
    const color = colors.get(power.color_id)!;
    const badge = createGamePower(opts, power, color, true);
    svg.add(badge);
  }

  return svg;
};
