// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { LayoutSelect, MazeSelect, MazeTable } from './schema';

// export

export const seedMazes = async (
  db: LibSQLDatabase,
  table: MazeTable,
  layout: LayoutSelect,
): Promise<MazeSelect> => {
  return db.insert(table)
    .values([{ layout_id: layout.id, canon: true }])
    .returning()
    .get();
};
