// import

import { describe, test, expect } from 'vitest';
import { weightedSort, multiWeightedSort, weightedPick } from './weighted';

// vars

const random = () => 0;

// test

describe('weightedSort()', () => {
  const items = [
    { id: 1, weight: 10 },
    { id: 2, weight: 5 },
    { id: 3, weight: 20 },
    { id: 4, weight: null },
  ];

  test('sorts by weight ascending by default', () => {
    const sorted = weightedSort(items, (item) => item.weight);
    expect(sorted.map((i) => i.id)).toEqual([2, 1, 3]);
  });

  test('sorts by weight descending', () => {
    const sorted = weightedSort(items, (item) => item.weight, { descend: true });
    expect(sorted.map((i) => i.id)).toEqual([3, 1, 2]);
  });

  test('filters out items with non-number weights', () => {
    const sorted = weightedSort(items, (item) => item.weight);
    expect(sorted.some((i) => i.id === 4)).toBe(false);
  });
});

describe('multiWeightedSort()', () => {
  const items = [
    { id: 1, a: 2, b: 3 },
    { id: 2, a: 1, b: 5 },
    { id: 3, a: 3, b: 1 },
  ];
  const weights = { a: 2, b: 1 };

  test('sorts by weighted sum ascending by default', () => {
    const sorted = multiWeightedSort(items, weights, (item) => ({ a: item.a, b: item.b }));
    // weighted sums: [2*2+3*1=7, 1*2+5*1=7, 3*2+1*1=7]
    // All equal, so original order preserved
    expect(sorted.map((i) => i.id)).toEqual([1, 2, 3]);
  });

  test('sorts by weighted sum descending without mutating input array', () => {
    const originalOrder = items.map((i) => i.id);
    const customWeights = { a: 1, b: 3 };
    const sorted = multiWeightedSort(items, customWeights, (item) => ({ a: item.a, b: item.b }), {
      descend: true,
    });
    // weighted sums: [2*1+3*3=11, 1*1+5*3=16, 3*1+1*3=6]
    expect(sorted.map((i) => i.id)).toEqual([2, 1, 3]);
    expect(items.map((i) => i.id)).toEqual(originalOrder);
  });
});

describe('weightedPick()', () => {
  const items = ['a', 'b', 'c'];
  const weights = [1, 2, 7];

  test('picks items according to weights', () => {
    const pick = weightedPick(items, weights, { random });
    expect(pick()).toBe('a');
  });

  test('picks items using weightFn', () => {
    const pick = weightedPick(
      items,
      (item) => {
        if (item === 'a') return 1;
        if (item === 'b') return 2;
        return 7;
      },
      { random },
    );

    const result = pick();
    expect(['a', 'b', 'c']).toContain(result);
  });

  test('returns null if all weights are zero', () => {
    const pick = weightedPick(items, [0, 0, 0]);
    expect(pick()).toBeNull();
  });

  test('unique option prevents repeats', () => {
    const pick = weightedPick(items, [1, 1, 1], { unique: true, random });
    expect(pick()).toBe('a');
    expect(pick()).toBe('b');
    expect(pick()).toBe('c');
    expect(pick()).toBeNull();
  });

  test('unique option with weightFn', () => {
    const pick = weightedPick(items, (_item) => 1, { unique: true, random });
    expect(pick()).toBe('a');
    expect(pick()).toBe('b');
    expect(pick()).toBe('c');
    expect(pick()).toBeNull();
  });

  test('supports numeric values and does not mutate caller weights array', () => {
    const callerWeights = [1, 2, 3];
    const pick = weightedPick([10, 20, 30], callerWeights, { unique: true, random });
    expect(pick()).toBe(10);
    expect(pick()).toBe(20);
    expect(pick()).toBe(30);
    expect(pick()).toBeNull();
    expect(callerWeights).toEqual([1, 2, 3]);
  });

  test('pick.values reflects remaining picks', () => {
    const pick = weightedPick(items, [1, 1, 1], { unique: true, random });
    expect(pick.values).toBe(3);
    pick();
    expect(pick.values).toBe(2);
    pick();
    expect(pick.values).toBe(1);
    pick();
    expect(pick.values).toBe(0);
  });

  test('returns null if unique and no values left', () => {
    const pick = weightedPick(items, [1, 1, 1], { unique: true, random });
    pick();
    pick();
    pick();
    expect(pick()).toBeNull();
  });
});
