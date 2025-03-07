// import

import { Direction } from 'honeycomb-grid';

// types

export type Edge = typeof edges[number];
export type EdgeDir = Exclude<Direction, Direction.E | Direction.W>;
export type Joint = typeof joints[number];

// vars

export const HEX_EDGES = 6;
export const HEX_JOINTS = 6;

export const edges = [
  'nn', 'ne', 'se',
  'ss', 'sw', 'nw',
] as const;

export const joints = [
  'nw_nn', 'nn_ne', 'ne_se',
  'se_ss', 'ss_sw', 'sw_nw',
] as const;

// fns

const flipDirs = {
  [Direction.N]: Direction.S,
  [Direction.NE]: Direction.SW,
  [Direction.E]: Direction.W,
  [Direction.SE]: Direction.NW,
  [Direction.S]: Direction.N,
  [Direction.SW]: Direction.NE,
  [Direction.W]: Direction.E,
  [Direction.NW]: Direction.SE,
} satisfies Record<Direction, Direction>;
type FlipDirs = typeof flipDirs;

export const flipDir = <T extends Direction>(dir: T): FlipDirs[T] => {
  return flipDirs[dir];
};

const eastDirs = {
  [Direction.N]: Direction.NE,
  [Direction.NE]: Direction.SE,
  [Direction.SE]: Direction.S,
  [Direction.S]: Direction.SW,
  [Direction.SW]: Direction.NW,
  [Direction.NW]: Direction.N,
} satisfies Record<EdgeDir, EdgeDir>;
type EastDirs = typeof eastDirs;

export const eastwardDir = <T extends EdgeDir>(dir: T): EastDirs[T] => {
  return eastDirs[dir];
};

const westDirs = {
  [Direction.N]: Direction.NW,
  [Direction.NW]: Direction.SW,
  [Direction.SW]: Direction.S,
  [Direction.S]: Direction.SE,
  [Direction.SE]: Direction.NE,
  [Direction.NE]: Direction.N,
} satisfies Record<EdgeDir, EdgeDir>;
type WestDirs = typeof westDirs;

export const westwardDir = <T extends EdgeDir>(dir: T): WestDirs[T] => {
  return westDirs[dir];
};

export const adjacentDirs = <T extends EdgeDir>(
  dir: T,
): [EastDirs[T], WestDirs[T]] => {
  return [eastwardDir(dir), westwardDir(dir)];
};

const edgeDirs = {
  nn: Direction.N,
  ne: Direction.NE,
  se: Direction.SE,
  ss: Direction.S,
  sw: Direction.SW,
  nw: Direction.NW,
} satisfies Record<Edge, EdgeDir>;
type EdgeDirs = typeof edgeDirs;

export const edgeToDir = <T extends Edge>(edge: T): EdgeDirs[T] => {
  return edgeDirs[edge];
};

const dirEdges = {
  [Direction.N]: 'nn',
  [Direction.NE]: 'ne',
  [Direction.SE]: 'ss',
  [Direction.S]: 'sw',
  [Direction.SW]: 'nw',
  [Direction.NW]: 'nn',
} satisfies Record<EdgeDir, Edge>;
type DirEdges = typeof dirEdges;

export const dirToEdge = <T extends EdgeDir>(dir: T): DirEdges[T] => {
  return dirEdges[dir];
};

const jointDirs = {
  nw_nn: [
    [Direction.NW, 'ne_se'],
    [Direction.N, 'ss_sw'],
  ],
  nn_ne: [
    [Direction.N, 'se_ss'],
    [Direction.NE, 'sw_nw'],
  ],
  ne_se: [
    [Direction.NE, 'ss_sw'],
    [Direction.SE, 'nw_nn'],
  ],
  se_ss: [
    [Direction.SE, 'sw_nw'],
    [Direction.S, 'nn_ne'],
  ],
  ss_sw: [
    [Direction.S, 'nw_nn'],
    [Direction.SW, 'ne_se'],
  ],
  sw_nw: [
    [Direction.SW, 'nn_ne'],
    [Direction.NW, 'se_ss'],
  ],
} satisfies Record<Joint, [[EdgeDir, Joint], [EdgeDir, Joint]]>;
type JointDirs = typeof jointDirs;

export const jointToDirs = <T extends Joint>(
  joint: T,
): JointDirs[T] => {
  return jointDirs[joint];
};

const dirJoints = {
  [Direction.N]: ['nw_nn', 'nn_ne'],
  [Direction.NE]: ['nn_ne', 'ne_se'],
  [Direction.SE]: ['ne_se', 'se_ss'],
  [Direction.S]: ['se_ss', 'ss_sw'],
  [Direction.SW]: ['ss_sw', 'sw_nw'],
  [Direction.NW]: ['sw_nw', 'nw_nn'],
} satisfies Record<EdgeDir, [Joint, Joint]>;
type DirJoints = typeof dirJoints;

export const dirToJoint = <T extends EdgeDir>(dir: T): DirJoints[T] => {
  return dirJoints[dir];
};
