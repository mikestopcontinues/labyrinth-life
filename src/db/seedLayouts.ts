// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { LayoutSelect, LayoutTable } from './schema';

// export

export const seedLayouts = async (
  db: LibSQLDatabase,
  layoutTable: LayoutTable,
): Promise<LayoutSelect> => {
  return db.insert(layoutTable)
    .values([{ name: 'honeycomb', canon: true }])
    .returning()
    .get();
};
