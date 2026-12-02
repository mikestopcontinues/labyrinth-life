// import

import { table, type DbClient, type MazePathInsert, type MazePathSelect, type MazePathTable, type MazeTileInsert, type MazeTileSelect, type MazeTileTable } from 'db';
import { MazeTileGrid, MazeWalker, type MazePath, type MazeTileHex } from 'maze/mazeGrid';
import { unseeded, type Random } from 'utils/random';

// fns

export const createMazeTiles = (
  grid: MazeTileGrid,
): Array<{ hex: MazeTileHex; insert: MazeTileInsert }> => {
  return grid.toArray().map((hex) => {
    return {
      hex,
      insert: {
        maze_card_id: hex.card.id!,
        layout_tile_id: hex.layoutTile.id,
        qrs_q: hex.q,
        qrs_r: hex.r,
        qrs_s: hex.s,
      },
    };
  });
};

export const createMazePaths = (
  grid: MazeTileGrid,
): Array<{ path: MazePath; insert: MazePathInsert }> => {
  const inserts: Array<{ path: MazePath; insert: MazePathInsert }> = [];

  for (const path of grid.getPaths('path')) {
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
  grid: MazeTileGrid,
  rng: Random = unseeded,
) => {
  const walker = new MazeWalker(grid, rng);
  walker.make();

  const insertTiles = createMazeTiles(grid);

  const tiles: MazeTileSelect[] = [];
  while (insertTiles.length) {
    const theseInserts = insertTiles.splice(0, 100);
    const results = await db.insert(table.mazeTile)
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
    const results = await db.insert(table.mazePath)
      .values(theseInserts.map(({ insert }) => insert))
      .returning();

    for (const [i, insert] of theseInserts.entries()) {
      insert.path.id = results[i]!.id;
    }

    paths.push(...results);
  }

  return { tiles, paths };
};
