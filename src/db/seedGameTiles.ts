// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { gameTile } from './schema';

// export

export const seedGameTiles = async (
  db: LibSQLDatabase,
  table: typeof gameTile,
) => {
  return db.insert(table).values([
    { name: 'wall', path_nn: false, path_se: false, path_sw: false },
    { name: 'loop', path_nn: false, path_se: true, path_sw: true },
    { name: 'east', path_nn: true, path_se: true, path_sw: false },
    { name: 'west', path_nn: true, path_se: false, path_sw: true },
    { name: 'fork', path_nn: true, path_se: true, path_sw: true },
  ]).returning();
};
