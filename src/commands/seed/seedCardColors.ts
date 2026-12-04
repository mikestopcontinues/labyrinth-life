// import

import { CANONICAL_THEME, POWER_NAMES, type ResolvedTheme } from '@labyrinth-life/engine';
import type { CardColorInsert } from 'db';

// fns

export const createCardColors = (theme: ResolvedTheme = CANONICAL_THEME): CardColorInsert[] => {
  return POWER_NAMES.map((powerName): CardColorInsert => {
    const color = theme.style.colors[powerName];
    if (!color) {
      throw new Error(`Theme "${theme.id}" is missing style.colors entry for "${powerName}".`);
    }
    return {
      name: color.name,
      oklch_l: color.oklch[0],
      oklch_c: color.oklch[1],
      oklch_h: color.oklch[2],
    };
  });
};
