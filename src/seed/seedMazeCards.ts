// import

import type { DbClient, Joint } from 'db';
import { type MazeCardTable, type MazeCardSelect, type MazeCardInsert, joints, HEX_JOINTS } from 'db';
import { createChipLoopRegistry, type Chip, type ChipLoop, type Spin } from 'maze/chipLoopRegistry';
import { MazeCardGrid, type MazeCardHex } from 'maze/mazeGrid';
import { unseeded } from 'utils/random';

// fns

const getChipSpin = (loop: ChipLoop, chip: Chip): Spin | undefined => {
  const spin = loop.indexOf(chip);

  return spin === -1 ? undefined : spin as Spin;
};

const createMazeCards = (
  grid: MazeCardGrid,
  mazeChips: Chip[],
): Array<{ hex: MazeCardHex; insert: MazeCardInsert }> => {
  const chipRegistry = createChipLoopRegistry(mazeChips);

  let attempt = 1;
  attempt: while (true) {
    for (const hex of grid) {
      // pick a loop
      const hexPattern = hex.getChipLoop();
      const loop = chipRegistry.generate(hexPattern);

      if (!loop) {
        console.warn(`Attempt ${attempt++} Error: No matching loop found!`);
        grid.resetChips();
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

      let spin = spinAt ?? unseeded.int(0, 6) as Spin;
      spin = (HEX_JOINTS + chipAt - spin) % HEX_JOINTS as Spin;
      hex.setChipLoop(loop, spin);
    }

    break attempt;
  }

  return grid.toArray().map((hex) => {
    return {
      hex,
      insert: {
        maze_id: grid.maze.id,
        layout_card_id: hex.layoutCard.id,
        ...joints.reduce((acc, joint) => {
          if (!hex.getChipAt(joint)) console.log(hex);
          acc[`chip_${joint}_id`] = hex.getChipAt(joint)!.id;

          return acc;
        }, {} as Record<`chip_${Joint}_id`, number>),
      },
    };
  });
};

// export

export const seedMazeCards = async (
  db: DbClient,
  table: MazeCardTable,
  grid: MazeCardGrid,
  mazeChips: Chip[],
): Promise<MazeCardSelect[]> => {
  const inserts = createMazeCards(grid, mazeChips);
  const selects = await db.insert(table)
    .values(inserts.map(({ insert }) => insert))
    .returning()
    .all();

  for (const [i, insert] of inserts.entries()) {
    insert.hex.id = selects[i]!.id;
  }

  return selects;
};
