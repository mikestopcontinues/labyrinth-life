import type { CoordKey, Facing, TilePos } from '@lablife/engine';
import { STANDARD_CARD_LAYOUT } from '@lablife/contract';
import type {
  ActiveMoverDescriptor,
  TableBoardViewState,
} from '../controllers/tableSessionAdapter';
import type { TileHighlight } from './HexBoardTileHighlights';
import { resolveSteppingStoneWorld } from './tileCorridorGeometry';

/**
 * Exact flat-top circumradius where adjacent cards' outer black borders overlap
 * onto one shared `1×` centerline (`frontStrokeWidth = 5.833`) with watertight
 * 3-way corner junctions (zero double-black seams, zero empty corner triangles).
 */
export const SHARED_BORDER_GRID_R = STANDARD_CARD_LAYOUT.frontStrokeCenterRadius;
export const SHARED_HEX_BORDER_PATH = STANDARD_CARD_LAYOUT.frontBorderPath;
export const ROLE_HEX_PATH = STANDARD_CARD_LAYOUT.roleHexPath;

/** Heritage cobalt ink for the integrated Role-Hex Sanctuary crest & rim. */
export const SANCTUARY_COBALT = '#1e56a0';
export const SANCTUARY_COBALT_DEEP = '#163f78';

/** Canonical Solo entity pawn colors shared across adapters, highlights, and 2.5D rendering. */
export const SOLO_TOKEN_COLORS = {
  hunter: '#1f2328',
  rival: '#d98b1e',
  patron: '#7c3aed',
  partner: '#2d7dd2',
} as const;

/**
 * Tailored faceted shield crest matching the exact ±30° top roof slope of
 * `roleHexPath` (`top vertex ≈ (0, -40.02)`), nestled cleanly above even
 * 5-line role titles (`y ∈ [-38.7, -26.0]`, zero overhang or text overlap).
 */
export const SANCTUARY_CREST_OUTLINE =
  'M 0 -39.4 L 7.0 -35.36 L 6.3 -30.45 C 5.85 -27.7 3.0 -26.0 0 -24.95 C -3.0 -26.0 -5.85 -27.7 -6.3 -30.45 L -7.0 -35.36 Z';

export const SANCTUARY_SHIELD_GLYPH =
  'M 0 -36.8 L 3.55 -35.0 L 3.25 -31.55 C 3.0 -29.65 1.6 -28.55 0 -27.85 C -1.6 -28.55 -3.0 -29.65 -3.25 -31.55 L -3.55 -35.0 Z';

/** Sleek directional chevron pawn vertices pointing +X around optical centroid (0, 0). */
const PAWN_BASE_VERTS: readonly (readonly [number, number])[] = [
  [9.4, 0], // tip
  [-5.6, -6.5], // left wing
  [-2.5, 0], // rear notch
  [-5.6, 6.5], // right wing
];

/** Shape-matched directional chevron halos (zero circular rings around triangles). */
export const ACTIVE_CHEVRON_HALO_POINTS = '12.2,0 -7.2,-8.3 -3.3,0 -7.2,8.3';
export const SHIELDED_CHEVRON_HALO_POINTS = '11.6,0 -6.7,-7.7 -3.0,0 -6.7,7.7';

export interface PieceParallaxOffset {
  /** Horizontal top-face displacement in world units, clamped to [-2.6, 2.6]. */
  readonly px: number;
  /** Vertical top-face displacement in world units, clamped to [-3.8, 0.9]. */
  readonly py: number;
  /** Additional vertical lift when active. */
  readonly lift: number;
  /** Ground contact shadow offset relative to anchor footprint. */
  readonly shadowDx: number;
  readonly shadowDy: number;
  readonly shadowOpacity: number;
}

const clamp = (v: number, min: number, max: number): number => Math.max(min, Math.min(max, v));

/**
 * Pure-SVG pan-aware perspective parallax: taller pieces lean gently outward
 * from the viewport center (overhead camera nadir) with subtle molded-acrylic
 * height so physical depth reads cleanly without stretching or drifting off-cell.
 */
export const computePieceParallaxOffset = (
  screenX: number,
  screenY: number,
  vpW: number,
  vpH: number,
  isActive: boolean,
): PieceParallaxOffset => {
  const halfW = Math.max(1, vpW / 2);
  const halfH = Math.max(1, vpH / 2);
  const nx = clamp((screenX - halfW) / halfW, -1.2, 1.2);
  const ny = clamp((screenY - halfH) / halfH, -1.2, 1.2);
  const lift = isActive ? -0.85 : 0;
  const px = clamp(nx * 2.2, -2.6, 2.6);
  const py = clamp(ny * 1.9 - 1.45 + lift, -3.8, 0.9);
  const shadowDx = clamp(0.85 + px * 0.25, -0.9, 1.9);
  const shadowDy = clamp(1.3 - lift * 0.7 + Math.max(-0.35, py * 0.14), 0.9, 2.9);
  return {
    px,
    py,
    lift,
    shadowDx,
    shadowDy,
    shadowOpacity: isActive ? 0.34 : 0.24,
  };
};

export interface ExtrudedWallFacet {
  readonly d: string;
  readonly fill: string;
  readonly depth: number;
}

export interface ExtrudedPawnGeometry {
  readonly basePoints: string;
  readonly topPoints: string;
  readonly leftRidgePoints: string;
  readonly rightRidgePoints: string;
  readonly leftFaceFill: string;
  readonly rightFaceFill: string;
  readonly ridgeLineD: string;
  readonly walls: readonly ExtrudedWallFacet[];
  readonly edgeStroke: string;
  readonly ridgeHighlight: string;
}

const fmt = (n: number): string => n.toFixed(2);
const ptsStr = (pts: readonly (readonly [number, number])[]): string =>
  pts.map(([x, y]) => `${fmt(x)},${fmt(y)}`).join(' ');

// Normalized top-left studio key light direction for crisp physical facet shading
const KEY_LX = -0.62;
const KEY_LY = -0.785;

/**
 * Generates painter-sorted extruded 2.5D side walls and a 2-facet beveled top
 * face for a directional chevron pawn at `angleDeg` shifted by parallax `(px, py)`.
 */
export const buildExtrudedPawnGeometry = (
  color: string,
  angleDeg: number,
  px: number,
  py: number,
  scale = 1,
): ExtrudedPawnGeometry => {
  const rad = (angleDeg * Math.PI) / 180;
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);

  const base: readonly (readonly [number, number])[] = PAWN_BASE_VERTS.map(([x, y]) => {
    const sx = x * scale;
    const sy = y * scale;
    return [sx * cos - sy * sin, sx * sin + sy * cos] as const;
  });

  const top: readonly (readonly [number, number])[] = base.map(
    ([x, y]) => [x + px, y + py] as const,
  );

  // Split chevron along central spine (tip -> notch) for crisp two-tone beveled top
  const tipT = top[0]!;
  const leftT = top[1]!;
  const notchT = top[2]!;
  const rightT = top[3]!;

  const leftNormals = {
    x: leftT[0] - (tipT[0] + notchT[0]) / 2,
    y: leftT[1] - (tipT[1] + notchT[1]) / 2,
  };
  const lLen = Math.max(1e-4, Math.hypot(leftNormals.x, leftNormals.y));
  const leftDot = (leftNormals.x / lLen) * KEY_LX + (leftNormals.y / lLen) * KEY_LY;
  const litFill = `color-mix(in oklch, ${color} 80%, #ffffff)`;
  const midShadeFill = `color-mix(in oklch, ${color} 84%, #0e0e11)`;
  const leftFaceFill = leftDot >= 0 ? litFill : midShadeFill;
  const rightFaceFill = leftDot >= 0 ? midShadeFill : litFill;

  const walls: ExtrudedWallFacet[] = [];
  for (let i = 0; i < 4; i++) {
    const j = (i + 1) % 4;
    const b0 = base[i]!;
    const b1 = base[j]!;
    const t1 = top[j]!;
    const t0 = top[i]!;

    // Outward edge normal for CCW/CW polygon in screen coords (positive Y down)
    const ex = b1[0] - b0[0];
    const ey = b1[1] - b0[1];
    const eLen = Math.max(1e-4, Math.hypot(ex, ey));
    // Verify orientation matches outward direction away from notch/center
    const midX = (b0[0] + b1[0]) / 2;
    const midY = (b0[1] + b1[1]) / 2;
    let nx = ey / eLen;
    let ny = -ex / eLen;
    if (nx * midX + ny * midY < 0) {
      nx = -nx;
      ny = -ny;
    }

    const lightAlign = nx * KEY_LX + ny * KEY_LY;
    const fill =
      lightAlign > 0.25
        ? `color-mix(in oklch, ${color} 72%, #1a1b20)`
        : lightAlign > -0.25
          ? `color-mix(in oklch, ${color} 56%, #0e0e11)`
          : `color-mix(in oklch, ${color} 40%, #0e0e11)`;

    // Painter's depth: facets whose outward normal points opposite the parallax shift are behind
    const depth = nx * -px + ny * -py + midY * 0.05;
    walls.push({
      d: `M ${fmt(b0[0])} ${fmt(b0[1])} L ${fmt(b1[0])} ${fmt(b1[1])} L ${fmt(t1[0])} ${fmt(t1[1])} L ${fmt(t0[0])} ${fmt(t0[1])} Z`,
      fill,
      depth,
    });
  }
  walls.sort((a, b) => a.depth - b.depth);

  return {
    basePoints: ptsStr(base),
    topPoints: ptsStr(top),
    leftRidgePoints: ptsStr([tipT, leftT, notchT]),
    rightRidgePoints: ptsStr([tipT, notchT, rightT]),
    leftFaceFill,
    rightFaceFill,
    ridgeLineD: `M ${fmt(tipT[0])} ${fmt(tipT[1])} L ${fmt(notchT[0])} ${fmt(notchT[1])}`,
    walls,
    edgeStroke: `color-mix(in oklch, ${color} 46%, #0e0e11)`,
    ridgeHighlight: `color-mix(in oklch, ${color} 55%, #ffffff)`,
  };
};

export interface RouteFilament {
  readonly id: string;
  readonly x1: number;
  readonly y1: number;
  readonly x2: number;
  readonly y2: number;
  readonly kind: TileHighlight['kind'];
  readonly label?: string;
}

export interface ResolvedActiveMover {
  /** Player ID whose explorer is moving (never hidden; gets active chevron + lift), or null for solo NPC/partner tokens. */
  readonly playerId: number | null;
  /** Solo entity token ID (`partner-0`, `hunter-0`, `rival-0`, `patron-0`) when a solo entity is moving. */
  readonly entityId: string | null;
  /** Seat or token color driving rim lighting, route filaments, and previews. */
  readonly color: string;
  /** World-space stepping-stone origin for route filaments, if currently on the board. */
  readonly pos: TilePos | null;
  readonly facing: Facing | null;
}

/**
 * Single authoritative mover resolver shared across hide-set filtering, route
 * filament origins, active chevron halos/lifts, and highlight seat colors.
 * Handles MP Command moves (`phase.move.targetPlayerId`), setup seat phases,
 * and explicit solo entity movers (`partner`, `hunter`, `rival`, `patron`).
 */
export const resolveActiveMover = (
  state: Pick<TableBoardViewState, 'players' | 'activePlayerIndex' | 'phase' | 'activeMover'>,
  explicitMover?: ActiveMoverDescriptor | null,
): ResolvedActiveMover => {
  const override = explicitMover !== undefined ? explicitMover : state.activeMover;
  if (override) {
    return {
      playerId: override.playerId,
      entityId: override.entityId ?? null,
      color: override.color,
      pos: override.pos,
      facing: override.facing,
    };
  }
  const moverPlayerId =
    state.phase.kind === 'move' && 'move' in state.phase
      ? state.phase.move.targetPlayerId
      : 'playerIndex' in state.phase && typeof state.phase.playerIndex === 'number'
        ? state.phase.playerIndex
        : state.activePlayerIndex;
  const player =
    state.players.find((p) => p.id === moverPlayerId) ??
    state.players.find((p) => p.id === state.activePlayerIndex) ??
    state.players[0];
  return {
    playerId: player?.id ?? null,
    entityId: null,
    color: player?.color ?? '#154d66',
    pos: player?.explorer?.pos ?? null,
    facing: player?.explorer?.facing ?? null,
  };
};

export interface BoardInteractionHighlights {
  readonly activeMover: ResolvedActiveMover;
  readonly isPlacementMode: boolean;
  readonly isMovementMode: boolean;
  readonly eligibleCardKeys: ReadonlySet<CoordKey>;
  readonly hiddenExplorerIds: ReadonlySet<number>;
  readonly routeFilaments: readonly RouteFilament[];
}

/**
 * Classifies board-level lighting and hidden obstructing opponent pieces from
 * active `tileHighlights` so placement and movement stay pure and uncluttered.
 */
export const computeBoardInteractionHighlights = (
  state: Pick<
    TableBoardViewState,
    'board' | 'cardsById' | 'players' | 'activePlayerIndex' | 'phase' | 'activeMover'
  >,
  tileHighlights: readonly TileHighlight[],
  isChoiceWithCardPlacement = false,
  explicitMover?: ResolvedActiveMover,
): BoardInteractionHighlights => {
  const activeMover = explicitMover ?? resolveActiveMover(state);
  const isPlacementMode = tileHighlights.some((h) => h.kind === 'explorer-start');
  const isMovementMode =
    !isChoiceWithCardPlacement &&
    tileHighlights.some(
      (h) =>
        h.kind === 'next-step' || h.kind === 'branch' || h.kind === 'dead-end' || h.kind === 'void',
    );

  const eligibleCardKeys = new Set<CoordKey>();
  for (const h of tileHighlights) {
    eligibleCardKeys.add(h.pos.cardKey);
  }

  const hiddenExplorerIds = new Set<number>();
  if (isMovementMode) {
    for (const p of state.players) {
      if (!p.explorer || p.id === activeMover.playerId) continue;
      if (eligibleCardKeys.has(p.explorer.pos.cardKey)) {
        hiddenExplorerIds.add(p.id);
      }
    }
  }

  const routeFilaments: RouteFilament[] = [];
  if (isMovementMode && activeMover.pos && activeMover.facing) {
    const originStone = resolveSteppingStoneWorld(
      state.board,
      state.cardsById,
      activeMover.pos,
      activeMover.facing,
    );
    if (originStone) {
      for (const h of tileHighlights) {
        if (h.kind === 'explorer-start' || h.kind === 'stealth') continue;
        const destStone = resolveSteppingStoneWorld(state.board, state.cardsById, h.pos);
        if (!destStone) continue;
        routeFilaments.push({
          id: `${h.pos.cardKey}:${h.pos.worldEdge}:${h.pos.portal}`,
          x1: originStone.cx,
          y1: originStone.cy,
          x2: destStone.cx,
          y2: destStone.cy,
          kind: h.kind,
          label: h.label,
        });
      }
    }
  }

  return {
    activeMover,
    isPlacementMode,
    isMovementMode,
    eligibleCardKeys,
    hiddenExplorerIds,
    routeFilaments,
  };
};
