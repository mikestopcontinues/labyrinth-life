// import

import type { DbClient, Joint } from 'db';
import { type MazeCardTable, type MazeCardSelect, type MazeCardInsert, joints, HEX_JOINTS, table, edges, edgeToDir, PACK_CARDS } from 'db';
import { IndexedMinHeap } from 'game/indexedMinHeap';
import { createChipLoopRegistry, type Chip, type ChipLoop, type ChipLoopInc, type ChipLoopKey, type Spin } from 'maze/chipLoopRegistry';
import { MazeCardGrid, type MazeCardHex } from 'maze/mazeGrid';
import { unseeded, type Random } from 'utils/random';

// fns

const getChipSpin = (loop: ChipLoop, chip: Chip): Spin | undefined => {
  const spin = loop.indexOf(chip);

  return spin === -1 ? undefined : spin as Spin;
};

const findMatchingSpin = (
  loopInc: ChipLoopInc,
  loop: ChipLoop,
  rng: Random = unseeded,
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

  let spin = spinAt ?? rng.int(0, 6) as Spin;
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
  rng: Random = unseeded,
): Array<{ hex: MazeCardHex; insert: MazeCardInsert }> => {
  const registry = createChipLoopRegistry(mazeChips, rng);

  const hexQ = new IndexedMinHeap<MazeCardHex>([], rng);
  for (const hex of rng.shuffle(grid.toArray())) {
    hexQ.insert(hex, 6);
  }

  type State = {
    hex: MazeCardHex;
    heapVal: number;
    tried: Set<ChipLoopKey>;
    loop?: ChipLoop;
  };
  const stack: State[] = [];
  let current: Omit<State, 'loop'> = {
    hex: hexQ.peek()!.item,
    heapVal: hexQ.pop()!.value,
    tried: new Set<ChipLoopKey>(),
  };

  while (stack.length < grid.size) {
    const { hex, heapVal, tried } = current;
    const chipLoopInc = hex.getChipLoop();
    const loop = registry.generate(chipLoopInc, (loop, loopInc) => {
      return !tried.has(registry.asKey(loop))
        && hasValidNeighbors(grid, hex, loop, loopInc);
    });

    // found a match, safe to advance
    if (loop) {
      tried.add(registry.asKey(loop));
      stack.push({ hex, heapVal, loop, tried });
      hex.setChipLoop(loop, findMatchingSpin(chipLoopInc, loop, rng));

      for (const otherHex of hex.genNeighbors()) {
        if (hexQ.has(otherHex)) hexQ.adjust(otherHex, -1);
      }

      if (hexQ.size) current = {
        hex: hexQ.peek()!.item,
        heapVal: hexQ.pop()!.value,
        tried: new Set<ChipLoopKey>(),
      };

      continue;
    }

    // if no match, try to backtrack
    if (stack.length === 0) {
      throw new Error('No matching loop found!');
    }

    const { loop: lastLoop, ...last } = stack.pop()!;
    last.hex.resetChipLoop();
    registry.remove(lastLoop!);
    hexQ.insert(last.hex, last.heapVal);

    for (const otherHex of last.hex.genNeighbors()) {
      if (hexQ.has(otherHex)) hexQ.adjust(otherHex, 1);
    }

    current = last;
  }

  return grid.toArray().map((hex) => {
    return {
      hex,
      insert: {
        maze_id: grid.maze.id,
        layout_card_id: hex.layoutCard.id,
        ...joints.reduce((acc, joint) => {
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
  rng: Random = unseeded,
): Promise<MazeCardSelect[]> => {
  const inserts = createMazeCards(grid, mazeChips, rng);
  const selects = await db.insert(table.mazeCard)
    .values(inserts.map(({ insert }) => insert))
    .returning()
    .all();

  for (const [i, insert] of inserts.entries()) {
    insert.hex.id = selects[i]!.id;
  }

  return selects;
};
