// import

import cli, { type CSPair } from 'ansi-styles';
import chroma from 'chroma-js';

// fns

export const ansiHue = (hue: number) => {
  const rgb = chroma.oklch(0.6, 0.1, hue).rgb();
  const open = cli.color.ansi16m(...rgb);

  return (val: string | { toString: () => string }): string => {
    return open + val.toString() + cli.color.close;
  };
};

export const ansi = (pair: CSPair) => {
  return (val: string | { toString: () => string }): string => {
    return pair.open + val.toString() + pair.close;
  };
};

// export

export const old = [
  25, 45, 59, 69,
  92, 125, 128, 173,
  210, 217, 260, 279,
  315, 327, 340, 357,
];

export const colors = Array.from({ length: 16 }, (_, i) => {
  return i * 360 / 16;
});
