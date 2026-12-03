// import

import type { CardColorInsert } from 'db';

// vars

const CARD_COLORS: readonly CardColorInsert[] = [
  // do not sort — order pairs with createGamePowers() (even index = pastel, odd index = bold)
  { name: 'blush', oklch_l: 0.892, oklch_c: 0.068, oklch_h: 345 },
  { name: 'coral', oklch_l: 0.812, oklch_c: 0.106, oklch_h: 23 },
  { name: 'peach', oklch_l: 0.903, oklch_c: 0.05, oklch_h: 23 },
  { name: 'orange', oklch_l: 0.807, oklch_c: 0.1378, oklch_h: 62 },
  { name: 'apricot', oklch_l: 0.883, oklch_c: 0.0651, oklch_h: 62 },
  { name: 'gold', oklch_l: 0.856, oklch_c: 0.175, oklch_h: 91 },
  { name: 'yellow', oklch_l: 0.945, oklch_c: 0.07, oklch_h: 97.2 },
  { name: 'green', oklch_l: 0.822, oklch_c: 0.1559, oklch_h: 139 },
  { name: 'mint', oklch_l: 0.908, oklch_c: 0.0546, oklch_h: 139 },
  { name: 'aqua', oklch_l: 0.853, oklch_c: 0.1415, oklch_h: 203.1 },
  { name: 'ice', oklch_l: 0.899, oklch_c: 0.0617, oklch_h: 203.1 },
  { name: 'blue', oklch_l: 0.824, oklch_c: 0.0886, oklch_h: 257 },
  { name: 'periwinkle', oklch_l: 0.898, oklch_c: 0.0501, oklch_h: 257 },
  { name: 'orchid', oklch_l: 0.853, oklch_c: 0.0958, oklch_h: 309 },
  { name: 'lavender', oklch_l: 0.912, oklch_c: 0.0559, oklch_h: 309 },
  { name: 'rose', oklch_l: 0.83, oklch_c: 0.119, oklch_h: 345 },
];

// fns

export const createCardColors = (): CardColorInsert[] => {
  return CARD_COLORS.map((color): CardColorInsert => ({ ...color }));
};
