// import

import type { DbClient, Joint } from 'db';
import { type MazeSelect, type MazeCardTable, type LayoutCardSelect, type MazeCardSelect, type MazeCardInsert, joints, jointToDirs, HEX_JOINTS } from 'db';
import { defineHex, Grid, Orientation } from 'honeycomb-grid';
import { createChipTree, type Chip, type ChipLoop, type ChipPatternInc, type Spin } from 'maze/chipLoopTree';

// classes

class MazeHex extends defineHex({ orientation: Orientation.FLAT }) {
  grid!: Grid<MazeHex>;
  maze!: MazeSelect;
  layout!: LayoutCardSelect;

  private joints = new Map<Joint, Chip>();

  loop: ChipLoop | undefined;
  spin: 0 | 1 | 2 | 3 | 4 | 5 | undefined;

  static create(
    grid: Grid<MazeHex>,
    maze: MazeSelect,
    layout: LayoutCardSelect,
  ) {
    const hex = new MazeHex({
      q: layout.qrs_q,
      r: layout.qrs_r,
      s: layout.qrs_s,
    });

    hex.grid = grid;
    hex.maze = maze;
    hex.layout = layout;

    return hex;
  }

  setChipLoop(loop: ChipLoop, spin: 0 | 1 | 2 | 3 | 4 | 5) {
    this.loop = loop;
    this.spin = spin;
  }

  getJoint(joint: Joint): Chip | undefined {
    if (this.loop && this.spin) {
      return this.loop.asSpin(this.spin).at(joints.indexOf(joint));
    }

    return this.joints.get(joint);
  }

  getChipPattern(): ChipPatternInc {
    const pattern: ChipPatternInc = Array.from(
      { length: HEX_JOINTS },
      () => undefined,
    );

    for (const [i, joint] of joints.entries()) {
      if (this.getJoint(joint)) {
        pattern[i] = this.getJoint(joint);
        continue;
      }

      for (const [dir, j] of jointToDirs(joint)) {
        const found = this.grid
          .neighborOf(this, dir, { allowOutside: false })
          ?.getJoint(j);
        if (!found) continue;

        this.joints.set(joint, found);
        break;
      }

      pattern[i] = this.getJoint(joint);
    }

    return pattern;
  }

  reset() {
    this.loop = undefined;
    this.spin = undefined;
  }
}

class MazeGrid extends Grid<MazeHex> {
  reset() {
    this.forEach(hex => hex.reset());
  }
}

// fns

const createMazeCards = (
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
  mazeChips: Chip[],
): MazeCardInsert[] => {
  const chipTree = createChipTree(mazeChips);
  const grid = new MazeGrid(MazeHex).setHexes(
    layoutCards.map(lay => MazeHex.create(grid, maze, lay)),
  );

  let attempt = 1;
  attempt: while (true) {
    for (const hex of grid) {
      // pick a loop
      const hexPattern = hex.getChipPattern();
      const loops = chipTree.matchLoops(hexPattern, true);
      const loop = loops.at(Math.floor(Math.random() * loops.length));

      if (!loop) {
        console.warn(`Attempt ${attempt++} Error: No matching loop found!`);
        grid.reset();
        chipTree.reset();
        continue attempt;
      }

      // add loop using the correct spin
      let spinAt: Spin | undefined;
      let chipAt: Spin = 0;

      for (const [i, chip] of hexPattern.entries()) {
        if (!chip) continue;
        spinAt = loop.getSpin(chip);

        if (spinAt === undefined) {
          throw new Error('Chip not found in "matching" pattern!');
        }

        chipAt = i as Spin;
        break;
      }

      let spin = spinAt ?? Math.floor(Math.random() * HEX_JOINTS) as Spin;
      spin = (HEX_JOINTS + chipAt - spin) % 6 as Spin;
      hex.setChipLoop(loop, spin);
      loop.available = false;
    }

    break attempt;
  }

  return grid.toArray().map((hex): MazeCardInsert => {
    return {
      maze_id: hex.maze.id,
      layout_card_id: hex.layout.id,
      ...joints.reduce((acc, joint) => {
        acc[`chip_${joint}_id`] = hex.getJoint(joint)!.id;

        return acc;
      }, {} as Record<`chip_${Joint}_id`, number>),
    };
  });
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
