// import

import type { Options } from 'seed-random';
import createRandom from 'seed-random';
import { isNull } from './rambo';

// types

export interface UniqueItem<T> {
  (): T | null;
  remaining: number;
}

type ObjKey = number | string | symbol;
type Obj<K extends ObjKey = ObjKey, V = unknown> = Partial<Record<K, V>>;
type ValueObj<V> = Obj<ObjKey, V>;

// fns

export { createRandom };

// class

export class Random {
  random: () => number;

  constructor(seed?: string, opts?: Options) {
    this.random = seed ? createRandom(seed, opts) : Math.random;
  }

  // numbers

  float(min = 0, max = 1): number {
    return this.random() * (max - min) + min;
  }

  int(min: number, max: number, inc = false): number {
    const low = Math.ceil(min);
    const high = Math.floor(max) + (inc ? 1 : 0);

    return Math.floor(this.random() * (high - low)) + low;
  }

  // booleans

  /**
   * Determines if an event with a given probability (as a decimal) occurs.
   * @param probability Decimal representing the probability of success (0-1).
   * @returns Boolean indicating whether the event occurred.
   */
  chance(probability: number): boolean {
    return this.float(0, 1) < probability;
  }

  /**
   * Determines if an event with a given probability (as a percentage) occurs.
   * @param percentage Float representing the probability of success (0-100).
   * @returns Boolean indicating whether the event occurred.
   */
  chancePerc(percentage: number): boolean {
    return this.float(0, 100) < percentage;
  }

  /**
   * Determines if an event occurs based on favorable and unfavorable odds.
   * @param favorable Number of favorable outcomes.
   * @param unfavorable Number of unfavorable outcomes.
   * @returns Boolean indicating whether the event occurred.
   */
  odds(favorable: number, unfavorable: number): boolean {
    return this.float() < favorable / (favorable + unfavorable);
  }

  /**
   * Simulates a coin flip.
   * @returns Boolean indicating heads (true) or tails (false).
   */
  flip(): boolean {
    return Boolean(this.int(0, 1, true));
  }

  /**
   * Rolls a specified number of dice with a specified number of sides and returns the sum.
   * @param count Number of dice to roll.
   * @param sides Number of sides on each die.
   * @returns The sum of all dice rolls.
   */
  roll(count: number, sides: number): number {
    let sum = 0;

    for (let i = 0; i < count; i++) {
      sum += this.int(1, sides, true);
    }

    return sum;
  }

  /**
   * Rolls a specified number of dice with a specified number of sides and checks if the sum beats a target value.
   * @param count Number of dice to roll.
   * @param sides Number of sides on each die.
   * @param target The target value to beat.
   * @returns Boolean indicating whether the sum of all dice rolls beats the target value.
   */
  rollFor(count: number, sides: number, target: number): boolean {
    return this.roll(count, sides) > target;
  }

  // arrays

  item<T>(items: readonly T[]): T | null {
    return items[this.int(0, items.length)] ?? null;
  }

  ensureItem<T>(items: readonly T[]): T {
    if (!items.length) {
      throw new Error('No items to choose from.');
    }

    return items[this.int(0, items.length)]!;
  }

  uniqueItem<T>(items: readonly T[]): UniqueItem<T> {
    const remaining = this.shuffle(items);

    const randomItem = (): T | null => {
      randomItem.remaining = Math.max(0, remaining.length - 1);
      return remaining.pop() ?? null;
    };

    randomItem.remaining = remaining.length;

    return randomItem;
  }

  shuffle<T>(items: readonly T[]): T[] {
    const res = items.slice();

    for (let i = res.length - 1; i > 0; i--) {
      const j = this.int(0, i, true);
      [res[i], res[j]] = [res[j]!, res[i]!];
    }

    return res;
  }

  // objects

  key<T extends ObjKey>(obj: Obj<T>): T | null {
    const keys = Object.keys(obj);
    const chosen = this.item(keys);
    // Object.keys() always yields string keys of `obj`.
    // oxlint-disable-next-line typescript/no-unsafe-type-assertion
    return chosen === null ? null : (chosen as unknown as T);
  }

  value<T>(obj: ValueObj<T>): T | null {
    const key = this.key(obj);

    return isNull(key) ? null : (obj[key] ?? null);
  }

  ruffle<T>(obj: ValueObj<T>): ValueObj<T> {
    const result: ValueObj<T> = {};
    const keys = this.shuffle(Object.keys(obj));

    for (const key of keys) {
      result[key] = obj[key];
    }

    return result;
  }
}

// export

export const seedRandom = (seed?: string, opts?: Options): Random => {
  return new Random(seed, opts);
};

export const unseeded = new Random();
