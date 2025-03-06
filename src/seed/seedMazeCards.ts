// import

import type { DbClient } from 'db';
import { type MazeSelect, type MazeCardTable, type LayoutCardSelect, type MazeCardSelect, type MazeCardInsert, type Joint, joints, jointToDirs, flipDir } from 'db';
import { defineHex, Direction, Grid, Orientation } from 'honeycomb-grid';
import { createChipTree, type Chip, type ChipLoop } from 'maze/chipLoopTree';

// types

// classes

class HexJoint {
  chip: Chip | undefined;
  dir: Direction.E | Direction.W | undefined;
}

class Hex extends defineHex({ orientation: Orientation.FLAT }) {
  mazeId!: number;
  layout!: LayoutCardSelect;
  loop: ChipLoop | undefined = undefined;

  static create(maze: MazeSelect, layout: LayoutCardSelect) {
    const hex = new Hex({
      q: layout.qrs_q,
      r: layout.qrs_r,
      s: layout.qrs_s,
    });
    hex.mazeId = maze.id;
    hex.layout = layout;

    return hex;
  }
}

// fns

const createMazeCards = (
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
  mazeChips: Chip[],
): MazeCardInsert[] => {
  const chipTree = createChipTree(mazeChips);

  const grid = new Grid(Hex, layoutCards.map((card) => {
    return Hex.create(maze, card);
  }));

  attempt: while (true) {
    // loop through cards
    for (const hex of grid.toArray()) {
      const loop = chipTree.getPrefix(hex.getPrefix()).getUnusedLoop();

      if (!loop) {
        chipTree.reset();
        continue attempt;
      }

      loop.available = false;
      hex.loop = loop;
    }
    // select a random loop that matches existing requirements
    // if no loop found, reset and try again
    // if loop found, apply to card
    // if all cards are full, return

    break attempt;
  }
};

// export

export const seedMazeCards = async (
  db: DbClient,
  table: MazeCardTable,
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
  mazeChips: Chip[],
): Promise<MazeCardSelect[]> => {
  return db.insert(table)
    .values(createMazeCards(maze, layoutCards, mazeChips))
    .returning()
    .all();
};
