// import

import { Direction } from 'honeycomb-grid';
import { EDGE, JOINT, type Edge, type EdgeDir, type Joint } from './constants';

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

export const adjacentDirs = <T extends EdgeDir>(dir: T): [EastDirs[T], WestDirs[T]] => {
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
  [Direction.N]: EDGE.N,
  [Direction.NE]: EDGE.NE,
  [Direction.SE]: EDGE.SE,
  [Direction.S]: EDGE.S,
  [Direction.SW]: EDGE.SW,
  [Direction.NW]: EDGE.NW,
} satisfies Record<EdgeDir, Edge>;
type DirEdges = typeof dirEdges;

export const dirToEdge = <T extends EdgeDir>(dir: T): DirEdges[T] => {
  return dirEdges[dir];
};

const flipEdges = {
  [EDGE.N]: EDGE.S,
  [EDGE.NE]: EDGE.SW,
  [EDGE.SE]: EDGE.NW,
  [EDGE.S]: EDGE.N,
  [EDGE.SW]: EDGE.NE,
  [EDGE.NW]: EDGE.SE,
} satisfies Record<Edge, Edge>;
type FlipEdges = typeof flipEdges;

export const flipEdge = <T extends Edge>(edge: T): FlipEdges[T] => {
  return flipEdges[edge];
};

const jointDirs = {
  nw_nn: [
    [Direction.NW, JOINT.E],
    [Direction.N, JOINT.SW],
  ],
  nn_ne: [
    [Direction.N, JOINT.SE],
    [Direction.NE, JOINT.W],
  ],
  ne_se: [
    [Direction.NE, JOINT.SW],
    [Direction.SE, JOINT.NW],
  ],
  se_ss: [
    [Direction.SE, JOINT.W],
    [Direction.S, JOINT.NE],
  ],
  ss_sw: [
    [Direction.S, JOINT.NW],
    [Direction.SW, JOINT.E],
  ],
  sw_nw: [
    [Direction.SW, JOINT.NE],
    [Direction.NW, JOINT.SE],
  ],
} satisfies Record<Joint, [[EdgeDir, Joint], [EdgeDir, Joint]]>;
type JointDirs = typeof jointDirs;

export const jointToDirs = <T extends Joint>(joint: T): JointDirs[T] => {
  return jointDirs[joint];
};

const dirJoints = {
  [Direction.N]: [JOINT.NW, JOINT.NE],
  [Direction.NE]: [JOINT.NE, JOINT.E],
  [Direction.SE]: [JOINT.E, JOINT.SE],
  [Direction.S]: [JOINT.SE, JOINT.SW],
  [Direction.SW]: [JOINT.SW, JOINT.W],
  [Direction.NW]: [JOINT.W, JOINT.NW],
} satisfies Record<EdgeDir, [Joint, Joint]>;
type DirJoints = typeof dirJoints;

export const dirToJoint = <T extends EdgeDir>(dir: T): DirJoints[T] => {
  return dirJoints[dir];
};

const jointSlopes = {
  [JOINT.NW]: Math.tan((11 * Math.PI) / 6), // 330 degrees
  [JOINT.NE]: Math.tan(Math.PI / 6), // 30 degrees
  [JOINT.E]: Math.tan(Math.PI / 2), // 90 degrees
  [JOINT.SE]: Math.tan((5 * Math.PI) / 6), // 150 degrees
  [JOINT.SW]: Math.tan((7 * Math.PI) / 6), // 210 degrees
  [JOINT.W]: Math.tan((3 * Math.PI) / 2), // 270 degrees
} satisfies Record<Joint, number>;

export const jointToSlope = (joint: Joint): number => {
  return jointSlopes[joint];
};
