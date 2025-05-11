// import

import type { DbClient, Joint } from 'db';
import { type MazeCardTable, type MazeCardSelect, type MazeCardInsert, joints, HEX_JOINTS, table, edges, edgeToDir } from 'db';
import { createChipLoopRegistry, type Chip, type ChipLoop, type ChipLoopInc, type Spin } from 'maze/chipLoopRegistry';
import { MazeCardGrid, type MazeCardHex } from 'maze/mazeGrid';
import { unseeded } from 'utils/random';

// fns

const getChipSpin = (loop: ChipLoop, chip: Chip): Spin | undefined => {
  const spin = loop.indexOf(chip);

  return spin === -1 ? undefined : spin as Spin;
};

const findMatchingSpin = (
  loopInc: ChipLoopInc,
  loop: ChipLoop,
) => {
  // add loop using the correct spin
  let spinAt: Spin | undefined;
  let chipAt: Spin = 0;

  for (const [i, chip] of loopInc.entries()) {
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

  return spin;
};

const hasDuplicates = (loop: ChipLoopInc): boolean => {
  const seenInc = new Set<number>();

  for (const chip of loop) {
    if (!chip) continue;
    if (seenInc.has(chip.id)) {
      return true;
    }
    seenInc.add(chip.id);
  }

  return false;
};

const hasValidNeighbors = (
  grid: MazeCardGrid,
  hex: MazeCardHex,
  loop: ChipLoop,
  loopInc: ChipLoopInc,
): boolean => {
  const spin = findMatchingSpin(loopInc, loop);
  hex.setChipLoop(loop, spin);

  for (const edge of edges) {
    const neighbor = grid.neighborOf(hex, edgeToDir(edge), {
      allowOutside: false,
    });
    if (!neighbor) continue;

    const loop = neighbor.getChipLoop();
    if (hasDuplicates(loop)) {
      hex.resetChipLoop();
      return false;
    }
  }

  hex.resetChipLoop();
  return true;
};

export const createMazeCards = (
  grid: MazeCardGrid,
  mazeChips: Chip[],
): Array<{ hex: MazeCardHex; insert: MazeCardInsert }> => {
  const chipRegistry = createChipLoopRegistry(mazeChips);
  const steps: Array<{
    hex: MazeCardHex;
    loopInc: ChipLoopInc;
    loop: ChipLoop;
  }> = [];

  let attempt = 1;
  attempt: while (true) {
    let i = 0;
    for (const hex of grid) {
      i++;
      // pick a loop
      const chipLoopInc = hex.getChipLoop();
      const loop = chipRegistry.generate(chipLoopInc, (loop, loopInc) => {
        return hasValidNeighbors(grid, hex, loop, loopInc);
      });

      // retry attempt if we can find a good loop
      if (!loop) {
        console.warn(`Attempt ${attempt++} Error: No matching loop found!`, i);
        grid.resetChips();
        chipRegistry.reset();
        continue attempt;
      }

      // add loop using the correct spin
      const spin = findMatchingSpin(chipLoopInc, loop);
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
  grid: MazeCardGrid,
  mazeChips: Chip[],
): Promise<MazeCardSelect[]> => {
  const inserts = createMazeCards(grid, mazeChips);
  const selects = await db.insert(table.mazeCard)
    .values(inserts.map(({ insert }) => insert))
    .returning()
    .all();

  for (const [i, insert] of inserts.entries()) {
    insert.hex.id = selects[i]!.id;
  }

  return selects;
};
