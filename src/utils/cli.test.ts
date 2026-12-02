// import

import { describe, test, expect } from 'vitest';
import { cli } from './cli';

// test

describe('cli{}', () => {
  describe('.color(color, value)', () => {
    test('wraps value in correct color code', () => {
      const res1 = cli.color('#ff0000', 'Hello');
      // eslint-disable-next-line no-control-regex
      expect(res1).toMatch(/\[38;2;255;0;0mHello\[39m/);

      const res2 = cli.color(
        {
          oklch_l: 0.5,
          oklch_c: 0.2,
          oklch_h: 270,
        },
        'World',
      );
      // eslint-disable-next-line no-control-regex
      expect(res2).toMatch(/\[38;2;59;81;211mWorld\[39m/);
    });
  });

  describe('.bgColor(color, value)', () => {
    test('wraps value in correct background color code', () => {
      const res1 = cli.bgColor('#00ff00', 'Hello');
      // eslint-disable-next-line no-control-regex
      expect(res1).toMatch(/\[48;2;0;255;0mHello\[49m/);

      const res2 = cli.bgColor(
        {
          oklch_l: 0.5,
          oklch_c: 0.2,
          oklch_h: 270,
        },
        'World',
      );
      // eslint-disable-next-line no-control-regex
      expect(res2).toMatch(/\[48;2;59;81;211mWorld\[49m/);
    });
  });
});
