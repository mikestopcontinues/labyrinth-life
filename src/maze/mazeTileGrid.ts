// import

import type { LayoutCardSelect, LayoutTileSelect, MazeCardSelect } from 'db';
import { defineHex, Grid, Orientation } from 'honeycomb-grid';

// class

export class MazePath {
  tile_1: MazeTileHex;
  tile_2: MazeTileHex;
  tile_1_id: number;
  tile_2_id: number;

  constructor(
    tile_1: MazeTileHex,
    tile_2: MazeTileHex,
  ) {
    if (tile_1.id > tile_2.id) {
      [tile_1, tile_2] = [tile_2, tile_1];
    }

    this.tile_1 = tile_1;
    this.tile_2 = tile_2;
    this.tile_1_id = tile_1.id;
    this.tile_2_id = tile_2.id;
  }
}

export class MazeTileHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  id!: number;
  grid!: MazeTileGrid;
  layout!: LayoutCardSelect;
  card!: MazeCardSelect;
  tile!: LayoutTileSelect;

  path_nn?: MazePath;
  path_ne?: MazePath;
  path_se?: MazePath;
  path_ss?: MazePath;
  path_sw?: MazePath;
  path_nw?: MazePath;

  static create(
    id: number,
    grid: MazeTileGrid,
    layout: LayoutCardSelect,
    card: MazeCardSelect,
    tile: LayoutTileSelect,
  ) {
    const mult = 24;
    const hex = new MazeTileHex({
      q: tile.qrs_q + (layout.qrs_q * mult),
      r: tile.qrs_r + (layout.qrs_r * mult),
      s: tile.qrs_s + (layout.qrs_s * mult),
    });
    hex.id = id;
    hex.grid = grid;
    hex.layout = layout;
    hex.card = card;
    hex.tile = tile;

    return hex;
  }
}

export class MazeTileGrid extends Grid<MazeTileHex> {}
