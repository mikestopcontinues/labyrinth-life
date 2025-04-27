// import

import type { GameCardSelect, GameTileSelect } from 'db';
import { type ObjIndex } from 'utils/rambo';

// types

export type TileValueOpts = {
  span?: number;
  exit?: number;
};

// vars

const PATH_VALUE = 1;
const EXIT_VALUE = 1.5;

// fns

const getTileValue = (tile: GameTileSelect, opts: TileValueOpts = {}) => {
  const { span = PATH_VALUE, exit = EXIT_VALUE } = opts;

  return (tile.path_nn ? exit : 0)
    + (tile.path_se ? span : 0)
    + (tile.path_sw ? span : 0);
};

export const getCardValue = (
  loop: GameCardSelect,
  tilesById: ObjIndex<GameTileSelect>,
  opts: TileValueOpts = {},
) => {
  return [
    tilesById[loop.tile_nn_id]!,
    tilesById[loop.tile_ne_id]!,
    tilesById[loop.tile_se_id]!,
    tilesById[loop.tile_ss_id]!,
    tilesById[loop.tile_sw_id]!,
    tilesById[loop.tile_nw_id]!,
  ]
    .map(tile => getTileValue(tile, opts))
    .reduce((a, b) => a + b, 0);
};
