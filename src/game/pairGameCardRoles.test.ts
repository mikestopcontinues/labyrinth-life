// import

import { describe, test, expect } from 'vitest';
import { pickExtraCards } from './pairGameCardRoles';
import { createRandom } from 'utils/random';
import type { Loop } from './pairGameCardModels';

// vars

const loops = [
  { id: 1, value: 1 },
  { id: 2, value: 2 },
  { id: 3, value: 3 },
  { id: 4, value: 4 },
  { id: 5, value: 5 },
] as Loop[];

// test

describe('pickExtraCards()', () => {
  type Test = { seed: string; res: number[] };

  test.each([
    { seed: 'a', res: [3, 4, 2] },
    { seed: 'b', res: [4, 2, 5] },
    { seed: 'c', res: [4, 2, 3] },
  ] as Test[])('seed "$seed" => $res', ({ seed, res }) => {
    const random = createRandom(seed);
    const extraCards = pickExtraCards(loops, 3, random);
    expect(extraCards.map(card => card.id)).toEqual(res);
  });

  test('returns max all loops when count too high', () => {
    expect(pickExtraCards(loops, 100)).toHaveLength(loops.length);
  });
});
