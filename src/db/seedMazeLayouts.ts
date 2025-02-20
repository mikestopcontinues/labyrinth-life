// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { LayoutSelect, layout, layoutCard, LayoutCardInsert } from './schema';
import { defineHex, Direction, Grid, Orientation, rectangle, spiral } from 'honeycomb-grid';
import { desc } from 'drizzle-orm';
import { cli } from '../utils/cli';

// fns

const createLayoutCards = (
  layoutId: number,
  firstCardId = 0,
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

  // set card ids and entry/exit points
  let id = firstCardId;
  grid.forEach((hex) => {
    hex.card.id = id++;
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
      card_nn_id: grid.neighborOf(hex, Direction.N).card?.id,
      card_ne_id: grid.neighborOf(hex, Direction.NE).card?.id,
      card_se_id: grid.neighborOf(hex, Direction.SE).card?.id,
      card_ss_id: grid.neighborOf(hex, Direction.S).card?.id,
      card_sw_id: grid.neighborOf(hex, Direction.SW).card?.id,
      card_nw_id: grid.neighborOf(hex, Direction.NW).card?.id,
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

    readout[r]![c]
      = cli.gray('◀︎')
        + cli.bgGray(cli.bold(hex.card.id!.toString().padStart(3, ' ')))
        + cli.gray('▶');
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
  const latestCard = await db
    .select({ id: layoutCardTable.id })
    .from(layoutCardTable)
    .orderBy(desc(layoutCardTable.id))
    .limit(1)
    .get();

  await db.insert(layoutCardTable)
    .values(createLayoutCards(layout.id, latestCard?.id));

  return layout;
};
