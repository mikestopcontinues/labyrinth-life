// import

import { Direction, hexToOffset, type HexOffset } from 'honeycomb-grid';

// types

export type TileDirectionInput = {
  offset: HexOffset;
  isPointy: boolean;
  q: number;
  r: number;
};

// fns

const mod = (n: number, m: number): number => ((n % m) + m) % m;

export const getTileDirection = (input: TileDirectionInput): Direction.N | Direction.S | null => {
  const { col: x, row: y } = hexToOffset(input);
  const xMod = mod(x, 2);
  const yMod = mod(y, 3);

  if (xMod === 0) {
    if (yMod === 1) return Direction.S;
    if (yMod === 2) return Direction.N;
    return null;
  }

  if (yMod === 0) return Direction.N;
  if (yMod === 2) return Direction.S;
  return null;
};

export const requireTileDirection = (input: TileDirectionInput): Direction.N | Direction.S => {
  const dir = getTileDirection(input);
  if (dir === null) {
    throw new Error('Impossible tile');
  }
  return dir;
};
