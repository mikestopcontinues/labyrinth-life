// import

import { describe, test, expect } from 'vitest';
import { Direction } from 'honeycomb-grid';
import {
  adjacentDirs,
  dirToEdge,
  dirToJoint,
  edgeToDir,
  eastwardDir,
  flipDir,
  flipEdge,
  jointToDirs,
  jointToSlope,
  westwardDir,
} from './compass';
import { EDGE, JOINT, edges, joints, type EdgeDir } from './constants';

// vars

const edgeDirs: EdgeDir[] = [
  Direction.N,
  Direction.NE,
  Direction.SE,
  Direction.S,
  Direction.SW,
  Direction.NW,
];

// test

describe('compass direction helpers', () => {
  test('flipDir() is an involution across all 8 directions', () => {
    const pairs: Array<[Direction, Direction]> = [
      [Direction.N, Direction.S],
      [Direction.NE, Direction.SW],
      [Direction.E, Direction.W],
      [Direction.SE, Direction.NW],
    ];

    for (const [a, b] of pairs) {
      expect(flipDir(a)).toBe(b);
      expect(flipDir(b)).toBe(a);
      expect(flipDir(flipDir(a))).toBe(a);
    }
  });

  test('eastwardDir() and westwardDir() rotate clockwise and counter-clockwise and invert each other', () => {
    expect(eastwardDir(Direction.N)).toBe(Direction.NE);
    expect(eastwardDir(Direction.NE)).toBe(Direction.SE);
    expect(eastwardDir(Direction.SE)).toBe(Direction.S);
    expect(eastwardDir(Direction.S)).toBe(Direction.SW);
    expect(eastwardDir(Direction.SW)).toBe(Direction.NW);
    expect(eastwardDir(Direction.NW)).toBe(Direction.N);

    for (const dir of edgeDirs) {
      expect(westwardDir(eastwardDir(dir))).toBe(dir);
      expect(eastwardDir(westwardDir(dir))).toBe(dir);
    }
  });

  test('adjacentDirs() returns [eastward, westward] neighbors', () => {
    for (const dir of edgeDirs) {
      expect(adjacentDirs(dir)).toEqual([eastwardDir(dir), westwardDir(dir)]);
    }
  });
});

describe('compass edge helpers', () => {
  test('edgeToDir() and dirToEdge() are inverses', () => {
    for (const edge of edges) {
      const dir = edgeToDir(edge);
      expect(dirToEdge(dir)).toBe(edge);
    }

    expect(edgeToDir(EDGE.N)).toBe(Direction.N);
    expect(edgeToDir(EDGE.NE)).toBe(Direction.NE);
    expect(edgeToDir(EDGE.SE)).toBe(Direction.SE);
    expect(edgeToDir(EDGE.S)).toBe(Direction.S);
    expect(edgeToDir(EDGE.SW)).toBe(Direction.SW);
    expect(edgeToDir(EDGE.NW)).toBe(Direction.NW);
  });

  test('flipEdge() matches flipDir() for every edge', () => {
    for (const edge of edges) {
      expect(flipEdge(flipEdge(edge))).toBe(edge);
      expect(edgeToDir(flipEdge(edge))).toBe(flipDir(edgeToDir(edge)));
    }
  });
});

describe('compass joint helpers', () => {
  test('jointToDirs() maps each joint to its two neighboring hex directions and shared joints', () => {
    expect(jointToDirs(JOINT.NW)).toEqual([
      [Direction.NW, JOINT.E],
      [Direction.N, JOINT.SW],
    ]);
    expect(jointToDirs(JOINT.NE)).toEqual([
      [Direction.N, JOINT.SE],
      [Direction.NE, JOINT.W],
    ]);
    expect(jointToDirs(JOINT.E)).toEqual([
      [Direction.NE, JOINT.SW],
      [Direction.SE, JOINT.NW],
    ]);
    expect(jointToDirs(JOINT.SE)).toEqual([
      [Direction.SE, JOINT.W],
      [Direction.S, JOINT.NE],
    ]);
    expect(jointToDirs(JOINT.SW)).toEqual([
      [Direction.S, JOINT.NW],
      [Direction.SW, JOINT.E],
    ]);
    expect(jointToDirs(JOINT.W)).toEqual([
      [Direction.SW, JOINT.NE],
      [Direction.NW, JOINT.SE],
    ]);
  });

  test('dirToJoint() returns the two joints flanking each edge direction', () => {
    expect(dirToJoint(Direction.N)).toEqual([JOINT.NW, JOINT.NE]);
    expect(dirToJoint(Direction.NE)).toEqual([JOINT.NE, JOINT.E]);
    expect(dirToJoint(Direction.SE)).toEqual([JOINT.E, JOINT.SE]);
    expect(dirToJoint(Direction.S)).toEqual([JOINT.SE, JOINT.SW]);
    expect(dirToJoint(Direction.SW)).toEqual([JOINT.SW, JOINT.W]);
    expect(dirToJoint(Direction.NW)).toEqual([JOINT.W, JOINT.NW]);
  });

  test('jointToSlope() computes tangent slope for every joint', () => {
    const expected: Record<(typeof joints)[number], number> = {
      nw_nn: Math.tan((11 * Math.PI) / 6),
      nn_ne: Math.tan(Math.PI / 6),
      ne_se: Math.tan(Math.PI / 2),
      se_ss: Math.tan((5 * Math.PI) / 6),
      ss_sw: Math.tan((7 * Math.PI) / 6),
      sw_nw: Math.tan((3 * Math.PI) / 2),
    };

    for (const joint of joints) {
      expect(jointToSlope(joint)).toBeCloseTo(expected[joint], 5);
    }
  });
});
