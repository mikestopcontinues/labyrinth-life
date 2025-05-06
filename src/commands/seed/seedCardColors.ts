// import

import type { CardColorInsert } from 'db';

// fns

export const createCardColors = (): CardColorInsert[] => {
  return [
    { color: 'red' },
    { color: 'peach' },
    { color: 'orange' },
    { color: 'amber' },
    { color: 'yellow' },
    { color: 'lime' },
    { color: 'green' },
    { color: 'emerald' },
    { color: 'teal' },
    { color: 'cyan' },
    { color: 'sky' },
    { color: 'blue' },
    { color: 'violet' },
    { color: 'purple' },
    { color: 'fuchsia' },
    { color: 'pink' },
  ].map((color, i): CardColorInsert => {
    return {
      ...color,
      name: color.color,
      oklch_l: 0.625,
      oklch_c: 0.1,
      oklch_h: i * 360 / 16,
    };
  });
};
