// import

import type { DbClient, MazePathInsert, MazePathSelect, MazePathTable, MazeTileInsert, MazeTileSelect, MazeTileTable } from 'db';
import { MazeTileGrid, MazeWalker, type MazePath, type MazeTileHex } from 'maze/mazeGrid';

// fns

const createMazeTiles = (
  grid: MazeTileGrid,
): Array<{ hex: MazeTileHex; insert: MazeTileInsert }> => {
  return grid.toArray().map((hex) => {
    return {
      hex,
      insert: {
        maze_card_id: hex.card.id!,
        qrs_q: hex.q,
        qrs_r: hex.r,
        qrs_s: hex.s,
      },
    };
  });
};

const createMazePaths = (
  grid: MazeTileGrid,
): Array<{ path: MazePath; insert: MazePathInsert }> => {
  const inserts: Array<{ path: MazePath; insert: MazePathInsert }> = [];

  for (const path of grid.getPaths()) {
    if (path.status !== 'path') continue;

    inserts.push({
      path,
      insert: {
        tile_1_id: path.tile1.id!,
        tile_2_id: path.tile2?.id,
      }
    });
  }

  return inserts;
};

// export

export const seedMazeTiles = async (
  db: DbClient,
  mazeTileTable: MazeTileTable,
  mazePathTable: MazePathTable,
  grid: MazeTileGrid,
) => {
  const walker = new MazeWalker(grid);
  walker.make();

  const insertTiles = createMazeTiles(grid);

  const tiles: MazeTileSelect[] = [];
  while (insertTiles.length) {
    const theseInserts = insertTiles.splice(0, 100);
    const results = await db.insert(mazeTileTable)
      .values(theseInserts.map(({ insert }) => insert))
      .returning();

    for (const [i, insert] of theseInserts.entries()) {
      insert.hex.id = results[i]!.id;
    }

    tiles.push(...results);
  }

  const insertPaths = createMazePaths(grid);
  const paths: MazePathSelect[] = [];
  while (insertPaths.length) {
    const theseInserts = insertPaths.splice(0, 100);
    const results = await db.insert(mazePathTable)
      .values(theseInserts.map(({ insert }) => insert))
      .returning();

    for (const [i, insert] of theseInserts.entries()) {
      insert.path.id = results[i]!.id;
    }

    paths.push(...results);
  }

  return { tiles, paths };
};
