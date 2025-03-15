// import

import type { Random } from './random';

import { describe, test, expect, beforeAll } from 'vitest';

import { uniqueItems, repeatTimes } from './rambo';

import { seedRandom } from './random';

// test

describe('seedRandom(seed)', () => {
  let seeded: Random;

  beforeAll(() => {
    seeded = seedRandom('seed');
  });

  test('returns regular random when seed is passed', () => {
    const ran = seedRandom();

    expect(ran.float(0, 100000)).not.toBe(88671.46939563524);
    expect(seeded.float(0, 100000)).toBe(56618.07692527293);
  });

  describe('.flip()', () => {
    test('returns random boolean', () => {
      const result = repeatTimes(10, () => seeded.flip());

      expect(result).toStrictEqual([
        true,
        false,
        true,
        true,
        false,
        true,
        false,
        true,
        true,
        false,
      ]);
    });
  });

  describe('.odds(p, q)', () => {
    test('returns success given odds', () => {
      const result = repeatTimes(10, n => seeded.odds(n, 10));

      expect(result).toStrictEqual([
        false,
        false,
        true,
        false,
        false,
        true,
        false,
        true,
        false,
        false,
      ]);
    });
  });

  describe('.float(min, max)', () => {
    test('returns random float, inclusive', () => {
      const res = repeatTimes(50, () => seeded.float());
      const round = res.reduce(
        (set, n) => set.add(parseFloat(n.toFixed(1))),
        new Set(),
      );
      const uniq = Array.from(round);

      expect(uniq).toHaveLength(11);

      repeatTimes(11, i => expect(uniq).toContain(i / 10));
    });
  });

  describe('.int(min, max, inc)', () => {
    test('returns random integer, max exclusive', () => {
      const res = repeatTimes(50, () => seeded.int(0, 5));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(5);

      repeatTimes(5, i => expect(res).toContain(i));
    });

    test('returns inclusively with `inc` = true', () => {
      const res = repeatTimes(50, () => seeded.int(0, 5, true));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(6);

      repeatTimes(6, i => expect(res).toContain(i));
    });
  });

  describe('.item(items)', () => {
    test('returns random array element', () => {
      const items = ['a', 'b', 'c'];
      const res = repeatTimes(10, () => seeded.item(items));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(items.length);

      items.forEach(i => expect(res).toContain(i));
    });
  });

  describe('.key(items)', () => {
    test('returns random object key', () => {
      const items = { a: 1, b: 2, c: 3 };
      const keys = Object.keys(items);
      const res = repeatTimes(10, () => seeded.key(items));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(keys.length);

      keys.forEach(i => expect(res).toContain(i));
    });
  });

  describe('.value(items)', () => {
    test('returns random object value', () => {
      const items = { a: 1, b: 2, c: 3 };
      const values = Object.values(items);
      const res = repeatTimes(10, () => seeded.value(items));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(values.length);

      values.forEach(i => expect(res).toContain(i));
    });
  });

  describe('.uniqueItem(items)', () => {
    test('returns random array element, only once each', () => {
      const items = ['a', 'b', 'c'];
      const randItem = seeded.uniqueItem(items);

      expect(randItem.remaining).toStrictEqual(items.length);

      const res = repeatTimes(5, randItem);
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(4);
      expect(randItem.remaining).toBe(0);

      items.forEach(i => expect(res).toContain(i));
    });
  });
});
