// import

import { rectangle, type Grid, type Hex } from 'honeycomb-grid';
import { cli } from './cli';

// types

// fns

export function readout<H extends Hex>(
  grid: Grid<H>,
) {
  let radius = 0;
  let circum = 0;
  for (const hex of grid) {
    radius = Math.max(radius, Math.abs(hex.q), Math.abs(hex.r));
    circum = radius * 2 + 1;
  }

  const readout = Array.from({ length: circum * 2 }, () => {
    return Array.from({ length: circum }, () => ' '.repeat(1));
  });

  grid.traverse(rectangle({
    start: { row: -radius, col: -radius },
    width: circum, height: circum,
  })).forEach((hex) => {
    const r = (hex.row + radius) * 2 + (hex.col % 2 ? 1 : 0);
    const c = hex.col + radius;

    readout[r]![c] = cli.gray('■');
  });

  readout.forEach((row) => {
    console.info(row.join(''));
  });
}

export function readoutWithIdent<H extends Hex>(
  grid: Grid<H>,
  identFn: (hex: H) => string = () => ' ',
) {
  let radius = 0;
  let circum = 0;
  for (const hex of grid) {
    radius = Math.max(radius, Math.abs(hex.q), Math.abs(hex.r));
    circum = radius * 2 + 1;
  }

  const readout = Array.from({ length: circum * 2 }, () => {
    return Array.from({ length: circum }, () => ' '.repeat(5));
  });

  grid.traverse(rectangle({
    start: { row: -radius, col: -radius },
    width: circum, height: circum,
  })).forEach((hex) => {
    const r = (hex.row + radius) * 2 + (hex.col % 2 ? 1 : 0);
    const c = hex.col + radius;
    const key = identFn(hex).slice(0, 1);

    readout[r]![c] = [
      cli.gray('◀︎'),
      cli.bgGray(` ${key} `),
      cli.gray('▶'),
    ].join('');
  });

  readout.forEach((row) => {
    console.info(row.join(''));
  });
}
