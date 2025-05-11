// import

import type { Random } from './random';

import { describe, test, expect, beforeEach } from 'vitest';

import { uniqueItems, repeatTimes } from './rambo';

import { seedRandom, unseeded } from './random';

// test

describe('seedRandom(seed)', () => {
  let seeded: Random;

  beforeEach(() => {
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
        true,
        false,
        true,
        true,
        false,
        true,
        false,
        true,
        true,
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

    test('returns null if no values', () => {
      const items = {};
      const res = repeatTimes(3, () => unseeded.value(items));

      expect(res).toStrictEqual([null, null, null]);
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

  describe('.chance(probability)', () => {
    test('returns success given probability', () => {
      const result = repeatTimes(10, n => seeded.chance(n / 10));

      expect(result).toStrictEqual([
        false,
        false,
        true,
        false,
        false,
        true,
        true,
        true,
        true,
        true,
      ]);
    });
  });

  describe('.chancePerc(perc)', () => {
    test('returns success given percentage chance', () => {
      const result = repeatTimes(10, n => seeded.chancePerc(n * 10));

      expect(result).toStrictEqual([
        false,
        false,
        true,
        false,
        false,
        true,
        true,
        true,
        true,
        true,
      ]);
    });
  });

  describe('.roll(count, sides)', () => {
    test('returns sum of dice rolls', () => {
      const result = repeatTimes(10, () => seeded.roll(2, 6));

      expect(result).toStrictEqual([10, 5, 8, 5, 11, 3, 6, 8, 4, 7]);
    });
  });

  describe('.rollFor(count, sides, target)', () => {
    test('returns success if sum beats target', () => {
      const result = repeatTimes(10, () => seeded.rollFor(2, 6, 7));

      expect(result).toStrictEqual([true, false, true, false, true, false, false, true, false, false]);
    });
  });

  describe('.shuffle(array)', () => {
    test('returns shuffled array', () => {
      const items = ['a', 'b', 'c', 'd', 'e'];
      const res = seeded.shuffle(items);

      expect(res).toStrictEqual(['e', 'b', 'a', 'd', 'c']);
    });
  });

  describe('.ruffle(obj)', () => {
    test('returns shuffled object keys', () => {
      const items = { a: 1, b: 2, c: 3, d: 4, e: 5 };
      const res = seeded.ruffle(items);

      expect(Object.keys(res)).toStrictEqual(['e', 'b', 'a', 'd', 'c']);
    });
  });

  describe('.ensureItem(arr)', () => {
    test('returns random array element', () => {
      const items = ['a', 'b', 'c'];
      const res = repeatTimes(10, () => seeded.ensureItem(items));
      const uniq = uniqueItems(res);

      expect(uniq).toHaveLength(items.length);

      items.forEach(i => expect(res).toContain(i));
    });

    test('throws if no items', () => {
      expect(() => seeded.ensureItem([])).toThrow();
    });
  });
});
