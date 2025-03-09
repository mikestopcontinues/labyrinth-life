// import

import { defineHex, Direction, Grid, Orientation, hexToOffset } from 'honeycomb-grid';

// class

export class LayoutTileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  getDir(): Direction.N | Direction.S | null {
    const { col: x, row: y } = hexToOffset(this);
    const xMod = (x + 222_222_222) % 2;
    const yMod = (y + 333_333_333) % 3;

    if (xMod === 0) {
      switch (yMod) {
        case 0: return null;
        case 1: return Direction.S;
        case 2: return Direction.N;
      }
    } else {
      switch (yMod) {
        case 0: return Direction.N;
        case 1: return null;
        case 2: return Direction.S;
      }
    }

    throw new Error();
  }
}

export class LayoutTileGrid extends Grid<LayoutTileHex> {}
