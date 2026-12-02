import { describe, test, expect, vi } from 'vitest';
import {
  mapToObj,
  indexBy,
  groupBy,
  isNull,
  uniqueItems,
  uniqueItemsBy,
  repeatTimes,
  isDefined,
  ensure,
  sumItems,
  objKeys,
  descendSort,
  ascendSort,
  isNum,
  once,
} from './rambo';

describe('mapToObj()', () => {
  test('maps array to object using fn', () => {
    const arr = ['a', 'b', 'c'] as const;
    const result = mapToObj(arr, (x) => x.charCodeAt(0));
    expect(result).toEqual({ a: 97, b: 98, c: 99 });
  });
});

describe('indexBy()', () => {
  test('indexes by function', () => {
    const arr = [{ id: 1 }, { id: 2 }];
    const result = indexBy(arr, (x) => x.id);
    expect(result).toEqual({ 1: { id: 1 }, 2: { id: 2 } });
  });

  test('indexes by key', () => {
    const arr = [{ id: 'a' }, { id: 'b' }];
    const result = indexBy(arr, 'id');
    expect(result).toEqual({ a: { id: 'a' }, b: { id: 'b' } });
  });
});

describe('groupBy()', () => {
  test('groups by function', () => {
    const arr = [1, 2, 3, 4];
    const result = groupBy(arr, (x) => (x % 2 === 0 ? 'even' : 'odd'));
    expect(result).toEqual({ odd: [1, 3], even: [2, 4] });
  });

  test('groups by key', () => {
    const arr = [{ type: 'a' }, { type: 'b' }, { type: 'a' }];
    const result = groupBy(arr, 'type');
    expect(result).toEqual({ a: [{ type: 'a' }, { type: 'a' }], b: [{ type: 'b' }] });
  });
});

describe('isNull()', () => {
  test('returns true for null', () => {
    expect(isNull(null)).toBe(true);
  });
  test('returns false for non-null', () => {
    expect(isNull(undefined)).toBe(false);
    expect(isNull(0)).toBe(false);
    expect(isNull('')).toBe(false);
  });
});

describe('uniqueItems()', () => {
  test('removes duplicates', () => {
    expect(uniqueItems([1, 2, 2, 3, 1])).toEqual([1, 2, 3]);
  });
  test('works with strings', () => {
    expect(uniqueItems(['a', 'b', 'a'])).toEqual(['a', 'b']);
  });
});

describe('repeatTimes()', () => {
  test('repeats function n times', () => {
    expect(repeatTimes(3, (i) => i * 2)).toEqual([0, 2, 4]);
  });
  test('returns empty array for 0', () => {
    expect(repeatTimes(0, () => 1)).toEqual([]);
  });
});

describe('isDefined()', () => {
  test('returns true for defined', () => {
    expect(isDefined(1)).toBe(true);
    expect(isDefined('')).toBe(true);
    expect(isDefined(null)).toBe(true);
  });
  test('returns false for undefined', () => {
    expect(isDefined(undefined)).toBe(false);
  });
});

describe('ensure()', () => {
  test('returns value if defined', () => {
    expect(ensure(5)).toBe(5);
  });
  test('throws if undefined', () => {
    expect(() => ensure(undefined)).toThrowError('Value is undefined');
  });
  test('throws with custom message', () => {
    expect(() => ensure(undefined, 'Custom')).toThrowError('Custom');
  });
});

describe('sumItems()', () => {
  test('sums numbers', () => {
    expect(sumItems([1, 2, 3])).toBe(6);
  });
  test('returns 0 for empty array', () => {
    expect(sumItems([])).toBe(0);
  });
});

describe('objKeys()', () => {
  test('returns keys of object', () => {
    expect(objKeys({ a: 1, b: 2 }).toSorted()).toEqual(['a', 'b']);
  });
});

describe('descendSort()', () => {
  test('sorts descending', () => {
    const arr = [2, 1, 3, 2];
    arr.sort(descendSort((x) => x));
    expect(arr).toEqual([3, 2, 2, 1]);
  });
});

describe('ascendSort()', () => {
  test('sorts ascending', () => {
    const arr = [3, 2, 1, 2];
    arr.sort(ascendSort((x) => x));
    expect(arr).toEqual([1, 2, 2, 3]);
  });
});

describe('isNum()', () => {
  test('returns true for numbers', () => {
    expect(isNum(1)).toBe(true);
    expect(isNum(0)).toBe(true);
    expect(isNum(NaN)).toBe(true);
  });

  test('returns false for non-numbers', () => {
    expect(isNum('1')).toBe(false);
    expect(isNum(undefined)).toBe(false);
    expect(isNum(null)).toBe(false);
    expect(isNum({})).toBe(false);
  });
});

describe('uniqueItemsBy()', () => {
  test('deduplicates items by key function keeping first occurrence', () => {
    const items = [
      { id: 1, label: 'first' },
      { id: 2, label: 'second' },
      { id: 1, label: 'dup' },
    ];
    expect(uniqueItemsBy(items, (i) => i.id)).toEqual([
      { id: 1, label: 'first' },
      { id: 2, label: 'second' },
    ]);
  });
});

describe('once()', () => {
  test('memoizes first non-falsy result and invokes fn once', () => {
    const fn = vi.fn(() => ({ value: 42 }));
    const memo = once(fn);

    const first = memo();
    const second = memo();

    expect(first).toBe(second);
    expect(fn).toHaveBeenCalledTimes(1);
  });

  test('memoizes falsy results without re-invoking fn', () => {
    const zeroFn = vi.fn(() => 0);
    const memoZero = once(zeroFn);
    expect(memoZero()).toBe(0);
    expect(memoZero()).toBe(0);
    expect(zeroFn).toHaveBeenCalledTimes(1);

    const falseFn = vi.fn(() => false);
    const memoFalse = once(falseFn);
    expect(memoFalse()).toBe(false);
    expect(memoFalse()).toBe(false);
    expect(falseFn).toHaveBeenCalledTimes(1);
  });
});
