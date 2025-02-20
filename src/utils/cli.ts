// import

import raw, { backgroundColorNames, colorNames, foregroundColorNames, modifierNames } from 'ansi-styles';
import { mapToObj } from './rambo';
import chroma from 'chroma-js';
import type { CardColorInsert } from '../db/schema';

// vars

type Stringable = string | { toString: () => string };
type ColorInput = chroma.ChromaInput | CardColorInsert;

// fns

const parseColor = (color: ColorInput): chroma.ChromaInput => {
  if (typeof color === 'object' && 'oklch_h' in color) {
    return chroma.oklch(color.oklch_l, color.oklch_c, color.oklch_h);
  }

  return color;
};

// config

export const cli = {
  color(color: ColorInput, val: Stringable) {
    const str = typeof val === 'string' ? val : val.toString();
    const ansi = raw.color.ansi16m(...chroma(parseColor(color)).rgb());

    return ansi + str + raw.color.close;
  },

  bgColor(color: ColorInput, val: Stringable) {
    const str = typeof val === 'string' ? val : val.toString();
    const ansi = raw.bgColor.ansi16m(...chroma(parseColor(color)).rgb());

    return ansi + str + raw.bgColor.close;
  },

  ...mapToObj([
    ...backgroundColorNames,
    ...colorNames,
    ...foregroundColorNames,
    ...modifierNames,
  ], (key) => {
    return (val: Stringable) => {
      const str = typeof val === 'string' ? val : val.toString();

      return raw[key].open + str + raw[key].close;
    };
  })
};

// export

export type * from 'ansi-styles';
