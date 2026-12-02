// import

import { HEX_JOINTS, type MazeChipSelect } from 'db';
import { Bitmask } from 'utils/bitmask';
import { unseeded, type Random } from 'utils/random';

// types

export type Chip = MazeChipSelect;
export type ChipLoop = [Chip, Chip, Chip, Chip, Chip, Chip];
export type ChipLoopInc = [
  Chip | undefined,
  Chip | undefined,
  Chip | undefined,
  Chip | undefined,
  Chip | undefined,
  Chip | undefined,
];
export type ChipLoopKey = number & { readonly _brand: unique symbol };
export type Spin = 0 | 1 | 2 | 3 | 4 | 5;

// vars

const SPINS: readonly Spin[] = [0, 1, 2, 3, 4, 5];

// fns

export const toSpin = (value: number): Spin => {
  return SPINS[((value % HEX_JOINTS) + HEX_JOINTS) % HEX_JOINTS]!;
};

function getChipBit(chip: Chip): number {
  return chip.id;
}

function getChipLoopKey(loop: ChipLoop): ChipLoopKey {
  let key = 0;

  for (const chip of loop) {
    key = (key << 4) | (getChipBit(chip) & 0xf);
  }

  // Nominal brand for packed 24-bit canonical loop key.
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return key as unknown as ChipLoopKey;
}

function normalizeChipLoop(loop: ChipLoop): ChipLoop {
  let leastId = Infinity;
  let leastIx = 0;

  for (let i = 0; i < HEX_JOINTS; i++) {
    const chip = loop[i]!;
    if (chip.id < leastId) {
      leastId = chip.id;
      leastIx = i;
    }
  }

  return [
    loop[leastIx % HEX_JOINTS]!,
    loop[(leastIx + 1) % HEX_JOINTS]!,
    loop[(leastIx + 2) % HEX_JOINTS]!,
    loop[(leastIx + 3) % HEX_JOINTS]!,
    loop[(leastIx + 4) % HEX_JOINTS]!,
    loop[(leastIx + 5) % HEX_JOINTS]!,
  ];
}

function isFullChipLoop(loop: readonly (Chip | undefined)[]): loop is ChipLoop {
  return loop.length === HEX_JOINTS && loop.every((chip) => chip !== undefined);
}

// class

class ChipLoopRegistry {
  private readonly chipList: readonly Chip[];
  private readonly registry = new Set<ChipLoopKey>();
  private readonly rng: Random;

  constructor(chips: readonly Chip[], rng: Random = unseeded) {
    this.rng = rng;
    this.chipList = [...chips];
  }

  asKey(loop: ChipLoop): ChipLoopKey {
    return getChipLoopKey(normalizeChipLoop(loop));
  }

  add(loop: ChipLoop): void {
    this.registry.add(this.asKey(loop));
  }

  remove(loop: ChipLoop): void {
    this.registry.delete(this.asKey(loop));
  }

  has(loop: ChipLoop): boolean {
    return this.registry.has(this.asKey(loop));
  }

  reset(): void {
    this.registry.clear();
  }

  generate(
    loopInc: ChipLoopInc,
    checkLoop: (loop: ChipLoop, loopInc: ChipLoopInc) => boolean = () => true,
  ): ChipLoop | undefined {
    const working: ChipLoopInc = [
      loopInc[0],
      loopInc[1],
      loopInc[2],
      loopInc[3],
      loopInc[4],
      loopInc[5],
    ];

    if (isFullChipLoop(working)) {
      const key = this.asKey(working);
      if (this.registry.has(key)) {
        throw new Error('Loop already exists.');
      }

      if (!checkLoop(working, working)) {
        throw new Error('Loop is invalid.');
      }

      this.registry.add(key);
      return working;
    }

    const usedMask = new Bitmask(getChipBit);
    const missingIxs: Spin[] = [];

    for (const i of SPINS) {
      const chip = working[i];
      if (chip) {
        usedMask.add(chip);
      } else {
        missingIxs.push(i);
      }
    }

    const fillChipLoop = (idx: number): ChipLoop | undefined => {
      if (idx === missingIxs.length) {
        if (!isFullChipLoop(working)) {
          return undefined;
        }
        const normalized = normalizeChipLoop(working);
        const key = getChipLoopKey(normalized);
        if (!this.registry.has(key) && checkLoop(normalized, working)) {
          return normalized;
        }
        return undefined;
      }

      const slot = missingIxs[idx]!;
      const shuffled = this.rng.shuffle(this.chipList);

      for (const chip of shuffled) {
        if (usedMask.has(chip)) {
          continue;
        }

        working[slot] = chip;
        usedMask.add(chip);

        const res = fillChipLoop(idx + 1);
        if (res) return res;

        working[slot] = undefined;
        usedMask.remove(chip);
      }

      return undefined;
    };

    const result = fillChipLoop(0);
    if (!result) {
      return undefined;
    }

    this.registry.add(getChipLoopKey(result));
    return result;
  }
}

// export

export const createChipLoopRegistry = (
  chips: readonly Chip[],
  rng: Random = unseeded,
): ChipLoopRegistry => {
  return new ChipLoopRegistry(chips, rng);
};
