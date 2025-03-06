// import

import type { DbClient } from 'db';
import type { LayoutSelect, MazeSelect, MazeTable } from 'db';

// export

export const seedMazes = async (
  db: DbClient,
  table: MazeTable,
  layout: LayoutSelect,
): Promise<MazeSelect> => {
  return db.insert(table)
    .values([{ layout_id: layout.id, canon: true }])
    .returning()
    .get();
};
