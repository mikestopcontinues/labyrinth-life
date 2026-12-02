// import

import { HEX_JOINTS, type MazeChipSelect } from 'db';
import { Bitmask } from 'utils/bitmask';
import { unseeded, type Random } from 'utils/random';

// types

export type Chip = MazeChipSelect;
export type ChipLoop = [Chip, Chip, Chip, Chip, Chip, Chip];
export type ChipLoopInc = Partial<ChipLoop>;
export type ChipLoopKey = number & { readonly _brand: unique symbol };
export type Spin = 0 | 1 | 2 | 3 | 4 | 5;

// fns

function getChipBit(chip: Chip): number {
  return chip.id;
}

function getChipLoopKey(loop: ChipLoop): ChipLoopKey {
  let key = 0;

  for (const chip of loop) {
    key = (key << 4) | (getChipBit(chip) & 0xf);
  }

  return key as ChipLoopKey;
}

function normalizeChipLoop(loop: ChipLoop): ChipLoop {
  let leastId = Infinity;
  let leastIx = Infinity;

  for (const [i, chip] of loop.entries()) {
    if (chip.id < leastId) {
      leastId = chip.id;
      leastIx = i;
    }
  }

  return loop.slice(leastIx)
    .concat(loop.slice(0, leastIx)) as ChipLoop;
}

function isFullChipLoop(loop: ChipLoopInc): loop is ChipLoop {
  return loop.length === HEX_JOINTS && loop.every(chip => chip !== undefined);
}

// class

class ChipLoopRegistry {
  private chips = new Map<number, Chip>();
  private registry = new Set<ChipLoopKey>();
  private rng: Random;

  constructor(chips: Chip[], rng: Random = unseeded) {
    this.rng = rng;
    for (const chip of chips) {
      this.chips.set(chip.id, chip);
    }
  }

  asKey(loop: ChipLoop): ChipLoopKey {
    loop = normalizeChipLoop(loop);
    return getChipLoopKey(loop);
  }

  add(loop: ChipLoop) {
    this.registry.add(this.asKey(loop));
  }

  remove(loop: ChipLoop) {
    this.registry.delete(this.asKey(loop));
  }

  has(loop: ChipLoop): boolean {
    return this.registry.has(this.asKey(loop));
  }

  reset() {
    this.registry.clear();
  }

  generate(
    loopInc: ChipLoopInc,
    checkLoop: (loop: ChipLoop, loopInc: ChipLoopInc) => boolean = () => true,
  ): ChipLoop | undefined {
    loopInc = loopInc.slice() as ChipLoopInc;

    if (isFullChipLoop(loopInc)) {
      if (this.has(loopInc)) {
        throw new Error('Loop already exists.');
      }

      if (!checkLoop(loopInc, loopInc)) {
        throw new Error('Loop is invalid.');
      }

      this.add(loopInc);
      return loopInc;
    }

    const mask = new Bitmask(getChipBit);
    for (const chip of loopInc) {
      if (chip) {
        mask.add(chip);
      }
    }

    const missingIxs: number[] = [];
    for (let i = 0; i < HEX_JOINTS; i++) {
      if (!loopInc[i]) {
        missingIxs.push(i);
      }
    }

    const fillChipLoop = (
      idx: number,
      mask: Bitmask<Chip>,
    ): ChipLoop | undefined => {
      if (idx === missingIxs.length) {
        return normalizeChipLoop(loopInc as ChipLoop);
      }

      const shuffled = this.rng.shuffle([...this.chips.values()]);
      for (const chip of shuffled) {
        if (mask.has(chip)) {
          continue;
        }

        loopInc[missingIxs[idx] as number] = chip;
        mask.add(chip);

        const res = fillChipLoop(idx + 1, mask);
        if (res && !this.has(res) && checkLoop(res, loopInc)) return res;

        loopInc[missingIxs[idx] as number] = undefined;
        mask.remove(chip);
      }
    };

    const result = fillChipLoop(0, mask);

    if (!result) {
      return undefined;
    }

    this.add(result);
    return result;
  }
}

// export

export const createChipLoopRegistry = (chips: Chip[], rng: Random = unseeded) => {
  return new ChipLoopRegistry(chips, rng);
};
