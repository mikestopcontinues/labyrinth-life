// import

import type { DbClient, GameTileInsert } from 'db';
import type { GameTileTable } from 'db';

// fns

const createGameTiles = (): GameTileInsert[] => {
  return [
    { name: 'wall', path_nn: false, path_se: false, path_sw: false },
    { name: 'loop', path_nn: false, path_se: true, path_sw: true },
    { name: 'east', path_nn: true, path_se: true, path_sw: false },
    { name: 'west', path_nn: true, path_se: false, path_sw: true },
    { name: 'fork', path_nn: true, path_se: true, path_sw: true },
  ];
};

// export

export const seedGameTiles = async (
  db: DbClient,
  table: GameTileTable,
) => {
  return db.insert(table)
    .values(createGameTiles())
    .returning();
};
