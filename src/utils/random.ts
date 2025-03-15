// import

import type { Options } from 'seed-random';

import createRandom from 'seed-random';

import { removeItems, isNull } from './rambo';

// types

interface UniqueItem<T> {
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
    return (this.random() * (max - min)) + min;
  }

  int(min: number, max: number, inc?: boolean): number {
    min = Math.ceil(min);
    max = Math.floor(max) + (inc ? 1 : 0);

    return Math.floor(this.random() * (max - min)) + min;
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
    return this.float() < (favorable / (favorable + unfavorable));
  }

  /**
   * Simulates a coin flip.
   * @returns Boolean indicating heads (true) or tails (false).
   */
  flip(): boolean {
    return !!this.int(0, 1, true);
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

  item<T>(items: T[] | readonly T[]): T | null {
    return items[this.int(0, items.length)] ?? null;
  }

  ensureItem<T>(items: T[] | readonly T[]): T {
    const item = items[this.int(0, items.length)];

    if (!item) {
      throw new Error('No items to choose from.');
    }

    return item;
  }

  uniqueItem<T>(items: T[]): UniqueItem<T> {
    let remaining = items;

    const randomItem = () => {
      if (!remaining.length) {
        return null;
      }

      const res = this.item(remaining);
      remaining = removeItems(remaining.indexOf(res as T), 1, remaining);
      randomItem.remaining = remaining.length;

      return res;
    };

    randomItem.remaining = remaining.length;

    return randomItem;
  }

  shuffle<T>(items: T[]): T[] {
    const result = items.slice();
    let count = result.length;
    let pick: number;
    let swap: T;

    while (count) {
      pick = Math.floor(this.random() * count--);
      swap = result[count] as T;
      result[count] = result[pick] as T;
      result[pick] = swap;
    }

    return result;
  }

  // objects

  key<T extends ObjKey>(obj: Obj<T>): T | null {
    return this.item(Object.keys(obj) as T[]);
  }

  value<T>(obj: ValueObj<T>): T | null {
    const key = this.key(obj);

    return isNull(key) ? null : obj[key] as T;
  }

  ruffle<T>(obj: ValueObj<T>): ValueObj<T> {
    const result: ValueObj<T> = {};
    const keys = this.shuffle(Object.keys(obj));

    for (const key of keys) {
      result[key] = obj[key] as T;
    }

    return result;
  }
}

// export

export const seedRandom = (
  seed?: string,
  opts?: Options,
): Random => {
  return new Random(seed, opts);
};

export const unseeded = new Random();
