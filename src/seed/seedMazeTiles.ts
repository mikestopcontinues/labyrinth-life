// import

import type { DbClient, LayoutTileSelect, MazeCardSelect, MazePathTable, MazeTileInsert, MazeTileSelect, MazeTileTable } from 'db';
import { MazeTileGrid, MazeTileHex, type MazeCardHex } from 'maze/mazeGrid';

// fns

const createMazeTileGrid = (
  mazeCards: MazeCardHex[],
  layoutTiles: LayoutTileSelect[],
): MazeTileGrid => {
  const grid = new MazeTileGrid();

  grid.setHexes(mazeCards.flatMap((card) => {
    return layoutTiles.map((tile) => {
      return MazeTileHex.create(grid, card, tile);
    });
  }));

  return grid;
};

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
  mazeCards: MazeCardSelect[],
  layoutTiles: LayoutTileSelect[],
) => {
  const tileGrid = createMazeTileGrid(mazeCards as unknown as MazeCardHex[], layoutTiles);

  const inserts = createMazeTiles(tileGrid);
  const tiles: MazeTileSelect[] = [];
  while (inserts.length) {
    tiles.push(
      ...await db.insert(mazeTileTable)
        .values(inserts.splice(0, 100))
        .returning(),
    );
  }
};
