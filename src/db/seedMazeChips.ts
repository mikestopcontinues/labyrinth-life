// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import { mazeChipShapes, mazeChipStyles, type mazeChip, type MazeChipIns } from './schema';
import { ansiHue, colors } from './colors';

// fns

const printMazeChip = (chip: MazeChipIns) => {
  return [
    chip.shape.padStart(10),
    ansiHue(chip.hue)('■'),
    chip.style,
  ].join(' ');
};

const createMazeChips = (): MazeChipIns[] => {
  const chips: MazeChipIns[] = [];
  let i = 0;

  for (const shape of mazeChipShapes) {
    for (const style of mazeChipStyles) {
      chips.push({
        shape,
        style,
        hue: colors[i++ * 2 + 1 % colors.length]!,
      });
    }
  }

  console.info(chips.map(printMazeChip).join('\n'));

  return chips;
};

// export

export const seedMazeChips = async (
  db: LibSQLDatabase,
  table: typeof mazeChip,
) => {
  return db.insert(table)
    .values(createMazeChips())
    .returning();
};
