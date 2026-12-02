// import

import type { LayoutTileInsert } from 'db';
import { Direction, rectangle, ring } from 'honeycomb-grid';
import { LayoutTileGrid, LayoutTileHex } from 'maze/layoutGrid';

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
      width: 17,
      height: 24,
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

export const createLayoutTiles = (): LayoutTileInsert[] => {
  const grid = createLayoutTileGrid();

  return grid.toArray().map((hex) => {
    return {
      design: 'full',
      qrs_q: hex.q,
      qrs_r: hex.r,
      qrs_s: hex.s,
    };
  });
};
