// import

// types

export type Point = [number, number];

// fns

export const degToRad = (deg: number): number => {
  return deg * (Math.PI / 180);
};

export const radToDeg = (rad: number): number => {
  return rad * (180 / Math.PI);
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

export const pointAngle = (
  p1: Point,
  p2: Point,
): number => {
  return Math.atan2(p2[1] - p1[1], p2[0] - p1[0]);
};

export const pointMean = (
  points: Point[],
): Point => {
  const x = points.reduce((sum, p) => sum + p[0], 0) / points.length;
  const y = points.reduce((sum, p) => sum + p[1], 0) / points.length;
  return [x, y];
};

export const pointInterpolate = (
  p1: Point,
  p2: Point,
  weight: number,
): Point => {
  if (weight < 0 || weight > 1) {
    throw new Error('Weight must be between 0 and 1');
  }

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

export const getUnknownSide = (a?: number, b?: number, c?: number): number => {
  if (a === undefined && b === undefined && c === undefined) {
    throw new Error('At least two sides must be provided');
  }

  if (a === undefined) {
    b = b!;
    c = c!;

    return Math.sqrt((c ** 2) - (b ** 2));
  }

  if (b === undefined) {
    a = a!;
    c = c!;

    return Math.sqrt((c ** 2) - (a ** 2));
  }

  if (c === undefined) {
    a = a!;
    b = b!;

    return Math.sqrt((a ** 2) + (b ** 2));
  }

  throw new Error('At least one side must be undefined');
};

export const pointsExtendTo = (
  p1: Point,
  p2: Point,
  distance: number,
): Point => {
  const angle = pointAngle(p1, p2);
  const x = p2[0] + Math.cos(angle) * distance;
  const y = p2[1] + Math.sin(angle) * distance;

  return [x, y];
};
