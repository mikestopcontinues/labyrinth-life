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

export type PlaymatRimExit =
  | {
      readonly kind: 'loop';
      readonly outCoord: HexCoord;
      readonly targetCoord: HexCoord;
      readonly targetEdge: EdgeIdx;
    }
  | {
      readonly kind: 'dead-end';
      readonly outCoord: HexCoord;
    };

export type PlaymatRimLoop = {
  readonly id: string;
  readonly outCoord: HexCoord;
  readonly coordA: HexCoord;
  readonly edgeA: EdgeIdx;
  readonly coordB: HexCoord;
  readonly edgeB: EdgeIdx;
  readonly colorIndex: 0 | 1 | 2;
};

export type PlaymatCornerCap = {
  readonly id: string;
  readonly coord: HexCoord;
  readonly edge: EdgeIdx;
  readonly outCoord: HexCoord;
};

const ORIGIN: HexCoord = { q: 0, r: 0 };

/**
 * Resolves an outer edge exiting the boundary of an Infinite Play Mat of the given radius:
 * - Each of the 6*R side boundary hexes touches 2 mat hexes, forming a U-turn perimeter connector loop.
 * - Each of the 6 corner-tip boundary hexes touches only 1 mat hex, forming a blue dead-end cap.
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

  return { kind: 'dead-end', outCoord };
};

/**
 * Enumerates all perimeter U-turn connector loops (18 for radius 3) and corner dead-end caps (6)
 * for rendering and inspecting an Infinite Play Mat.
 */
export const getPlaymatRimFeatures = (
  radius: number = INFINITE_PLAYMAT_RADIUS,
): {
  readonly loops: readonly PlaymatRimLoop[];
  readonly cornerCaps: readonly PlaymatCornerCap[];
} => {
  const loops: PlaymatRimLoop[] = [];
  const cornerCaps: PlaymatCornerCap[] = [];
  const seenOut = new Set<CoordKey>();

  for (const coord of getCoordsWithinRadius(radius)) {
    if (hexDistance(ORIGIN, coord) !== radius) continue;
    for (const edge of ALL_EDGES) {
      const exit = getPlaymatRimExit(coord, edge, radius);
      if (!exit) continue;
      const outKey = coordKey(exit.outCoord);
      if (seenOut.has(outKey)) continue;
      seenOut.add(outKey);

      if (exit.kind === 'dead-end') {
        cornerCaps.push({
          id: `cap-${outKey}`,
          coord,
          edge,
          outCoord: exit.outCoord,
        });
      } else {
        const mod = Math.abs(exit.outCoord.q - exit.outCoord.r) % 3;
        const colorIndex: 0 | 1 | 2 = mod === 0 ? 0 : mod === 1 ? 1 : 2;
        loops.push({
          id: `loop-${outKey}`,
          outCoord: exit.outCoord,
          coordA: coord,
          edgeA: edge,
          coordB: exit.targetCoord,
          edgeB: exit.targetEdge,
          colorIndex,
        });
      }
    }
  }

  return { loops, cornerCaps };
};
