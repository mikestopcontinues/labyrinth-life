// import

import { edges, type LayoutCardInsert } from 'db';
import { defineHex, Grid, Orientation } from 'honeycomb-grid';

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

export class LayoutCardGrid extends Grid<LayoutCardHex> {}
