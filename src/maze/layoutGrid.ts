// import

import { edges, type LayoutCardInsert } from 'db';
import { defineHex, Direction, Grid, hexToOffset, Orientation } from 'honeycomb-grid';
import type { GridInput } from 'utils/grid';

// classes

export class LayoutCardHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  card: Partial<LayoutCardInsert> = {};

  get entry() {
    return edges.some((edge) => {
      return this.card[`edge_${edge}`] === 'entry';
    });
  }

  get exit() {
    return edges.some((edge) => {
      return this.card[`edge_${edge}`] === 'exit';
    });
  }
}

export class LayoutCardGrid extends Grid<LayoutCardHex> {
  constructor(input?: GridInput<LayoutCardHex>) {
    super(LayoutCardHex, input as []);
  }
}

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

export class LayoutTileGrid extends Grid<LayoutTileHex> {
  constructor(input?: GridInput<LayoutTileHex>) {
    super(LayoutTileHex, input as []);
  }
}
