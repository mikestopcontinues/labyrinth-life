// import

import { describe, test, expect } from 'vitest';
import { indexBy } from './rambo';

// test

describe('indexBy(obj, fn)', () => {
  test('properly indexes object', () => {
    const arr = ['a', 'b', 'c'];
    const result = indexBy(arr, item => item);

    expect(result).toEqual({
      a: 'a',
      b: 'b',
      c: 'c'
    });
  });
});
