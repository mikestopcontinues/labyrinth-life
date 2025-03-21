// import

import { describe, test, expect } from 'vitest';
import { LayoutCardGrid, LayoutCardHex, LayoutTileGrid, LayoutTileHex } from './layoutGrid';
import { Direction } from 'honeycomb-grid';

// test

describe('new LayoutCardHex()', () => {
  test('.entry', () => {
    const hex = new LayoutCardHex();
    expect(hex.entry).toBe(false);
    hex.card = { edge_nn: 'entry' };
    expect(hex.entry).toBe(true);
  });

  test('.exit', () => {
    const hex = new LayoutCardHex();
    expect(hex.exit).toBe(false);
    hex.card = { edge_nn: 'exit' };
    expect(hex.exit).toBe(true);
  });
});

describe('new LayoutCardGrid()', () => {
  test('basic test', () => {
    const grid = new LayoutCardGrid([{ q: 0, r: 0 }]);

    expect(grid.toArray()).length(1);
    expect(grid.toArray()[0]).toBeInstanceOf(LayoutCardHex);
  });
});

describe('new LayoutTileHex()', () => {
  type DirTest = { col: number; row: number; res: Direction | null };

  test.each([
    { col: 0, row: 0, res: null },
    { col: 1, row: 0, res: Direction.N },
    { col: 2, row: 0, res: null },
    { col: 3, row: 0, res: Direction.N },
    { col: 4, row: 0, res: null },
    { col: 5, row: 0, res: Direction.N },

    { col: 0, row: 1, res: Direction.S },
    { col: 1, row: 1, res: null },
    { col: 2, row: 1, res: Direction.S },
    { col: 3, row: 1, res: null },
    { col: 4, row: 1, res: Direction.S },
    { col: 5, row: 1, res: null },

    { col: 0, row: 2, res: Direction.N },
    { col: 1, row: 2, res: Direction.S },
    { col: 2, row: 2, res: Direction.N },
    { col: 3, row: 2, res: Direction.S },
    { col: 4, row: 2, res: Direction.N },
    { col: 5, row: 2, res: Direction.S },

    { col: 0, row: 3, res: null },
    { col: 1, row: 3, res: Direction.N },
    { col: 2, row: 3, res: null },
    { col: 3, row: 3, res: Direction.N },
    { col: 4, row: 3, res: null },
    { col: 5, row: 3, res: Direction.N },
  ] satisfies DirTest[])('.getDir()', ({ col, row, res }) => {
    const hex = new LayoutTileHex({ col, row });
    expect(hex.getDir()).toBe(res);
  });
});

describe('new LayoutTileGrid()', () => {
  test('basic test', () => {
    const grid = new LayoutTileGrid([{ q: 0, r: 0 }]);

    expect(grid.toArray()).length(1);
    expect(grid.toArray()[0]).toBeInstanceOf(LayoutTileHex);
  });
});
