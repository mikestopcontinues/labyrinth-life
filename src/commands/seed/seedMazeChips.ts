// import

import { mazeChipShapes, mazeChipStyles, type CardColorSelect, type MazeChipInsert } from 'db';
import { cli } from 'utils/cli';

// fns

export const createMazeChips = (
  colors: CardColorSelect[],
): MazeChipInsert[] => {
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
    }
  }

  return chips;
};

export const printMazeChip = (
  chip: MazeChipInsert,
  color: CardColorSelect,
) => {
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
