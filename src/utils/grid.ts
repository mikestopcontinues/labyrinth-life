// import

import {
  rectangle,
  type Grid,
  type Hex,
  type HexCoordinates,
  type Traverser,
} from 'honeycomb-grid';
import { cli } from './cli';

// types

type Stringable = string | { toString: () => string };
type IdentFn<H extends Hex = Hex> = (hex: H) => Stringable;

export type GridInput<H extends Hex = Hex> =
  | Traverser<H>
  | Traverser<H>[]
  | Iterable<H | HexCoordinates>;

// fns

const emptyFn: IdentFn = () => ' ';

export function stringifyGrid<H extends Hex>(grid: Grid<H>, identFn?: IdentFn<H>): string {
  identFn ??= emptyFn;
  let radius = 0;
  let circum = 0;
  for (const hex of grid) {
    radius = Math.max(radius, Math.abs(hex.q), Math.abs(hex.r));
    circum = radius * 2 + 1;
  }

  const readout = Array.from({ length: circum * 2 }, () => {
    return Array.from({ length: circum }, () => ' '.repeat(5));
  });

  grid
    .traverse(
      rectangle({
        start: { row: -radius, col: -radius },
        width: circum,
        height: circum,
      }),
    )
    .forEach((hex) => {
      const r = (hex.row + radius) * 2 + (hex.col % 2 ? 1 : 0);
      const c = hex.col + radius;
      const key = identFn(hex).toString().slice(0, 1);

      readout[r]![c] = [cli.gray('◀︎'), cli.bgGray(` ${key} `), cli.gray('▶')].join('');
    });

  return readout.map((row) => row.join('')).join('\n');
}

export function readoutGrid<H extends Hex>(grid: Grid<H>, identFn?: IdentFn<H>) {
  console.info(stringifyGrid(grid, identFn));
}
