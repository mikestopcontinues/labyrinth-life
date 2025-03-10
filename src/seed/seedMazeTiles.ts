// import

import type { DbClient, LayoutCardSelect, LayoutTileSelect, MazeCardSelect, MazePathTable, MazeTileInsert, MazeTileSelect, MazeTileTable } from 'db';
import { MazeTileGrid, MazeTileHex } from 'maze/mazeTileGrid';
import { indexBy } from 'utils/rambo';

// fns

const createMazeTileGrid = (
  layoutCards: LayoutCardSelect[],
  mazeCards: MazeCardSelect[],
  layoutTiles: LayoutTileSelect[],
): MazeTileGrid => {
  const grid = new MazeTileGrid(MazeTileHex);
  const layoutCardsById = indexBy(layoutCards, card => card.id);

  let i = 0;
  grid.setHexes(mazeCards.flatMap((card) => {
    return layoutTiles.map((tile) => {
      return MazeTileHex.create(i++, grid,
        layoutCardsById[card.layout_card_id]!, card, tile);
    });
  }));

  return grid;
};

const createMazeTiles = (
  grid: MazeTileGrid,
): MazeTileInsert[] => {
  return grid.toArray().map((hex): MazeTileInsert => {
    return {
      id: hex.id,
      maze_card_id: hex.card.id,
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
  layoutCards: LayoutCardSelect[],
  mazeCards: MazeCardSelect[],
  layoutTiles: LayoutTileSelect[],
) => {
  const tileGrid = createMazeTileGrid(layoutCards, mazeCards, layoutTiles);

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
