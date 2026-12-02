// import

import { describe, expect, test, vi } from 'vitest';
import { readoutGrid, stringifyGrid } from './grid';
import { Grid, Hex, spiral } from 'honeycomb-grid';
import stripAnsi from 'strip-ansi';

// test

describe('stringifyGrid(grid)', () => {
  test('it should print a grid', () => {
    const grid = new Grid(Hex, spiral({ radius: 2 }));
    const readout = stringifyGrid(grid, (hex) => hex.col + (hex.row % 10));

    expect(stripAnsi(readout)).toMatchInlineSnapshot(`
      "          ◀︎ - ▶          
           ◀︎ - ▶     ◀︎ - ▶     
      ◀︎ - ▶     ◀︎ - ▶          
           ◀︎ - ▶     ◀︎ 0 ▶     
      ◀︎ - ▶     ◀︎ 0 ▶     ◀︎ 2 ▶
           ◀︎ - ▶     ◀︎ 1 ▶     
      ◀︎ - ▶     ◀︎ 1 ▶          
           ◀︎ 0 ▶     ◀︎ 2 ▶     
                ◀︎ 2 ▶          
           ◀︎ 1 ▶     ◀︎ 3 ▶     "
    `);
  });
});

describe('readoutGrid(grid)', () => {
  test('it should print a grid', () => {
    const grid = new Grid(Hex, spiral({ radius: 2 }));
    const logSpy = vi.spyOn(console, 'info').mockImplementation(() => {});

    readoutGrid(grid);

    expect(logSpy).toHaveBeenCalledWith(expect.any(String));
    logSpy.mockRestore();
  });
});
