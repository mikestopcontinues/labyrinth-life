// import

import { EDGE, type DbClient } from 'db';
import type { CardSpinTable } from 'db';

// export

export const seedCardSpins = async (
  db: DbClient,
  table: CardSpinTable,
) => {
  return db.insert(table)
    .values([
      { name: EDGE.N, spin: 0 },
      { name: EDGE.NE, spin: 1 },
      { name: EDGE.SE, spin: 2 },
      { name: EDGE.S, spin: 3 },
      { name: EDGE.SW, spin: 4 },
      { name: EDGE.NW, spin: 5 },
    ])
    .returning();
};
