// import

import {
  table,
  type DbClient,
  type MazePathInsert,
  type MazePathSelect,
  type MazeTileInsert,
  type MazeTileSelect,
} from 'db';
import { MazeWalker, type MazePath, type MazeTileGrid, type MazeTileHex } from 'maze/mazeGrid';
import { unseeded, type Random } from 'utils/random';

// vars

// Stay well under SQLite 3.32+'s 32,766 bind-parameter limit per statement
// (mazeTile has 5 bound columns -> 2000 * 5 = 10,000; mazePath has 2 -> 5000 * 2 = 10,000).
const TILE_INSERT_BATCH = 2000;
const PATH_INSERT_BATCH = 5000;

// fns

export const createMazeTiles = (
  grid: MazeTileGrid,
): Array<{ hex: MazeTileHex; insert: MazeTileInsert }> => {
  const inserts: Array<{ hex: MazeTileHex; insert: MazeTileInsert }> = [];

  for (const hex of grid) {
    inserts.push({
      hex,
      insert: {
        maze_card_id: hex.card.id!,
        layout_tile_id: hex.layoutTile.id,
        qrs_q: hex.q,
        qrs_r: hex.r,
        qrs_s: hex.s,
      },
    });
  }

  return inserts;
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
      },
    });
  }

  return inserts;
};

// export

export const seedMazeTiles = async (
  db: DbClient,
  grid: MazeTileGrid,
  rng: Random = unseeded,
): Promise<{ tiles: MazeTileSelect[]; paths: MazePathSelect[] }> => {
  const walker = new MazeWalker(grid, rng);
  walker.make();

  const insertTiles = createMazeTiles(grid);
  const tiles: MazeTileSelect[] = [];

  if (insertTiles.length > 0) {
    const [firstTileQuery, ...restTileQueries] = Array.from(
      { length: Math.ceil(insertTiles.length / TILE_INSERT_BATCH) },
      (_, batchIdx) => {
        const start = batchIdx * TILE_INSERT_BATCH;
        const batch = insertTiles.slice(start, start + TILE_INSERT_BATCH);
        return db
          .insert(table.mazeTile)
          .values(batch.map(({ insert }) => insert))
          .returning();
      },
    );

    const tileBatches = await db.batch([firstTileQuery!, ...restTileQueries]);

    let tileOffset = 0;
    for (const batchResult of tileBatches) {
      for (const row of batchResult) {
        insertTiles[tileOffset++]!.hex.id = row.id;
        tiles.push(row);
      }
    }
  }

  const insertPaths = createMazePaths(grid);
  const paths: MazePathSelect[] = [];

  if (insertPaths.length > 0) {
    const [firstPathQuery, ...restPathQueries] = Array.from(
      { length: Math.ceil(insertPaths.length / PATH_INSERT_BATCH) },
      (_, batchIdx) => {
        const start = batchIdx * PATH_INSERT_BATCH;
        const batch = insertPaths.slice(start, start + PATH_INSERT_BATCH);
        return db
          .insert(table.mazePath)
          .values(batch.map(({ insert }) => insert))
          .returning();
      },
    );

    const pathBatches = await db.batch([firstPathQuery!, ...restPathQueries]);

    let pathOffset = 0;
    for (const batchResult of pathBatches) {
      for (const row of batchResult) {
        insertPaths[pathOffset++]!.path.id = row.id;
        paths.push(row);
      }
    }
  }

  return { tiles, paths };
};
