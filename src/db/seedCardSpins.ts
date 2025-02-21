// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { CardSpinTable } from './schema';

// export

export const seedCardSpins = async (
  db: LibSQLDatabase,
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
