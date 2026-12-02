// import

import type { Direction } from 'honeycomb-grid';

// types

export type Edge = (typeof edges)[number];
export type EdgeDir = Exclude<Direction, Direction.E | Direction.W>;
export type Joint = (typeof joints)[number];

export type EdgeKey = `edge_${Edge}`;
export type TileKey = `tile_${Edge}`;
export type ChipKey = `chip_${Joint}`;

export type EdgeType = (typeof edgeTypes)[number];
export type GamePowerName = (typeof gamePowerNames)[number];
export type GameTileName = (typeof gameTileNames)[number];

// vars

export const HEX_EDGES = 6;
export const HEX_JOINTS = 6;
export const PACK_CARDS = 120;

export const GAME_LOOPS = 58;
export const GAME_POWERS = 16;
export const GAME_TILES = 5;
export const MAZE_CHIPS = 8;

export const edges = ['nn', 'ne', 'se', 'ss', 'sw', 'nw'] as const;

export const EDGE = {
  N: 'nn',
  NE: 'ne',
  SE: 'se',
  S: 'ss',
  SW: 'sw',
  NW: 'nw',
} satisfies Record<string, Edge>;

export const joints = ['nw_nn', 'nn_ne', 'ne_se', 'se_ss', 'ss_sw', 'sw_nw'] as const;

export const JOINT = {
  NW: 'nw_nn',
  NE: 'nn_ne',
  E: 'ne_se',
  SE: 'se_ss',
  SW: 'ss_sw',
  W: 'sw_nw',
} satisfies Record<string, Joint>;

// vars

export const gamePowerNames = [
  'brawn',
  'charm',
  'command',
  'creativity',
  'curiosity',
  'deviance',
  'faith',
  'greed',
  'gusto',
  'know-how',
  'logic',
  'luck',
  'lust',
  'philosophy',
  'stealth',
  'wit',
] as const;

export const gameTileNames = ['wall', 'loop', 'east', 'west', 'fork'] as const;

export const edgeKeys: EdgeKey[] = edges.map((edge) => `edge_${edge}` as const);
export const tileKeys: TileKey[] = edges.map((edge) => `tile_${edge}` as const);
export const chipKeys: ChipKey[] = joints.map((joint) => `chip_${joint}` as const);

export const mazeChipShapes = ['circle', 'triangle', 'square', 'hexagon'] as const;
export const mazeChipStyles = ['solid', 'outline'] as const;

export const edgeTypes = ['entry', 'exit'] as const;
