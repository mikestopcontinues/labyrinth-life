// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { LayoutSelect, layout, layoutCard, LayoutCardInsert } from './schema';
import { defineHex, Grid, Orientation, rectangle, spiral } from 'honeycomb-grid';
import { cli } from '../utils/cli';

// fns

const createLayoutCards = (
  layoutId: number,
): LayoutCardInsert[] => {
  const BaseHex = defineHex({
    orientation: Orientation.FLAT,
  });

  class Hex extends BaseHex {
    card: Partial<LayoutCardInsert> = {};
  }

  const radius = 6;

  // create hex grid, punching holes as needed
  const grid = new Grid(Hex, spiral({ radius })).filter((hex) => {
    const loc = [hex.q, hex.r, hex.s].sort();

    if (loc[0] === 0 && loc[1] === 0 && loc[2] === 0) {
      return false;
    }

    if (loc[0] === -6 && loc[1] === 0 && loc[2] === 6) {
      return false;
    }

    return true;
  });

  // set entry/exit points
  grid.forEach((hex) => {
    const loc = [hex.q, hex.r, hex.s].sort();

    if (loc[0] === -1 && loc[1] === 0 && loc[2] === 1) {
      hex.card.entry = true;
    }

    if (loc[0] === -5 && loc[1] === 0 && loc[2] === 5) {
      hex.card.exit = true;
    }
  });

  const cards = Array.from(grid).map((hex): LayoutCardInsert => {
    return {
      ...hex.card,
      layout_id: layoutId,
      qrs_q: hex.q,
      qrs_r: hex.r,
      qrs_s: hex.s,
    };
  });

  const radPad = radius;
  const cirPad = radPad * 2 + 1;
  const readout = Array.from({ length: cirPad * 2 }, () => {
    return Array.from({ length: cirPad }, () => ' '.repeat(5));
  });
  grid.traverse(rectangle({
    start: { row: -radPad, col: -radPad },
    width: cirPad,
    height: cirPad,
  })).forEach((hex) => {
    const r = (hex.row + radPad) * 2 + (hex.col % 2 ? 1 : 0);
    const c = hex.col + radPad;
    const key = hex.card.entry ? 'E' : hex.card.exit ? 'X' : ' ';

    readout[r]![c] = cli.gray('◀︎') + cli.bgGray(` ${key} `) + cli.gray('▶');
  });
  readout.forEach((row) => {
    console.info(row.join(''));
  });

  return cards;
};

// export

export const seedMazeLayouts = async (
  db: LibSQLDatabase,
  layoutTable: typeof layout,
  layoutCardTable: typeof layoutCard,
): Promise<LayoutSelect> => {
  const layout = await db.insert(layoutTable)
    .values([{ name: 'honeycomb', canon: true }])
    .returning()
    .get();

  await db.insert(layoutCardTable)
    .values(createLayoutCards(layout.id));

  return layout;
};
