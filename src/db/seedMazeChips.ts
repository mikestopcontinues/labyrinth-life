// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import { mazeChipShapes, mazeChipStyles, type CardColor, type mazeChip, type MazeChipIns } from './schema';
import { cli } from '../utils/cli';

// fns

const printMazeChip = (chip: MazeChipIns, color: CardColor) => {
  return [
    chip.shape.padStart(10),
    cli.color(color, '■'),
    chip.style,
  ].join(' ');
};

const createMazeChips = (colors: CardColor[]): MazeChipIns[] => {
  const chips: MazeChipIns[] = [];
  let i = 0;

  for (const shape of mazeChipShapes) {
    for (const style of mazeChipStyles) {
      const color = colors[i++ * 2 + 1 % colors.length]!;
      chips.push({
        shape,
        style,
        color_id: color.id,
      });

      console.info(printMazeChip(chips.at(-1)!, color));
    }
  }

  return chips;
};

// export

export const seedMazeChips = async (
  db: LibSQLDatabase,
  table: typeof mazeChip,
  colors: CardColor[],
) => {
  return db.insert(table)
    .values(createMazeChips(colors))
    .returning();
};
