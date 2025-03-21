// import

import type { DbClient, LayoutTileInsert, LayoutTileSelect, LayoutTileTable } from 'db';
import { Direction, rectangle, ring } from 'honeycomb-grid';
import { LayoutTileGrid, LayoutTileHex } from 'maze/layoutGrid';
import { readoutGrid } from 'utils/grid';

// fns

export const createLayoutTileGrid = (): LayoutTileGrid => {
  let grid = new LayoutTileGrid([
    ring<LayoutTileHex>({
      center: { q: 0, r: 0 },
      start: { q: 1, r: 0, s: 0 },
    }),
    rectangle({
      direction: Direction.E,
      start: { q: -8, r: -8 },
      width: 17, height: 24,
    }),
  ]);

  grid.forEach((hex) => {
    const { q, r, s } = hex;

    grid.setHexes([
      new LayoutTileHex({ q: -r, r: -s, s: -q }),
      new LayoutTileHex({ q: -s, r: -q, s: -r }),
    ]);
  });

  grid = grid.filter((hex) => {
    return typeof hex.getDir() === 'number';
  });

  return grid;
};

const createLayoutTilesForCard = (): LayoutTileInsert[] => {
  const grid = createLayoutTileGrid();

  readoutGrid(grid, (hex) => {
    switch (hex.getDir()) {
      case Direction.N: return '▲';
      case Direction.S: return '▼';
      case null: return ' ';
    }
  });

  return grid.toArray().map((hex) => {
    return {
      design: 'full',
      qrs_q: hex.q,
      qrs_r: hex.r,
      qrs_s: hex.s,
    };
  });
};

// export

export const seedLayoutTiles = async (
  db: DbClient,
  table: LayoutTileTable,
): Promise<LayoutTileSelect[]> => {
  return db.insert(table)
    .values(createLayoutTilesForCard())
    .returning();
};
