// import

import type { DbClient } from 'db';
import type { LayoutSelect, LayoutTable } from 'db';

// export

export const seedLayouts = async (
  db: DbClient,
  layoutTable: LayoutTable,
): Promise<LayoutSelect> => {
  return db.insert(layoutTable)
    .values([{ name: 'honeycomb', canon: true }])
    .returning()
    .get();
};
