// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import { mazeChipShapes, mazeChipStyles, type CardColorSelect, type MazeChipTable, type MazeChipInsert } from './schema';
import { cli } from '../utils/cli';

// fns

const printMazeChip = (chip: MazeChipInsert, color: CardColorSelect) => {
  const shapes: Record<MazeChipInsert['shape'], string> = {
    circle: '●',
    square: '◆',
    triangle: '▲',
    hexagon: '⬢',
  };
  return [
    chip.shape.padStart(10),
    cli.color(color, shapes[chip.shape]),
    chip.style,
  ].join(' ');
};

const createMazeChips = (colors: CardColorSelect[]): MazeChipInsert[] => {
  const chips: MazeChipInsert[] = [];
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
  table: MazeChipTable,
  colors: CardColorSelect[],
) => {
  return db.insert(table)
    .values(createMazeChips(colors))
    .returning();
};
