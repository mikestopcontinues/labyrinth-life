// import

import { describe, test, expect } from 'vitest';
import { createChipLoopRegistry, type Chip, type ChipLoopInc } from './chipLoopRegistry';

// vars

const chips = [
  { id: 0, color_id: 0, shape: 'circle', style: 'solid' },
  { id: 1, color_id: 1, shape: 'circle', style: 'outline' },
  { id: 2, color_id: 2, shape: 'square', style: 'solid' },
  { id: 3, color_id: 3, shape: 'square', style: 'outline' },
  { id: 4, color_id: 4, shape: 'triangle', style: 'solid' },
  { id: 5, color_id: 5, shape: 'triangle', style: 'outline' },
  { id: 6, color_id: 6, shape: 'hexagon', style: 'solid' },
  { id: 7, color_id: 7, shape: 'hexagon', style: 'outline' },
] satisfies Chip[];

// test

describe('new ChipLoopRegistry()', () => {
  test('it works on full chip loop', () => {
    const registry = createChipLoopRegistry(chips.slice(0, 6));
    const loop = [chips[0], chips[1], chips[2], chips[3], chips[4], chips[5]] satisfies ChipLoopInc;

    expect(registry.generate(loop)).toEqual(loop);
    expect(() => registry.generate(loop)).toThrowError();
    registry.reset();
    expect(registry.generate(loop)).toEqual(loop);
    expect(() => registry.generate(loop)).toThrowError();
  });

  test('it works on incomplete chip loop', () => {
    const registry = createChipLoopRegistry(chips.slice(0, 6));
    const loop = [
      chips[0],
      chips[1],
      chips[2],
      chips[3],
      chips[4],
      undefined,
    ] satisfies ChipLoopInc;
    const expected = [
      chips[0],
      chips[1],
      chips[2],
      chips[3],
      chips[4],
      chips[5],
    ] satisfies ChipLoopInc;

    expect(registry.generate(loop)).toEqual(expected);
    expect(registry.generate(loop)).toBeUndefined();
    registry.reset();
    expect(registry.generate(loop)).toEqual(expected);
    expect(registry.generate(loop)).toBeUndefined();
  });

  test('it works with multiple options', () => {
    const registry = createChipLoopRegistry(chips);
    const loop = [
      undefined,
      chips[0],
      chips[1],
      chips[2],
      chips[3],
      chips[4],
    ] satisfies ChipLoopInc;

    const results = [
      registry.generate(loop)![5],
      registry.generate(loop)![5],
      registry.generate(loop)![5],
    ];
    expect(registry.generate(loop)).toBeUndefined();

    expect(results).toContain(chips[5]);
    expect(results).toContain(chips[6]);
    expect(results).toContain(chips[7]);
  });

  test('it normalizes correctly', () => {
    const registry = createChipLoopRegistry(chips.slice(0, 6));
    const loop1 = [
      chips[4],
      undefined,
      chips[0],
      chips[1],
      chips[2],
      chips[3],
    ] satisfies ChipLoopInc;
    const loop2 = [
      undefined,
      chips[0],
      chips[1],
      chips[2],
      chips[3],
      chips[4],
    ] satisfies ChipLoopInc;
    const loop3 = [
      chips[2],
      chips[3],
      chips[4],
      undefined,
      chips[0],
      chips[1],
    ] satisfies ChipLoopInc;

    const expected = [
      chips[0],
      chips[1],
      chips[2],
      chips[3],
      chips[4],
      chips[5],
    ] satisfies ChipLoopInc;

    expect(registry.generate(loop1)).toEqual(expected);
    expect(registry.generate(loop2)).toBeUndefined();
    expect(registry.generate(loop3)).toBeUndefined();
  });

  test('supports remove() and rejects full loops failing checkLoop', () => {
    const registry = createChipLoopRegistry(chips.slice(0, 6));
    const loop = [chips[0], chips[1], chips[2], chips[3], chips[4], chips[5]] as [
      Chip,
      Chip,
      Chip,
      Chip,
      Chip,
      Chip,
    ];

    expect(() => registry.generate(loop, () => false)).toThrow('Loop is invalid.');
    expect(registry.has(loop)).toBe(false);

    registry.add(loop);
    expect(registry.has(loop)).toBe(true);
    registry.remove(loop);
    expect(registry.has(loop)).toBe(false);
  });
});
