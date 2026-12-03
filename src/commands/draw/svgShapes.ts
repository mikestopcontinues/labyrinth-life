// import

import { Path, Polygon } from '@svgdotjs/svg.js';
import { HEX_JOINTS } from 'db';
import { degToRad, pointDistance, pointMean, pointTravel, type Point } from './geometry';
import { SvgPath } from './svgPath';

// types

export type HexPoints = [Point, Point, Point, Point, Point, Point];
export type TrianglePoints = [Point, Point, Point];

// fns

export const isHexPoints = (points: Array<Point>): points is HexPoints => {
  return points.length === HEX_JOINTS;
};

export const getHexPoints = (radius: number, pointyTop = false): HexPoints => {
  const points: Array<Point> = [];
  const start = pointyTop ? -90 : 240;

  for (let i = 0; i < HEX_JOINTS; i++) {
    const angle = degToRad(start + i * 60);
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

export const createRoundedHex = (radius: number, cornerRadius: number, pointyTop = false): Path => {
  const points = getHexPoints(radius, pointyTop);
  const path = new SvgPath();

  if (cornerRadius <= 0) {
    path.moveTo(...points[0]);
    for (let i = 1; i < HEX_JOINTS; i++) {
      path.lineTo(...points[i]!);
    }
    path.closePath();
    return new Path().plot(path.toString());
  }

  // For a 120° regular hexagon corner, setback along each adjacent edge is r * tan(30°) = r / sqrt(3).
  const maxCornerRadius = (radius * Math.sqrt(3)) / 2;
  const rad = Math.min(cornerRadius, maxCornerRadius);
  const setback = rad / Math.sqrt(3);

  for (let i = 0; i < HEX_JOINTS; i++) {
    const prev = points[(i + HEX_JOINTS - 1) % HEX_JOINTS]!;
    const curr = points[i]!;
    const next = points[(i + 1) % HEX_JOINTS]!;
    const pIn = pointTravel(curr, prev, setback / pointDistance(curr, prev));
    const pOut = pointTravel(curr, next, setback / pointDistance(curr, next));

    if (i === 0) {
      path.moveTo(...pIn);
    } else {
      path.lineTo(...pIn);
    }
    path.ellipticalArcCurveTo(rad, rad, 0, 0, 1, ...pOut);
  }
  path.closePath();

  return new Path().plot(path.toString());
};

export const createHexBadge = (radius: number): Polygon => {
  const [p1, p2, p3, , , p0] = getHexPoints(radius);
  return new Polygon().plot([[0, 0], pointMean(p0, p1), p1, p2, pointMean(p2, p3)]);
};

export const getTrianglePoints = (radius: number): TrianglePoints => {
  const angle0 = degToRad(240);
  const angle1 = degToRad(300);

  return [
    [0, 0],
    [radius * Math.cos(angle0), radius * Math.sin(angle0)],
    [radius * Math.cos(angle1), radius * Math.sin(angle1)],
  ];
};

export const createTriangle = (radius: number): Polygon => {
  return new Polygon().plot(getTrianglePoints(radius));
};
