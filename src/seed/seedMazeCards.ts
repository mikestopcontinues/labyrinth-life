// import

import type { DbClient, Joint } from 'db';
import { type MazeSelect, type MazeCardTable, type LayoutCardSelect, type MazeCardSelect, type MazeCardInsert, joints, HEX_JOINTS } from 'db';
import { createChipLoopRegistry, type Chip, type ChipLoop, type Spin } from 'maze/chipLoopRegistry';
import { MazeCardGrid, MazeCardHex } from 'maze/mazeCardGrid';

// fns

const getChipSpin = (loop: ChipLoop, chip: Chip): Spin | undefined => {
  const spin = loop.indexOf(chip);

  return spin === -1 ? undefined : spin as Spin;
};

const createMazeCards = (
  maze: MazeSelect,
  layoutCards: LayoutCardSelect[],
  mazeChips: Chip[],
): MazeCardInsert[] => {
  const chipRegistry = createChipLoopRegistry(mazeChips);
  const grid = new MazeCardGrid(MazeCardHex);
  grid.setHexes(
    layoutCards.map(lay => MazeCardHex.create(grid, maze, lay)),
  );

  let attempt = 1;
  attempt: while (true) {
    for (const hex of grid) {
      // pick a loop
      const hexPattern = hex.getChipPattern();
      const loop = chipRegistry.generate(hexPattern);

      if (!loop) {
        console.warn(`Attempt ${attempt++} Error: No matching loop found!`);
        grid.reset();
        chipRegistry.reset();
        continue attempt;
      }

      // add loop using the correct spin
      let spinAt: Spin | undefined;
      let chipAt: Spin = 0;

      for (const [i, chip] of hexPattern.entries()) {
        if (!chip) continue;
        spinAt = getChipSpin(loop, chip);

        if (spinAt === undefined) {
          throw new Error('Chip not found in "matching" pattern!');
        }

        chipAt = i as Spin;
        break;
      }

      let spin = spinAt ?? Math.floor(Math.random() * HEX_JOINTS) as Spin;
      spin = (HEX_JOINTS + chipAt - spin) % HEX_JOINTS as Spin;
      hex.setChipLoop(loop, spin);
    }

    break attempt;
  }

  return grid.toArray().map((hex): MazeCardInsert => {
    return {
      maze_id: hex.maze.id,
      layout_card_id: hex.layout.id,
      ...joints.reduce((acc, joint) => {
        if (!hex.getJoint(joint)) console.log(hex);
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
