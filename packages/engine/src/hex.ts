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

export type PlaymatTarget = {
  readonly coord: HexCoord;
  readonly edge: EdgeIdx;
};

export type PlaymatRimExit =
  | {
      readonly kind: 'loop';
      readonly outCoord: HexCoord;
      readonly targetCoord: HexCoord;
      readonly targetEdge: EdgeIdx;
    }
  | {
      readonly kind: 'nexus-warp';
      readonly outCoord: HexCoord;
      /** Two matching-color corners (+120° CW and -120° CCW around the equilateral triangle). */
      readonly targets: readonly [PlaymatTarget, PlaymatTarget];
      /** 0: coral triangle (N ↔ SE ↔ SW), 1: aqua triangle (NE ↔ S ↔ NW). */
      readonly nexusIndex: 0 | 1;
    };

export type PlaymatRimLoop = {
  readonly id: string;
  readonly outCoord: HexCoord;
  readonly coordA: HexCoord;
  readonly edgeA: EdgeIdx;
  readonly coordB: HexCoord;
  readonly edgeB: EdgeIdx;
  /** Index into the 8 canonical bold power colors (0..7), each used 3× across the 24 rim features. */
  readonly colorIndex: PlaymatColorIndex;
};

export type PlaymatAxisPortal = {
  readonly id: string;
  readonly coord: HexCoord;
  readonly edge: EdgeIdx;
  readonly outCoord: HexCoord;
  readonly targets: readonly [PlaymatTarget, PlaymatTarget];
  /** 0: coral triangle (colorIndex 0), 1: aqua triangle (colorIndex 4). */
  readonly nexusIndex: 0 | 1;
  /** Index into the 8 canonical bold power colors (0 = coral, 4 = aqua). */
  readonly colorIndex: PlaymatColorIndex;
};

const ORIGIN: HexCoord = { q: 0, r: 0 };

const cleanZero = (n: number): number => (n === 0 ? 0 : n);

/** Rotates an axial hex coordinate clockwise by +120° (2 × 60°) about the origin. */
const rotateCoordCw120 = (coord: HexCoord): HexCoord => {
  // Single +60° CW in flat-top axial (q, r, s=-q-r): (q, r, s) -> (-r, -s, -q) = (-r, q + r)
  // Two +60° CW (+120°): (q, r) -> (-(q + r), q)
  return { q: cleanZero(-(coord.q + coord.r)), r: cleanZero(coord.q) };
};

/** Rotates an axial hex coordinate counter-clockwise by -120° (+240° CW) about the origin. */
const rotateCoordCcw120 = (coord: HexCoord): HexCoord => {
  return { q: cleanZero(coord.r), r: cleanZero(-(coord.q + coord.r)) };
};

const clockwiseAngleFromNorth = (c: HexCoord): number => {
  const [x, y] = hexToPixel(c, 1);
  const raw = Math.atan2(y, x) + Math.PI / 2;
  return ((raw % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
};

const toPlaymatColorIndex = (idx: number): PlaymatColorIndex => {
  const m = ((idx % 8) + 8) % 8;
  switch (m) {
    case 0:
      return 0;
    case 1:
      return 1;
    case 2:
      return 2;
    case 3:
      return 3;
    case 4:
      return 4;
    case 5:
      return 5;
    case 6:
      return 6;
    default:
      return 7;
  }
};

/**
 * Resolves an outer edge exiting the boundary of an Infinite Play Mat of the given radius:
 * - Each of the 6*R side boundary hexes touches 2 mat hexes, forming a smooth perimeter U-turn loop.
 * - Each of the 6 corner-tip boundary hexes belongs to one of two 3-way triangular nexuses
 *   (coral: N ↔ SE ↔ SW, aqua: NE ↔ S ↔ NW), giving a 2-way warp choice (+120° CW or -120° CCW).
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

  const cwTarget: PlaymatTarget = {
    coord: rotateCoordCw120(coord),
    edge: toEdgeIdx(edge + 2),
  };
  const ccwTarget: PlaymatTarget = {
    coord: rotateCoordCcw120(coord),
    edge: toEdgeIdx(edge + 4),
  };
  const nexusIndex: 0 | 1 = edge % 2 === 0 ? 0 : 1;

  return {
    kind: 'nexus-warp',
    outCoord,
    targets: [ccwTarget, cwTarget],
    nexusIndex,
  };
};

/**
 * Enumerates all 24 rim features for a radius-3 Infinite Play Mat (18 perimeter U-turn loops
 * + 6 corner nexus portals), colored in a continuous 3-fold chromatic wheel across all 8
 * canonical bold power colors (each color appears exactly 3 times: 8 × 3 = 24).
 */
export const getPlaymatRimFeatures = (
  radius: number = INFINITE_PLAYMAT_RADIUS,
): {
  readonly loops: readonly PlaymatRimLoop[];
  readonly axisPortals: readonly PlaymatAxisPortal[];
} => {
  type RawFeature =
    | {
        readonly kind: 'loop';
        readonly id: string;
        readonly outCoord: HexCoord;
        readonly coordA: HexCoord;
        readonly edgeA: EdgeIdx;
        readonly coordB: HexCoord;
        readonly edgeB: EdgeIdx;
      }
    | {
        readonly kind: 'nexus';
        readonly id: string;
        readonly coord: HexCoord;
        readonly edge: EdgeIdx;
        readonly outCoord: HexCoord;
        readonly targets: readonly [PlaymatTarget, PlaymatTarget];
        readonly nexusIndex: 0 | 1;
      };

  const features: RawFeature[] = [];
  const seenOut = new Set<CoordKey>();

  for (const coord of getCoordsWithinRadius(radius)) {
    if (hexDistance(ORIGIN, coord) !== radius) continue;
    for (const edge of ALL_EDGES) {
      const exit = getPlaymatRimExit(coord, edge, radius);
      if (!exit) continue;
      const outKey = coordKey(exit.outCoord);
      if (seenOut.has(outKey)) continue;
      seenOut.add(outKey);

      if (exit.kind === 'nexus-warp') {
        features.push({
          kind: 'nexus',
          id: `axis-${outKey}`,
          coord,
          edge,
          outCoord: exit.outCoord,
          targets: exit.targets,
          nexusIndex: exit.nexusIndex,
        });
      } else {
        features.push({
          kind: 'loop',
          id: `loop-${outKey}`,
          outCoord: exit.outCoord,
          coordA: coord,
          edgeA: edge,
          coordB: exit.targetCoord,
          edgeB: exit.targetEdge,
        });
      }
    }
  }

  // Order all 24 rim features clockwise starting at North (-90° = -π/2) so:
  // - corners sit at indices 0, 4, 8, 12, 16, 20 -> colorIndex 0 (coral × 3) & 4 (aqua × 3)
  // - side loops sit at indices 1..3, 5..7, ... -> orange/gold/green (×3) & blue/orchid/rose (×3)
  const ordered = features.toSorted(
    (a, b) => clockwiseAngleFromNorth(a.outCoord) - clockwiseAngleFromNorth(b.outCoord),
  );

  const loops: PlaymatRimLoop[] = [];
  const axisPortals: PlaymatAxisPortal[] = [];

  for (const [idx, feat] of ordered.entries()) {
    const colorIndex = toPlaymatColorIndex(idx);
    if (feat.kind === 'nexus') {
      axisPortals.push({
        id: feat.id,
        coord: feat.coord,
        edge: feat.edge,
        outCoord: feat.outCoord,
        targets: feat.targets,
        nexusIndex: feat.nexusIndex,
        colorIndex,
      });
    } else {
      loops.push({
        id: feat.id,
        outCoord: feat.outCoord,
        coordA: feat.coordA,
        edgeA: feat.edgeA,
        coordB: feat.coordB,
        edgeB: feat.edgeB,
        colorIndex,
      });
    }
  }

  return { loops, axisPortals };
};
