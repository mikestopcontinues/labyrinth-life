// import

import type { CardColorInsert } from 'db';

// vars

const COLOR_NAMES = [
  // do not sort
  'red',
  'peach',
  'orange',
  'amber',
  'yellow',
  'lime',
  'green',
  'emerald',
  'teal',
  'cyan',
  'sky',
  'blue',
  'violet',
  'purple',
  'fuchsia',
  'pink',
] as const;

// fns

export const createCardColors = (): CardColorInsert[] => {
  return COLOR_NAMES.map((name, i): CardColorInsert => ({
    name,
    oklch_l: 0.625,
    oklch_c: 0.09,
    oklch_h: (i * 360) / COLOR_NAMES.length,
  }));
};
