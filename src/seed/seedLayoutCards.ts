// import

import type { DbClient } from 'db';
import { type LayoutSelect, type LayoutCardInsert, type LayoutCardSelect, edges, type LayoutCardTable, edgeToDir } from 'db';
import { spiral } from 'honeycomb-grid';
import { LayoutCardGrid, LayoutCardHex } from 'maze/layoutCardGrid';
import { readoutWithIdent } from 'utils/grid';

// fns

const createLayoutCards = (
  layoutId: number,
): LayoutCardInsert[] => {
  const radius = 6;

  // create hex grid, punching holes as needed
  const grid = new LayoutCardGrid(LayoutCardHex, spiral({ radius })).filter((hex) => {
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
      const edge = edges.find((edge) => {
        return !grid.neighborOf(hex, edgeToDir(edge), { allowOutside: false });
      })!;
      hex.card[`edge_${edge}`] = 'entry';
    }

    if (loc[0] === -5 && loc[1] === 0 && loc[2] === 5) {
      const edge = edges.find((edge) => {
        return !grid.neighborOf(hex, edgeToDir(edge), { allowOutside: false });
      })!;
      hex.card[`edge_${edge}`] = 'exit';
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

  readoutWithIdent(grid, (hex) => {
    return hex.entry ? 'E' : hex.exit ? 'X' : ' ';
  });

  return cards;
};

// export

export const seedLayoutCards = async (
  db: DbClient,
  layoutCardTable: LayoutCardTable,
  layout: LayoutSelect,
): Promise<LayoutCardSelect[]> => {
  return db.insert(layoutCardTable)
    .values(createLayoutCards(layout.id))
    .returning()
    .all();
};
