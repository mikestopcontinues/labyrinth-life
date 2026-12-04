// import

import {
  type DbClient,
  type MazeCardSelect,
  type MazeCardInsert,
  table,
  edges,
  edgeToDir,
} from 'db';
import { IndexedMinHeap } from 'game/indexedMinHeap';
import {
  createChipLoopRegistry,
  toSpin,
  type Chip,
  type ChipLoop,
  type ChipLoopInc,
  type ChipLoopKey,
  type Spin,
} from 'maze/chipLoopRegistry';
import type { MazeCardGrid, MazeCardHex } from 'maze/mazeGrid';
import { unseeded, type Random } from 'utils/random';

// fns

const getChipSpin = (loop: ChipLoop, chip: Chip): Spin | undefined => {
  const idx = loop.indexOf(chip);
  return idx === -1 ? undefined : toSpin(idx);
};

const findMatchingSpin = (loopInc: ChipLoopInc, loop: ChipLoop, rng: Random = unseeded): Spin => {
  let spinAt: Spin | undefined;
  let chipAt: Spin = 0;

  for (const [i, chip] of loopInc.entries()) {
    if (!chip) continue;
    spinAt = getChipSpin(loop, chip);

    if (spinAt === undefined) {
      throw new Error('Chip not found in "matching" pattern!');
    }

    chipAt = toSpin(i);
    break;
  }

  const baseSpin = spinAt ?? toSpin(rng.int(0, 6));
  return toSpin(chipAt - baseSpin);
};

const hasDuplicates = (loop: ChipLoopInc): boolean => {
  const seenIds = new Set<number>();

  for (const chip of loop) {
    if (!chip) continue;
    if (seenIds.has(chip.id)) {
      return true;
    }
    seenIds.add(chip.id);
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

    const neighborLoop = neighbor.getChipLoop();
    if (hasDuplicates(neighborLoop)) {
      hex.resetChipLoop();
      return false;
    }
  }

  hex.resetChipLoop();
  return true;
};

export const createMazeCards = (
  grid: MazeCardGrid,
  mazeChips: readonly Chip[],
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
  const firstNode = hexQ.pop()!;
  let current: Omit<State, 'loop'> = {
    hex: firstNode.item,
    heapVal: firstNode.value,
    tried: new Set<ChipLoopKey>(),
  };

  while (stack.length < grid.size) {
    const { hex, heapVal, tried } = current;
    const chipLoopInc = hex.getChipLoop();
    const matchedLoop = registry.generate(chipLoopInc, (candidate, candidateInc) => {
      return (
        !tried.has(registry.asKey(candidate)) &&
        hasValidNeighbors(grid, hex, candidate, candidateInc)
      );
    });

    // found a match, safe to advance
    if (matchedLoop) {
      tried.add(registry.asKey(matchedLoop));
      stack.push({ hex, heapVal, loop: matchedLoop, tried });
      hex.setChipLoop(matchedLoop, findMatchingSpin(chipLoopInc, matchedLoop, rng));

      for (const otherHex of hex.genNeighbors()) {
        if (hexQ.has(otherHex)) hexQ.adjust(otherHex, -1);
      }

      if (hexQ.size) {
        const nextNode = hexQ.pop()!;
        current = {
          hex: nextNode.item,
          heapVal: nextNode.value,
          tried: new Set<ChipLoopKey>(),
        };
      }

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

  const allSpins: readonly Spin[] = [0, 1, 2, 3, 4, 5];
  let spinBag: Spin[] = [];

  return grid.toArray().map((hex) => {
    if (spinBag.length === 0) {
      spinBag = rng.shuffle(allSpins);
    }
    const logoSpin = spinBag.pop()!;
    hex.setLogoSpin(logoSpin);

    return {
      hex,
      insert: {
        maze_id: grid.maze.id,
        layout_card_id: hex.layoutCard.id,
        chip_nw_nn_id: hex.getChipAt('nw_nn')!.id,
        chip_nn_ne_id: hex.getChipAt('nn_ne')!.id,
        chip_ne_se_id: hex.getChipAt('ne_se')!.id,
        chip_se_ss_id: hex.getChipAt('se_ss')!.id,
        chip_ss_sw_id: hex.getChipAt('ss_sw')!.id,
        chip_sw_nw_id: hex.getChipAt('sw_nw')!.id,
        logo_spin: logoSpin,
      },
    };
  });
};

// export

export const seedMazeCards = async (
  db: DbClient,
  grid: MazeCardGrid,
  mazeChips: readonly Chip[],
  rng: Random = unseeded,
): Promise<MazeCardSelect[]> => {
  const inserts = createMazeCards(grid, mazeChips, rng);
  const selects = await db
    .insert(table.mazeCard)
    .values(inserts.map(({ insert }) => insert))
    .returning()
    .all();

  for (const [i, insert] of inserts.entries()) {
    insert.hex.id = selects[i]!.id;
  }

  return selects;
};
