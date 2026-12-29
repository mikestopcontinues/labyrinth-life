import { STATIC_CARD_GEOMETRY } from '@lablife/contract';
import {
  hexToPixel,
  worldToLocalEdge,
  type EdgeIdx,
  type Facing,
  type Portal,
  type TilePos,
  type TileType,
} from '@lablife/engine';
import { CARD_OUTER_R } from '@lablife/ui';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';

export const HEX_GRID_R = CARD_OUTER_R;

/**
 * Optically centered directional dart polygon (tip right at +X).
 * Bounding length = 15.0px, width = 13.2px so it sits cleanly inside the
 * narrowest stepping stone (`fork outer`, width = 17.9px) with area centroid
 * within 0.3px of the rotation origin `(0, 0)`.
 */
export const EXPLORER_DART_POINTS = '9.2,0 -5.8,-6.6 -2.6,0 -5.8,6.6';
export const EXPLORER_PREVIEW_DART_POINTS = '10.0,0 -6.4,-7.0 -2.9,0 -6.4,7.0';

type NonWallTileType = Exclude<TileType, 'wall'>;

/**
 * Exact 1:1 bijection between `(TileType, Portal)` and the path emission order
 * in `crates/lablife-core/src/card_geometry.rs::build_sector_corridor_paths`.
 */
const STONE_PATH_INDEX: Readonly<Record<NonWallTileType, Partial<Record<Portal, number>>>> = {
  fork: { ccw: 0, outer: 1, cw: 2 },
  loop: { ccw: 0, cw: 1 },
  west: { outer: 0, ccw: 1 },
  east: { cw: 0, outer: 1 },
};

const parsePolygonPoints = (d: string): readonly (readonly [number, number])[] => {
  const tokens = d.match(/[MLAZ]|-?\d+(?:\.\d+)?/g) ?? [];
  const pts: (readonly [number, number])[] = [];
  let i = 0;
  while (i < tokens.length) {
    const tok = tokens[i++];
    if (tok === 'M' || tok === 'L') {
      const x = Number(tokens[i++]);
      const y = Number(tokens[i++]);
      if (Number.isFinite(x) && Number.isFinite(y)) pts.push([x, y]);
    } else if (tok === 'A') {
      // Skip rx, ry, x-axis-rotation, large-arc-flag, sweep-flag; read arc end point
      i += 5;
      const x = Number(tokens[i++]);
      const y = Number(tokens[i++]);
      if (Number.isFinite(x) && Number.isFinite(y)) pts.push([x, y]);
    }
  }
  return pts;
};

const computePolygonCentroid = (
  pts: readonly (readonly [number, number])[],
): readonly [number, number] => {
  if (pts.length === 0) return [0, 0];
  let signedArea2 = 0;
  let cx = 0;
  let cy = 0;
  for (let i = 0; i < pts.length; i++) {
    const [x0, y0] = pts[i]!;
    const [x1, y1] = pts[(i + 1) % pts.length]!;
    const cross = x0 * y1 - x1 * y0;
    signedArea2 += cross;
    cx += (x0 + x1) * cross;
    cy += (y0 + y1) * cross;
  }
  if (Math.abs(signedArea2) < 1e-6) {
    let sx = 0;
    let sy = 0;
    for (const [x, y] of pts) {
      sx += x;
      sy += y;
    }
    return [sx / pts.length, sy / pts.length];
  }
  return [cx / (3 * signedArea2), cy / (3 * signedArea2)];
};

type StoneLocalEntry = {
  readonly path: string;
  readonly localX: number;
  readonly localY: number;
};

const buildStoneLookup = (): ReadonlyMap<string, StoneLocalEntry> => {
  const map = new Map<string, StoneLocalEntry>();
  const table = STATIC_CARD_GEOMETRY.standardSectorCorridors;
  const tileTypes: readonly NonWallTileType[] = ['fork', 'loop', 'west', 'east'];
  for (const tileType of tileTypes) {
    const sectorPaths = table[tileType];
    if (!sectorPaths) continue;
    const portalMap = STONE_PATH_INDEX[tileType];
    for (let localEdge = 0; localEdge < 6; localEdge++) {
      const paths = sectorPaths[localEdge];
      if (!paths) continue;
      for (const portal of ['outer', 'ccw', 'cw'] as const) {
        const idx = portalMap[portal];
        if (idx === undefined) continue;
        const d = paths[idx];
        if (!d) continue;
        const [localX, localY] = computePolygonCentroid(parsePolygonPoints(d));
        map.set(`${tileType}:${localEdge}:${portal}`, { path: d, localX, localY });
      }
    }
  }
  return map;
};

const STONE_LOOKUP = buildStoneLookup();

const computePortalOutDeg = (worldEdge: EdgeIdx, portal: Portal): number => {
  const sectorDeg = -90 + worldEdge * 60;
  if (portal === 'ccw') return sectorDeg - 120;
  if (portal === 'cw') return sectorDeg + 120;
  return sectorDeg;
};

export const computePortalAngleDeg = (
  worldEdge: EdgeIdx,
  portal: Portal,
  facing: Facing,
): number => {
  const outDeg = computePortalOutDeg(worldEdge, portal);
  return facing === 'out' ? outDeg : (outDeg + 180) % 360;
};

export interface SteppingStoneWorldGeometry {
  readonly cardX: number;
  readonly cardY: number;
  readonly cardRotDeg: number;
  readonly path: string;
  readonly cx: number;
  readonly cy: number;
  readonly angleDeg: number;
}

/**
 * Resolves exact precomputed SVG path, world polygon area centroid, and portal
 * exit/entry direction for any placed card's stepping stone.
 */
export const resolveSteppingStoneWorld = (
  board: TableBoardViewState['board'],
  cardsById: TableBoardViewState['cardsById'],
  pos: TilePos,
  facing: Facing = 'out',
): SteppingStoneWorldGeometry | null => {
  const placed = board[pos.cardKey];
  if (!placed) return null;
  const card = cardsById[placed.cardId];
  if (!card) return null;
  const localEdge = worldToLocalEdge(pos.worldEdge, placed.rotation);
  const tileType = card.tiles[localEdge];
  if (!tileType || tileType === 'wall') return null;

  const entry = STONE_LOOKUP.get(`${tileType}:${localEdge}:${pos.portal}`);
  if (!entry) return null;

  const [cardX, cardY] = hexToPixel(placed.coord, HEX_GRID_R);
  const cardRotDeg = placed.rotation * 60;
  const rotRad = (cardRotDeg * Math.PI) / 180;
  const cos = Math.cos(rotRad);
  const sin = Math.sin(rotRad);
  const cx = cardX + entry.localX * cos - entry.localY * sin;
  const cy = cardY + entry.localX * sin + entry.localY * cos;

  return {
    cardX,
    cardY,
    cardRotDeg,
    path: entry.path,
    cx,
    cy,
    angleDeg: computePortalAngleDeg(pos.worldEdge, pos.portal, facing),
  };
};
