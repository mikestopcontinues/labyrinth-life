// import

import type { DbClient, MazePathTable, MazeTileInsert, MazeTileSelect, MazeTileTable } from 'db';
import { MazeTileGrid } from 'maze/mazeGrid';

// fns

const createMazeTiles = (
  grid: MazeTileGrid,
): MazeTileInsert[] => {
  return grid.toArray().map((hex): MazeTileInsert => {
    return {
      maze_card_id: hex.card.id!,
      qrs_q: hex.q,
      qrs_r: hex.r,
      qrs_s: hex.s,
    };
  });
};

// export

export const seedMazeTiles = async (
  db: DbClient,
  mazeTileTable: MazeTileTable,
  mazePathTable: MazePathTable,
  grid: MazeTileGrid,
) => {
  const inserts = createMazeTiles(grid);
  const tiles: MazeTileSelect[] = [];
  while (inserts.length) {
    tiles.push(
      ...await db.insert(mazeTileTable)
        .values(inserts.splice(0, 100))
        .returning(),
    );
  }
};
