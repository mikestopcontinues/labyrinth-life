// import

import { Polygon } from '@svgdotjs/svg.js';
import { HEX_JOINTS } from 'db';
import { degToRad, type Point } from './geometry';

// types

export type HexPoints = [Point, Point, Point, Point, Point, Point];
export type TrianglePoints = [Point, Point, Point];

// fns

export const isHexPoints = (points: Array<Point>): points is HexPoints => {
  return points.length === HEX_JOINTS;
};

export const getHexPoints = (
  radius: number,
  pointyTop = false,
): HexPoints => {
  const points: Array<Point> = [];
  const start = pointyTop ? -90 : 240;

  for (let i = 0; i < HEX_JOINTS; i++) {
    const angle = degToRad(start + (i * 60));
    const x = radius * Math.cos(angle);
    const y = radius * Math.sin(angle);
    points.push([x, y]);
  }

  if (!isHexPoints(points)) {
    throw new Error();
  }

  return points;
};

export const createHex = (radius: number, pointyTop = false): Polygon => {
  return new Polygon().plot(getHexPoints(radius, pointyTop));
};

export const getTrianglePoints = (radius: number): TrianglePoints => {
  const points: Array<Point> = [[0, 0]];

  for (let i = 0; i < 2; i++) {
    const angle = degToRad(240 + (i * 60));
    const x = radius * Math.cos(angle);
    const y = radius * Math.sin(angle);
    points.push([x, y]);
  }

  return points as TrianglePoints;
};

export const createTriangle = (radius: number): Polygon => {
  return new Polygon().plot(getTrianglePoints(radius));
};
