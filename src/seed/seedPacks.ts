// import

import type { DbClient, PackTable, PackSelect } from 'db';

// export

export const seedPacks = async (
  db: DbClient,
  table: PackTable,
): Promise<PackSelect> => {
  return db.insert(table)
    .values([{ name: 'Canonical Pack', canon: true }])
    .returning()
    .get();
};
