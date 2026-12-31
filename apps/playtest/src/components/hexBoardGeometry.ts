import { THEME_CATALOG } from '@lablife/contract';
import {
  ALL_EDGES,
  coordKey,
  getCoordsWithinRadius,
  getTileVisualAnchor,
  hexToPixel,
  neighborCoord,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type HexCoord,
  type PlacedCard,
  type TilePos,
} from '@lablife/engine';
import { CARD_INNER_R } from '@lablife/contract';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import type { computeShieldVisuals } from '../shieldVisuals';
import { resolveActiveMover, type ResolvedActiveMover } from './boardCraftGeometry';
import {
  computePortalAngleDeg,
  HEX_GRID_R,
  resolveSteppingStoneWorld,
} from './tileCorridorGeometry';

export { HEX_GRID_R };

export const PLAYMAT_BOLD_COLORS: readonly string[] = THEME_CATALOG.powers
  .filter((p) => p.tone === 'bold')
  .map((p) => p.hex);

export const parseCoordKey = (key: CoordKey): HexCoord => {
  const [qStr, rStr] = key.split(',');
  return { q: Number(qStr), r: Number(rStr) };
};

const edgeMidpoint = (coord: HexCoord, edge: EdgeIdx): readonly [number, number] => {
  const [cx, cy] = hexToPixel(coord, HEX_GRID_R);
  const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
  const apothem = (HEX_GRID_R * Math.sqrt(3)) / 2;
  return [cx + Math.cos(angleRad) * apothem, cy + Math.sin(angleRad) * apothem];
};

const edgeOutNormal = (edge: EdgeIdx): readonly [number, number] => {
  const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
  return [Math.cos(angleRad), Math.sin(angleRad)];
};

export const computeRimLoopPath = (loop: {
  readonly coordA: HexCoord;
  readonly edgeA: EdgeIdx;
  readonly coordB: HexCoord;
  readonly edgeB: EdgeIdx;
}): string => {
  const [ax, ay] = edgeMidpoint(loop.coordA, loop.edgeA);
  const [bx, by] = edgeMidpoint(loop.coordB, loop.edgeB);
  const [nax, nay] = edgeOutNormal(loop.edgeA);
  const [nbx, nby] = edgeOutNormal(loop.edgeB);
  const tuck = 8;
  const sx = ax - nax * tuck;
  const sy = ay - nay * tuck;
  const ex = bx - nbx * tuck;
  const ey = by - nby * tuck;
  const r = HEX_GRID_R / 2;
  const cross = nax * (by - ay) - nay * (bx - ax);
  const sweep = cross > 0 ? 1 : 0;
  return `M ${sx.toFixed(2)} ${sy.toFixed(2)} L ${ax.toFixed(2)} ${ay.toFixed(2)} A ${r.toFixed(2)} ${r.toFixed(2)} 0 0 ${sweep} ${bx.toFixed(2)} ${by.toFixed(2)} L ${ex.toFixed(2)} ${ey.toFixed(2)}`;
};

export const computeBgGridKeys = (
  playmatRadius: number | null,
  placedCards: readonly PlacedCard[],
): CoordKey[] => {
  if (playmatRadius !== null) {
    return getCoordsWithinRadius(playmatRadius).map((c) => coordKey(c));
  }
  const keySet = new Set<CoordKey>();
  for (const c of getCoordsWithinRadius(1)) {
    keySet.add(coordKey(c));
  }
  for (const placed of placedCards) {
    keySet.add(coordKey(placed.coord));
    for (const edge of ALL_EDGES) {
      keySet.add(coordKey(neighborCoord(placed.coord, edge)));
    }
  }
  return Array.from(keySet);
};

export interface ExplorerGeometry {
  readonly x: number;
  readonly y: number;
  readonly angleDeg: number;
  readonly color: string;
  readonly isActive: boolean;
  readonly isShielded: boolean;
}

export const computeExplorerGeometryMap = (
  state: Pick<
    TableBoardViewState,
    'board' | 'cardsById' | 'players' | 'activePlayerIndex' | 'phase' | 'activeMover'
  >,
  shieldVisuals: ReturnType<typeof computeShieldVisuals>,
  explicitMover?: ResolvedActiveMover,
): ReadonlyMap<number, ExplorerGeometry> => {
  const mover = explicitMover ?? resolveActiveMover(state);
  const groups = new Map<string, number[]>();
  for (const p of state.players) {
    if (!p.explorer) continue;
    const k = `${p.explorer.pos.cardKey}:${p.explorer.pos.worldEdge}:${p.explorer.pos.portal}`;
    const list = groups.get(k) ?? [];
    list.push(p.id);
    groups.set(k, list);
  }

  const map = new Map<number, ExplorerGeometry>();
  const badges = shieldVisuals.playerBadges;
  for (const p of state.players) {
    if (!p.explorer) continue;
    const exp = p.explorer;
    const stone = resolveSteppingStoneWorld(state.board, state.cardsById, exp.pos, exp.facing);
    const placed = state.board[exp.pos.cardKey];
    const [cx, cy] = placed ? hexToPixel(placed.coord, HEX_GRID_R) : [0, 0];
    const fallbackAnchor = getTileVisualAnchor(
      exp.pos.worldEdge,
      exp.pos.portal,
      exp.facing,
      CARD_INNER_R,
    );
    const baseX = stone ? stone.cx : cx + fallbackAnchor.x;
    const baseY = stone ? stone.cy : cy + fallbackAnchor.y;
    const angleDeg = stone
      ? stone.angleDeg
      : computePortalAngleDeg(exp.pos.worldEdge, exp.pos.portal, exp.facing);
    const outAngleDeg = computePortalAngleDeg(exp.pos.worldEdge, exp.pos.portal, 'out');
    const k = `${exp.pos.cardKey}:${exp.pos.worldEdge}:${exp.pos.portal}`;
    const siblings = groups.get(k) ?? [p.id];
    const idx = siblings.indexOf(p.id);
    // Offset shared-stone siblings tightly so both directional pieces stay inside the lane
    const offset = siblings.length > 1 ? (idx - (siblings.length - 1) / 2) * 10 : 0;
    const perpRad = ((outAngleDeg + 90) * Math.PI) / 180;

    map.set(p.id, {
      x: baseX + Math.cos(perpRad) * offset,
      y: baseY + Math.sin(perpRad) * offset,
      angleDeg,
      color: p.color,
      isActive: p.id === mover.playerId,
      isShielded: Boolean(badges.get(p.id)?.isExplorerShielded),
    });
  }
  return map;
};

export const getTileWorldPos = (
  board: TableBoardViewState['board'],
  pos: TilePos,
  facing: Facing = 'out',
  cardsById?: TableBoardViewState['cardsById'],
): { readonly x: number; readonly y: number; readonly angleDeg: number } => {
  if (cardsById) {
    const stone = resolveSteppingStoneWorld(board, cardsById, pos, facing);
    if (stone) return { x: stone.cx, y: stone.cy, angleDeg: stone.angleDeg };
  }
  const placed = board[pos.cardKey];
  if (!placed) return { x: 0, y: 0, angleDeg: 0 };
  const [cx, cy] = hexToPixel(placed.coord, HEX_GRID_R);
  const a = getTileVisualAnchor(pos.worldEdge, pos.portal, facing, CARD_INNER_R);
  return { x: cx + a.x, y: cy + a.y, angleDeg: a.angleDeg };
};
