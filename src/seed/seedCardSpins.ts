// import

import type { DbClient } from 'db';
import type { CardSpinTable } from 'db';

// export

export const seedCardSpins = async (
  db: DbClient,
  table: CardSpinTable,
) => {
  return db.insert(table).values([
    { name: 'nn', spin: 0 },
    { name: 'ne', spin: 1 },
    { name: 'se', spin: 2 },
    { name: 'ss', spin: 3 },
    { name: 'sw', spin: 4 },
    { name: 'nw', spin: 5 },
  ]).returning();
};
