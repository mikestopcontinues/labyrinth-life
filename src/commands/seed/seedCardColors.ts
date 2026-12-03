// import

import type { CardColorInsert } from 'db';

// vars

const CARD_COLORS: readonly CardColorInsert[] = [
  // do not sort — order pairs with createGamePowers() (even index = pastel, odd index = bold)
  { name: 'blush', oklch_l: 0.891, oklch_c: 0.0672, oklch_h: 349.9 },
  { name: 'coral', oklch_l: 0.813, oklch_c: 0.1065, oklch_h: 32 },
  { name: 'peach', oklch_l: 0.905, oklch_c: 0.0496, oklch_h: 32 },
  { name: 'orange', oklch_l: 0.799, oklch_c: 0.1443, oklch_h: 62 },
  { name: 'apricot', oklch_l: 0.883, oklch_c: 0.0651, oklch_h: 62 },
  { name: 'gold', oklch_l: 0.856, oklch_c: 0.175, oklch_h: 91 },
  { name: 'yellow', oklch_l: 0.945, oklch_c: 0.07, oklch_h: 97.2 },
  { name: 'green', oklch_l: 0.804, oklch_c: 0.1559, oklch_h: 139 },
  { name: 'mint', oklch_l: 0.908, oklch_c: 0.0546, oklch_h: 139 },
  { name: 'aqua', oklch_l: 0.831, oklch_c: 0.1415, oklch_h: 203.1 },
  { name: 'ice', oklch_l: 0.899, oklch_c: 0.0617, oklch_h: 203.1 },
  { name: 'blue', oklch_l: 0.814, oklch_c: 0.0941, oklch_h: 257 },
  { name: 'periwinkle', oklch_l: 0.898, oklch_c: 0.0501, oklch_h: 257 },
  { name: 'orchid', oklch_l: 0.847, oklch_c: 0.1003, oklch_h: 309 },
  { name: 'lavender', oklch_l: 0.912, oklch_c: 0.0559, oklch_h: 309 },
  { name: 'rose', oklch_l: 0.811, oklch_c: 0.1275, oklch_h: 349.9 },
];

// fns

export const createCardColors = (): CardColorInsert[] => {
  return CARD_COLORS.map((color): CardColorInsert => ({ ...color }));
};
