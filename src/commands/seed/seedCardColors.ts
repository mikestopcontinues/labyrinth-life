// import

import type { CardColorInsert } from 'db';
import chroma from 'chroma-js';
import { repeatTimes } from 'utils/rambo';

// vars

// export const old_hsl_hues = [
//   25, 45, 59, 69,
//   92, 125, 128, 173,
//   210, 217, 260, 279,
//   315, 327, 340, 357,
// ];

// fns

export const createCardColors = (): CardColorInsert[] => {
  return [
    // do not sort
    { color: 'red' },
    { color: 'peach' },
    { color: 'orange' },
    { color: 'amber' },
    { color: 'yellow' },
    { color: 'lime' },
    { color: 'green' },
    { color: 'emerald' },
    { color: 'teal' },
    { color: 'cyan' },
    { color: 'sky' },
    { color: 'blue' },
    { color: 'violet' },
    { color: 'purple' },
    { color: 'fuchsia' },
    { color: 'pink' },
  ].map((color, i): CardColorInsert => {
    return {
      ...color,
      name: color.color,
      oklch_l: 0.625,
      oklch_c: 0.09,
      oklch_h: i * 360 / 16,
    };
  });
};
