// import

import { describe, test, expect } from 'vitest';
import { Bitmask } from './bitmask';

// types

type Chip = { id: number; name: string };

// vars

const chips = [
  { id: 0, name: 'A' },
  { id: 1, name: 'B' },
  { id: 2, name: 'C' },
  { id: 3, name: 'D' },
] as const satisfies Chip[];

// fns

const getBit = (chip: Chip) => chip.id;

// test

describe('new Bitmask()', () => {
  test('add and has', () => {
    const mask = new Bitmask(getBit);
    expect(mask.has(chips[0])).toBe(false);
    mask.add(chips[0]);
    expect(mask.has(chips[0])).toBe(true);
    expect(mask.has(chips[1])).toBe(false);
  });

  test('clear', () => {
    const mask = new Bitmask<Chip>(getBit, 4);
    mask.add(chips[1]);
    expect(mask.has(chips[1])).toBe(true);
    mask.remove(chips[1]);
    expect(mask.has(chips[1])).toBe(false);
  });

  test('toggle', () => {
    const mask = new Bitmask<Chip>(getBit);
    mask.toggle(chips[2]);
    expect(mask.has(chips[2])).toBe(true);
    mask.toggle(chips[2]);
    expect(mask.has(chips[2])).toBe(false);
  });

  test('getValue and setValue', () => {
    const mask = new Bitmask<Chip>(getBit, 4);
    mask.add(chips[0]);
    mask.add(chips[3]);
    const val = mask.getValue();
    const mask2 = new Bitmask<Chip>(getBit, 4);
    mask2.setValue(val);
    expect(mask2.has(chips[0])).toBe(true);
    expect(mask2.has(chips[3])).toBe(true);
    expect(mask2.has(chips[1])).toBe(false);
  });

  test('reset', () => {
    const mask = new Bitmask<Chip>(getBit, 4);
    mask.add(chips[0]);
    mask.add(chips[1]);
    mask.reset();
    expect(mask.has(chips[0])).toBe(false);
    expect(mask.has(chips[1])).toBe(false);
  });

  test('clone', () => {
    const mask = new Bitmask<Chip>(getBit, 4);
    mask.add(chips[2]);
    const mask2 = mask.clone();
    expect(mask2.has(chips[2])).toBe(true);
    mask2.remove(chips[2]);
    expect(mask.has(chips[2])).toBe(true);
    expect(mask2.has(chips[2])).toBe(false);
  });

  test('default bit parser handles numbers, bigints, strings, booleans, numeric objects, and rejects invalid objects', () => {
    const numMask = new Bitmask<unknown>();
    numMask.add(2);
    numMask.add(3n);
    numMask.add('4');
    numMask.add(true);
    numMask.add({ toString: () => '5' });

    expect(numMask.has(1)).toBe(true);
    expect(numMask.has(2)).toBe(true);
    expect(numMask.has(3n)).toBe(true);
    expect(numMask.has('4')).toBe(true);
    expect(numMask.has({ toString: () => '5' })).toBe(true);
    expect(numMask.has(6)).toBe(false);

    expect(() => numMask.add({ toString: () => 'not-a-number' })).toThrow(TypeError);
  });
});
