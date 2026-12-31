import { describe, expect, it } from 'vitest';
import { paths } from './router';

describe('paths URL builder', () => {
  it('formats home, settings, and play routes with boolean, numeric, string, and omitted params', () => {
    expect(paths.home()).toBe('/');
    expect(paths.settings()).toBe('/settings');
    expect(paths.play()).toBe('/play');
    expect(
      paths.play({
        seed: 's1',
        players: 3,
        goals: false,
        speed: 'fast',
        kit: '',
        ai: undefined,
      }),
    ).toBe('/play?seed=s1&players=3&goals=0&speed=fast');
    expect(paths.settings({ goals: true })).toBe('/settings?goals=1');
    expect(paths.settings({ seed: '' })).toBe('/settings');
  });
});
