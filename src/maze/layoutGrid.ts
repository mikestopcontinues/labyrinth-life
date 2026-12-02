// import

import { edges, type LayoutCardInsert } from 'db';
import { defineHex, type Direction, Grid, Orientation } from 'honeycomb-grid';
import type { GridInput } from 'utils/grid';
import { getTileDirection } from './tileDirection';

// classes

export class LayoutCardHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  card: Partial<LayoutCardInsert> = {};

  get entry(): boolean {
    return edges.some((edge) => this.card[`edge_${edge}`] === 'entry');
  }

  get exit(): boolean {
    return edges.some((edge) => this.card[`edge_${edge}`] === 'exit');
  }
}

export class LayoutCardGrid extends Grid<LayoutCardHex> {
  constructor(input?: GridInput<LayoutCardHex>) {
    if (!input) {
      super(LayoutCardHex);
    } else if (typeof input === 'function') {
      super(LayoutCardHex, input);
    } else if (Array.isArray(input)) {
      super(LayoutCardHex, input);
    } else {
      super(LayoutCardHex, input);
    }
  }
}

export class LayoutTileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  getDir(): Direction.N | Direction.S | null {
    return getTileDirection(this);
  }
}

export class LayoutTileGrid extends Grid<LayoutTileHex> {
  constructor(input?: GridInput<LayoutTileHex>) {
    if (!input) {
      super(LayoutTileHex);
    } else if (typeof input === 'function') {
      super(LayoutTileHex, input);
    } else if (Array.isArray(input)) {
      super(LayoutTileHex, input);
    } else {
      super(LayoutTileHex, input);
    }
  }
}
