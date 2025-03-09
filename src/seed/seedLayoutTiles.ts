// import

import type { DbClient, LayoutCardSelect, LayoutTileInsert, LayoutTileSelect, LayoutTileTable } from 'db';
import { defineHex, Direction, Grid, line, Orientation, rectangle, ring, hexToOffset } from 'honeycomb-grid';
import { readout, readoutWithIdent } from 'utils/grid';

// class

class TileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  getDir(): Direction.N | Direction.S | null {
    const { col: x, row: y } = hexToOffset(this);
    const xMod = (x + 222_222_222) % 2;
    const yMod = (y + 333_333_333) % 3;

    if (xMod === 0) {
      switch (yMod) {
        case 0: return null;
        case 1: return Direction.S;
        case 2: return Direction.N;
      }
    } else {
      switch (yMod) {
        case 0: return Direction.N;
        case 1: return null;
        case 2: return Direction.S;
      }
    }

    throw new Error();
  }
}

class TileGrid extends Grid<TileHex> {}

// fns

const createLayoutTilesForCard = (): LayoutTileInsert[] => {
  let grid = new TileGrid(TileHex, [
    ring<TileHex>({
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
      new TileHex({ q: -r, r: -s, s: -q }),
      new TileHex({ q: -s, r: -q, s: -r }),
    ]);
  });

  grid = grid.filter((hex) => {
    return typeof hex.getDir() === 'number';
  });

  readoutWithIdent(grid, (hex) => {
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
