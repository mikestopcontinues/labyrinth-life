// import

import { HEX_JOINTS, type MazeChipSelect } from 'db';

// types

export type Chip = MazeChipSelect;
export type ChipLoop = [Chip, Chip, Chip, Chip, Chip, Chip];
export type ChipLoopInc = Partial<ChipLoop>;
export type ChipLoopKey = number & { readonly _brand: unique symbol };
export type Spin = 0 | 1 | 2 | 3 | 4 | 5;

// fns

const getChipBit = (chip: Chip): number => {
  return chip.id + 1;
};

const getChipLoopKey = (loop: ChipLoop): ChipLoopKey => {
  let key = 0;

  for (const chip of loop) {
    key = (key << 4) | (getChipBit(chip) & 0xf);
  }

  return key as ChipLoopKey;
};

const normalizeChipLoop = (loop: ChipLoop): ChipLoop => {
  let leastId = Infinity;
  let leastIx = Infinity;

  for (const [i, chip] of loop.entries()) {
    if (!chip) {
      continue;
    }

    if (chip.id < leastId) {
      leastId = chip.id;
      leastIx = i;
    }
  }

  return loop.slice(leastIx)
    .concat(loop.slice(0, leastIx)) as ChipLoop;
};

// class

class ChipLoopRegistry {
  private chips = new Map<number, Chip>();
  private registry = new Set<ChipLoopKey>();

  constructor(chips: Chip[]) {
    for (const chip of chips) {
      this.chips.set(chip.id, chip);
    }
  }

  private add(loop: ChipLoop) {
    loop = normalizeChipLoop(loop);
    const key = getChipLoopKey(loop);
    this.registry.add(key);
  }

  reset() {
    this.registry.clear();
  }

  generate(loop: ChipLoopInc): ChipLoop {
    loop = loop.slice() as ChipLoopInc;

    let usedIds = 0;
    for (const chip of loop) {
      if (chip) {
        usedIds |= 1 << getChipBit(chip);
      }
    }

    const missingIxs: number[] = [];
    for (let i = 0; i < HEX_JOINTS; i++) {
      if (!loop[i]) {
        missingIxs.push(i);
      }
    }

    const fillChipLoop = (
      idx: number,
      mask: number,
    ): ChipLoop | undefined => {
      if (idx === missingIxs.length) {
        return normalizeChipLoop(loop as ChipLoop);
      }

      for (const chip of this.chips.values()) {
        const chipBit = 1 << getChipBit(chip);

        if (mask & chipBit) {
          continue;
        }

        loop[missingIxs[idx] as number] = chip;

        const res = fillChipLoop(idx + 1, mask | chipBit);
        if (res) return res;

        loop[missingIxs[idx] as number] = undefined;
      }
    };

    const result = fillChipLoop(0, usedIds);

    if (!result) {
      throw new Error('No valid loop found.');
    }

    this.add(result);
    return result;
  }
}

// export

export const createChipLoopRegistry = (chips: Chip[]) => {
  return new ChipLoopRegistry(chips);
};
