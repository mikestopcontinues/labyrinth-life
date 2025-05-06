// import

import type { LayoutInsert } from 'db';

// fns

export const createLayouts = (): LayoutInsert[] => {
  return [
    { name: 'honeycomb', canon: true },
  ];
};
