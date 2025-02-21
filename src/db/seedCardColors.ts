// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { CardColorInsert, CardColorTable } from './schema';

// vars

// export const old_hsl_hues = [
//   25, 45, 59, 69,
//   92, 125, 128, 173,
//   210, 217, 260, 279,
//   315, 327, 340, 357,
// ];

// fns

const createCardColors = (): CardColorInsert[] => {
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

// export

export const seedCardColors = async (
  db: LibSQLDatabase,
  table: CardColorTable,
) => {
  return db.insert(table)
    .values(createCardColors())
    .returning();
};
