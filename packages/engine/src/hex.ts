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

export const INFINITE_PLAYMAT_RADIUS = 3;

export type PlaymatColorIndex = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7;

export type PlaymatRimExit = {
  readonly kind: 'loop';
  readonly outCoord: HexCoord;
  readonly targetCoord: HexCoord;
  readonly targetEdge: EdgeIdx;
};

export type PlaymatRimLoop = {
  readonly id: string;
  readonly outCoord: HexCoord;
  readonly coordA: HexCoord;
  readonly edgeA: EdgeIdx;
  readonly coordB: HexCoord;
  readonly edgeB: EdgeIdx;
  /** Index into the 8 canonical bold power colors (1,2,3 = orange/gold/green; 5,6,7 = blue/orchid/rose). */
  readonly colorIndex: PlaymatColorIndex;
};

const ORIGIN: HexCoord = { q: 0, r: 0 };

const clockwiseAngleFromNorth = (c: HexCoord): number => {
  const [x, y] = hexToPixel(c, 1);
  const raw = Math.atan2(y, x) + Math.PI / 2;
  return ((raw % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
};

const SIDE_LOOP_COLOR_CYCLE: readonly PlaymatColorIndex[] = [1, 2, 3, 5, 6, 7];

/**
 * Resolves an outer edge exiting the boundary of an Infinite Play Mat of the given radius:
 * - Each of the 6*R side boundary hexes touches 2 mat hexes, forming a smooth perimeter U-turn loop.
 * - Each of the 6 corner-tip boundary hexes has NO connector and returns `null`, leaving open
 *   corner voids so players can still enter the void to escape an unfavorable goal!
 */
export const getPlaymatRimExit = (
  coord: HexCoord,
  edge: EdgeIdx,
  radius: number = INFINITE_PLAYMAT_RADIUS,
): PlaymatRimExit | null => {
  const outCoord = neighborCoord(coord, edge);
  if (hexDistance(ORIGIN, outCoord) <= radius) {
    return null;
  }

  for (const e of ALL_EDGES) {
    const cand = neighborCoord(outCoord, e);
    if (cand.q === coord.q && cand.r === coord.r) continue;
    if (hexDistance(ORIGIN, cand) <= radius) {
      return {
        kind: 'loop',
        outCoord,
        targetCoord: cand,
        targetEdge: oppositeEdge(e),
      };
    }
  }

  // Corner tip -> open void (no connector)
  return null;
};

/**
 * Enumerates all perimeter U-turn connector loops (18 for radius 3), ordered clockwise from North
 * and colored across 6 bold power colors (orange, gold, green, blue, orchid, rose — 3× each with
 * 120° 3-fold rotational symmetry). The 6 corner tips remain open voids.
 */
export const getPlaymatRimFeatures = (
  radius: number = INFINITE_PLAYMAT_RADIUS,
): {
  readonly loops: readonly PlaymatRimLoop[];
} => {
  const rawLoops: Array<Omit<PlaymatRimLoop, 'colorIndex'>> = [];
  const seenOut = new Set<CoordKey>();

  for (const coord of getCoordsWithinRadius(radius)) {
    if (hexDistance(ORIGIN, coord) !== radius) continue;
    for (const edge of ALL_EDGES) {
      const exit = getPlaymatRimExit(coord, edge, radius);
      if (!exit) continue;
      const outKey = coordKey(exit.outCoord);
      if (seenOut.has(outKey)) continue;
      seenOut.add(outKey);

      rawLoops.push({
        id: `loop-${outKey}`,
        outCoord: exit.outCoord,
        coordA: coord,
        edgeA: edge,
        coordB: exit.targetCoord,
        edgeB: exit.targetEdge,
      });
    }
  }

  const loops: PlaymatRimLoop[] = rawLoops
    .toSorted((a, b) => clockwiseAngleFromNorth(a.outCoord) - clockwiseAngleFromNorth(b.outCoord))
    .map((loop, idx) => ({
      ...loop,
      colorIndex: SIDE_LOOP_COLOR_CYCLE[idx % SIDE_LOOP_COLOR_CYCLE.length]!,
    }));

  return { loops };
};
