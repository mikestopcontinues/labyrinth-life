import type { CoordKey, EdgeIdx, HexCoord } from './types';

export const SQRT3 = Math.sqrt(3);

/**
 * Axial deltas for flat-top hexagons matching EDGE_NAMES = ['nn', 'ne', 'se', 'ss', 'sw', 'nw'].
 * In SVG y-down coordinates: nn is straight up (0, -1), clockwise around the card.
 */
export const EDGE_DELTAS: readonly [HexCoord, HexCoord, HexCoord, HexCoord, HexCoord, HexCoord] = [
  { q: 0, r: -1 }, // 0: nn
  { q: 1, r: -1 }, // 1: ne
  { q: 1, r: 0 }, // 2: se
  { q: 0, r: 1 }, // 3: ss
  { q: -1, r: 1 }, // 4: sw
  { q: -1, r: 0 }, // 5: nw
];

export const ALL_EDGES: readonly EdgeIdx[] = [0, 1, 2, 3, 4, 5];

const toEdgeIdx = (n: number): EdgeIdx => ALL_EDGES[((n % 6) + 6) % 6]!;

export const coordKey = (coord: HexCoord): CoordKey => `${coord.q},${coord.r}`;

export const parseCoordKey = (key: CoordKey): HexCoord => {
  const [qStr, rStr] = key.split(',');
  return { q: Number(qStr), r: Number(rStr) };
};

export const neighborCoord = (coord: HexCoord, edge: EdgeIdx): HexCoord => {
  const d = EDGE_DELTAS[edge];
  return { q: coord.q + d.q, r: coord.r + d.r };
};

export const oppositeEdge = (edge: EdgeIdx): EdgeIdx => toEdgeIdx(edge + 3);
export const cwEdge = (edge: EdgeIdx): EdgeIdx => toEdgeIdx(edge + 1);
export const ccwEdge = (edge: EdgeIdx): EdgeIdx => toEdgeIdx(edge + 5);

/** Convert world edge to card-local sector index given clockwise card rotation (0..5). */
export const worldToLocalEdge = (worldEdge: EdgeIdx, rotation: EdgeIdx): EdgeIdx =>
  toEdgeIdx(worldEdge - rotation);

/** Convert card-local sector index to world edge given clockwise card rotation (0..5). */
export const localToWorldEdge = (localEdge: EdgeIdx, rotation: EdgeIdx): EdgeIdx =>
  toEdgeIdx(localEdge + rotation);

export const hexDistance = (a: HexCoord, b: HexCoord): number => {
  const dq = a.q - b.q;
  const dr = a.r - b.r;
  const ds = -a.q - a.r - (-b.q - b.r);
  return Math.max(Math.abs(dq), Math.abs(dr), Math.abs(ds));
};

export const hexToPixel = (coord: HexCoord, radius: number): readonly [number, number] => {
  const x = radius * 1.5 * coord.q;
  const y = radius * SQRT3 * (coord.r + coord.q / 2);
  return [x, y];
};

export const pixelToHex = (x: number, y: number, radius: number): HexCoord => {
  const qf = ((2 / 3) * x) / radius;
  const rf = ((-1 / 3) * x + (SQRT3 / 3) * y) / radius;
  const sf = -qf - rf;

  let q = Math.round(qf);
  let r = Math.round(rf);
  const s = Math.round(sf);

  const qDiff = Math.abs(q - qf);
  const rDiff = Math.abs(r - rf);
  const sDiff = Math.abs(s - sf);

  if (qDiff > rDiff && qDiff > sDiff) {
    q = -r - s;
  } else if (rDiff > sDiff) {
    r = -q - s;
  }

  return { q, r };
};

export const getCoordsWithinRadius = (maxRadius: number): HexCoord[] => {
  const coords: HexCoord[] = [];
  for (let q = -maxRadius; q <= maxRadius; q++) {
    const rMin = Math.max(-maxRadius, -q - maxRadius);
    const rMax = Math.min(maxRadius, -q + maxRadius);
    for (let r = rMin; r <= rMax; r++) {
      coords.push({ q, r });
    }
  }
  return coords;
};
