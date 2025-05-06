// import

import { EDGE } from 'db';
import type { CardSpinInsert } from 'db';

// fns

export const createCardSpins = (): CardSpinInsert[] => {
  return [
    { name: EDGE.N, spin: 0 },
    { name: EDGE.NE, spin: 1 },
    { name: EDGE.SE, spin: 2 },
    { name: EDGE.S, spin: 3 },
    { name: EDGE.SW, spin: 4 },
    { name: EDGE.NW, spin: 5 },
  ];
};
