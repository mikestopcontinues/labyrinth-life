// import

import { isDefined } from 'utils/rambo';

// types

export type Point = [number, number];

// fns

export const degToRad = (deg: number): number => {
  return deg * (Math.PI / 180);
};

export const radToDeg = (rad: number): number => {
  return rad * (180 / Math.PI);
};

export const roundPoint = (p: Point, digits = 1): Point => {
  return [
    parseFloat(p[0].toFixed(digits)),
    parseFloat(p[1].toFixed(digits)),
  ];
};

export const pointAngle = (
  p1: Point,
  p2: Point,
  result: 'rad' | 'deg' = 'deg',
): number => {
  const rad = Math.atan2(p2[1] - p1[1], p2[0] - p1[0]);
  return result === 'rad' ? rad : radToDeg(rad);
};

export const pointMean = (
  ...points: Point[]
): Point => {
  return [
    points.reduce((sum, p) => sum + p[0], 0) / points.length,
    points.reduce((sum, p) => sum + p[1], 0) / points.length
  ];
};

export const pointDistance = (
  p1: Point,
  p2: Point,
): number => {
  return Math.sqrt(
    Math.pow(p2[0] - p1[0], 2)
    + Math.pow(p2[1] - p1[1], 2),
  );
};

export const pointTravel = (
  p1: Point,
  p2: Point,
  weight: number,
): Point => {
  if (p1[0] === p2[0] && p1[1] === p2[1]) {
    return p1;
  }

  if (weight === 0) return p1;
  if (weight === 1) return p2;

  return [
    p1[0] + weight * (p2[0] - p1[0]),
    p1[1] + weight * (p2[1] - p1[1]),
  ];
};

export const lineExtendBy = (
  p1: Point,
  p2: Point,
  distance: number,
): Point => {
  const angle = pointAngle(p1, p2, 'rad');
  return [
    p2[0] + (Math.cos(angle) * distance),
    p2[1] + (Math.sin(angle) * distance),
  ];
};

export const getPythagorean = (
  a?: number,
  b?: number,
  c?: number,
): number => {
  const defined = [a, b, c].filter(isDefined) as [number, number];

  if (defined.length !== 2) {
    throw new Error('Exactly two sides must be defined');
  }

  if (defined[0] >= defined[1]) {
    throw new Error('Leg must be less than hypotenuse');
  }

  if (isDefined(b) && isDefined(c)) {
    return Math.sqrt((c ** 2) - (b ** 2));
  }

  if (isDefined(a) && isDefined(c)) {
    return Math.sqrt((c ** 2) - (a ** 2));
  }

  return Math.sqrt((a! ** 2) + (b! ** 2));
};

export const getSineEdge = (
  angle: number,
  opposite?: number,
  hypotenuse?: number,
): number => {
  if (isDefined(opposite) && !isDefined(hypotenuse)) {
    return opposite / Math.sin(degToRad(angle));
  }

  if (!isDefined(opposite) && isDefined(hypotenuse)) {
    return Math.sin(degToRad(angle)) * hypotenuse;
  }

  throw new Error('Exactly one side must be defined');
};

export const getCosineEdge = (
  angle: number,
  adjacent?: number,
  hypotenuse?: number,
): number => {
  if (isDefined(adjacent) && !isDefined(hypotenuse)) {
    return adjacent / Math.cos(degToRad(angle));
  }

  if (!isDefined(adjacent) && isDefined(hypotenuse)) {
    return Math.cos(degToRad(angle)) * hypotenuse;
  }

  throw new Error('Exactly one side must be defined');
};

export const getTangentEdge = (
  angle: number,
  opposite?: number,
  adjacent?: number,
): number => {
  if (isDefined(opposite) && !isDefined(adjacent)) {
    return opposite / Math.tan(degToRad(angle));
  }

  if (!isDefined(opposite) && isDefined(adjacent)) {
    return Math.tan(degToRad(angle)) * adjacent;
  }

  throw new Error('Exactly one side must be defined');
};

export const getPolygonPoints = (
  radius: number,
  sides: number
): { center: Point; points: Point[] } => {
  if (sides < 3) throw new Error('Polygon must have at least 3 sides.');

  const angleStep = (2 * Math.PI) / sides;
  const startAngle = -Math.PI / 2;
  const points: Point[] = [];

  // Generate points
  for (let i = 0; i < sides; i++) {
    const angle = startAngle + i * angleStep;
    const x = radius * Math.cos(angle);
    const y = radius * Math.sin(angle);
    points.push([x, y]);
  }

  // Initialize bounding box with the first point
  let xMin = points[0]![0];
  let xMax = points[0]![0];
  let yMin = points[0]![1];
  let yMax = points[0]![1];

  // Single loop to compute bounding box
  for (const p of points) {
    if (p[0] < xMin) xMin = p[0];
    if (p[0] > xMax) xMax = p[0];
    if (p[1] < yMin) yMin = p[1];
    if (p[1] > yMax) yMax = p[1];
  }

  const center: Point = [
    (xMin + xMax) / 2,
    (yMin + yMax) / 2,
  ];

  return { center, points };
};
