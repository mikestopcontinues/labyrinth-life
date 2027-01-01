<script lang="ts">
  import type { WireExplorerState } from '@lablife/contract';
  import { coordKey, hexToPixel, type CoordKey, type HexCoord } from '@lablife/engine';
  import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
  import { toEdgeIdx } from '../search';
  import { SHARED_HEX_BORDER_PATH, SOLO_TOKEN_COLORS } from './boardCraftGeometry';
  import ExplorerPiece25D from './ExplorerPiece25D.svelte';
  import type { SoloBoardEntities, SoloEntityToken, SoloSightlineBeam } from './soloEntityTypes';
  import { HEX_GRID_R, resolveSteppingStoneWorld } from './tileCorridorGeometry';

  const COORD_KEY_RE = /^(-?\d+),(-?\d+)$/;
  const toCoordKey = (raw: string): CoordKey | null => {
    const m = COORD_KEY_RE.exec(raw);
    if (!m) return null;
    return coordKey({ q: Number(m[1]), r: Number(m[2]) });
  };

  /** Heritage crimson ink for Shadow Hunt end-of-turn lethal skull crests & borders. */
  const DANGER_CRIMSON = '#991b1b';
  const DANGER_CRIMSON_DEEP = '#5c1010';

  /**
   * Faceted skull emblem nestled at the card's local bottom Role-Hex apex (`y ∈ [+24.45, +39.4]`),
   * rotated with `placed.rotation` (mirroring `SanctuaryCrest`) so it clears 3–5 line role text
   * on every card orientation while counter-rotating the skull glyph upright.
   */
  const DANGER_CREST_OUTLINE =
    'M 0 39.4 L 7.4 35.15 L 6.65 30.0 C 6.15 27.15 3.2 25.4 0 24.45 C -3.2 25.4 -6.15 27.15 -6.65 30.0 L -7.4 35.15 Z';

  interface BeamSegment {
    readonly x1: number;
    readonly y1: number;
    readonly x2: number;
    readonly y2: number;
    readonly ax: number;
    readonly ay: number;
    readonly angleDeg: number;
  }

  const buildBeamGeometry = (beam: SoloSightlineBeam) => {
    const [ox, oy] = hexToPixel(beam.origin, HEX_GRID_R);
    const baseAngleDeg = -90 + toEdgeIdx(beam.edge) * 60;
    const baseRad = (baseAngleDeg * Math.PI) / 180;
    const startX = ox + Math.cos(baseRad) * 24;
    const startY = oy + Math.sin(baseRad) * 24;

    if (beam.coords.length === 0) {
      const endX = ox + Math.cos(baseRad) * 64;
      const endY = oy + Math.sin(baseRad) * 64;
      return {
        hexes: [] as readonly {
          readonly key: CoordKey;
          readonly px: number;
          readonly py: number;
        }[],
        segments: [
          {
            x1: startX,
            y1: startY,
            x2: endX,
            y2: endY,
            ax: ox + Math.cos(baseRad) * 52,
            ay: oy + Math.sin(baseRad) * 52,
            angleDeg: baseAngleDeg,
          },
        ] as readonly BeamSegment[],
      };
    }

    const hexes = beam.coords.map((c) => {
      const [px, py] = hexToPixel(c, HEX_GRID_R);
      return { key: coordKey(c), px, py };
    });

    const segments: BeamSegment[] = [];
    let prevX = ox;
    let prevY = oy;
    for (let i = 0; i < hexes.length; i++) {
      const cur = hexes[i]!;
      const dx = cur.px - prevX;
      const dy = cur.py - prevY;
      const len = Math.max(1e-3, Math.hypot(dx, dy));
      const ux = dx / len;
      const uy = dy / len;
      const angleDeg = (Math.atan2(dy, dx) * 180) / Math.PI;
      const x1 = i === 0 ? ox + ux * 24 : prevX;
      const y1 = i === 0 ? oy + uy * 24 : prevY;
      const isLast = i === hexes.length - 1;
      const x2 = isLast ? cur.px + ux * 46 : cur.px;
      const y2 = isLast ? cur.py + uy * 46 : cur.py;
      segments.push({
        x1,
        y1,
        x2,
        y2,
        ax: (prevX + cur.px) / 2,
        ay: (prevY + cur.py) / 2,
        angleDeg,
      });
      prevX = cur.px;
      prevY = cur.py;
    }

    return { hexes, segments };
  };

  const resolveTokenPos = (
    b: TableBoardViewState['board'],
    cById: TableBoardViewState['cardsById'],
    exp: WireExplorerState,
  ) => {
    const key = toCoordKey(exp.pos.cardKey);
    if (key === null) return null;
    const st = resolveSteppingStoneWorld(
      b,
      cById,
      {
        cardKey: key,
        worldEdge: toEdgeIdx(exp.pos.worldEdge),
        portal: exp.pos.portal,
      },
      exp.facing,
    );
    return st ? { x: st.cx, y: st.cy, angleDeg: st.angleDeg } : null;
  };

  const isTokenStunned = (token: SoloEntityToken): boolean =>
    (token.kind === 'hunter' || token.kind === 'rival') && token.stunned;

  const sightlineEdgeForToken = (token: SoloEntityToken): number | null => {
    if (token.kind === 'hunter') return token.gazeEdge;
    if (token.kind === 'rival') return token.spotlightEdge;
    if (token.kind === 'patron') return token.sightlineEdge;
    return null;
  };

  interface Props {
    readonly board: TableBoardViewState['board'];
    readonly cardsById: TableBoardViewState['cardsById'];
    readonly entities: SoloBoardEntities | null | undefined;
    readonly activeEntityId?: string | null;
    readonly worldToScreen?: (wx: number, wy: number) => { readonly x: number; readonly y: number };
    readonly viewport?: { readonly w: number; readonly h: number };
  }

  let {
    board,
    cardsById,
    entities,
    activeEntityId,
    worldToScreen,
    viewport = { w: 1200, h: 800 },
  }: Props = $props();

  const dangerItems = $derived.by(() =>
    (entities?.dangerCoords ?? []).map((coord) => {
      const key = coordKey(coord);
      const [px, py] = hexToPixel(coord, HEX_GRID_R);
      const rotDeg = (board[key]?.rotation ?? 0) * 60;
      return { key, px, py, rotDeg };
    }),
  );

  const beamItems = $derived.by(() =>
    (entities?.beams ?? []).map((beam) => ({
      id: beam.id,
      color: beam.color,
      stunned: Boolean(beam.stunned),
      length: beam.coords.length,
      geom: buildBeamGeometry(beam),
    })),
  );

  const tokenItems = $derived.by(() =>
    (entities?.tokens ?? []).flatMap((token) => {
      const sightEdge = sightlineEdgeForToken(token);
      const isCenteredOnRoleHex =
        token.kind !== 'partner' && sightEdge !== null && !token.isCommandMoving;
      const pt = isCenteredOnRoleHex
        ? (() => {
            const [cx, cy] = hexToPixel(token.coord, HEX_GRID_R);
            return { x: cx, y: cy, angleDeg: -90 + toEdgeIdx(sightEdge) * 60 };
          })()
        : resolveTokenPos(board, cardsById, token.pos);
      if (!pt) return [];
      const scr = worldToScreen
        ? worldToScreen(pt.x, pt.y)
        : { x: viewport.w / 2, y: viewport.h / 2 };
      const isActive =
        activeEntityId !== undefined
          ? token.id === activeEntityId
          : token.kind === 'partner' && Boolean(token.active);
      return [
        {
          id: token.id,
          kind: token.kind,
          x: pt.x,
          y: pt.y,
          angleDeg: pt.angleDeg,
          color: SOLO_TOKEN_COLORS[token.kind],
          stunned: isTokenStunned(token),
          isActive,
          isCenteredOnRoleHex,
          scale: isCenteredOnRoleHex ? 1.24 : 1,
          screenX: scr.x,
          screenY: scr.y,
        },
      ];
    }),
  );
</script>

{#if entities}
  <g pointer-events="none" data-layer="solo-entities">
    {#if dangerItems.length > 0}
      <g data-layer="solo-danger-rims">
        {#each dangerItems as item (item.key)}
          <g transform={`translate(${item.px.toFixed(2)} ${item.py.toFixed(2)})`}>
            <path
              d={SHARED_HEX_BORDER_PATH}
              transform="scale(0.955)"
              fill={DANGER_CRIMSON}
              fill-opacity="0.06"
              stroke={DANGER_CRIMSON}
              stroke-width="2.2"
              stroke-opacity="0.62"
              stroke-linejoin="round"
            />
          </g>
        {/each}
      </g>
    {/if}

    {#each beamItems as beam (beam.id)}
      <g
        opacity={beam.stunned ? '0.35' : '0.78'}
        data-sightline-beam={beam.id}
        data-sightline-length={beam.length}
      >
        {#each beam.geom.hexes as hx (hx.key)}
          <path
            d={SHARED_HEX_BORDER_PATH}
            transform={`translate(${hx.px.toFixed(2)} ${hx.py.toFixed(2)}) scale(0.94)`}
            fill={beam.color}
            fill-opacity="0.065"
            stroke={beam.color}
            stroke-width="1.4"
            stroke-opacity="0.34"
            stroke-dasharray="5 4"
            stroke-linejoin="round"
          />
        {/each}

        {#each beam.geom.segments as seg, idx (`${beam.id}-${idx}`)}
          <line
            x1={seg.x1.toFixed(1)}
            y1={seg.y1.toFixed(1)}
            x2={seg.x2.toFixed(1)}
            y2={seg.y2.toFixed(1)}
            stroke="#ffffff"
            stroke-width="6.2"
            stroke-linecap="round"
          />
          <line
            x1={seg.x1.toFixed(1)}
            y1={seg.y1.toFixed(1)}
            x2={seg.x2.toFixed(1)}
            y2={seg.y2.toFixed(1)}
            stroke={beam.color}
            stroke-width="3"
            stroke-linecap="round"
            stroke-dasharray="7 5"
          />
          <g
            transform={`translate(${seg.ax.toFixed(1)} ${seg.ay.toFixed(1)}) rotate(${seg.angleDeg.toFixed(1)})`}
          >
            <polygon
              points="7.8,0 -5.4,-5.2 -2.4,0 -5.4,5.2"
              fill={beam.color}
              stroke="#0e0e11"
              stroke-width="0.75"
              stroke-linejoin="round"
            />
          </g>
        {/each}
      </g>
    {/each}

    {#if dangerItems.length > 0}
      <g data-layer="solo-danger-markers">
        {#each dangerItems as item (item.key)}
          <g
            transform={`translate(${item.px.toFixed(2)} ${item.py.toFixed(2)})`}
            data-danger-hex={item.key}
          >
            <g transform={item.rotDeg !== 0 ? `rotate(${String(item.rotDeg)})` : undefined}>
              <path
                d={DANGER_CREST_OUTLINE}
                transform="translate(0 0.85)"
                fill="oklch(0.11 0.005 180 / 22%)"
              />
              <path
                d={DANGER_CREST_OUTLINE}
                fill={DANGER_CRIMSON}
                stroke={DANGER_CRIMSON_DEEP}
                stroke-width="0.75"
                stroke-linejoin="round"
              />
              <!-- Upright skull glyph centered inside the rotated apex crest -->
              <g
                transform={
                  item.rotDeg !== 0
                    ? `translate(0 32.1) rotate(${String(-item.rotDeg)})`
                    : 'translate(0 32.1)'
                }
                aria-hidden="true"
              >
                <path
                  d="M 0 -4.2 C -2.55 -4.2 -4.25 -2.5 -4.25 -0.2 C -4.25 1.15 -3.5 2.15 -2.4 2.7 L -2.1 4.15 L -0.95 4.15 L -0.95 3.1 L -0.35 3.1 L -0.35 4.15 L 0.35 4.15 L 0.35 3.1 L 0.95 3.1 L 0.95 4.15 L 2.1 4.15 L 2.4 2.7 C 3.5 2.15 4.25 1.15 4.25 -0.2 C 4.25 -2.5 2.55 -4.2 0 -4.2 Z"
                  fill="#ffffff"
                />
                <circle cx="-1.6" cy="-0.45" r="1.05" fill={DANGER_CRIMSON_DEEP} />
                <circle cx="1.6" cy="-0.45" r="1.05" fill={DANGER_CRIMSON_DEEP} />
                <path d="M 0 0.75 L -0.55 1.75 L 0.55 1.75 Z" fill={DANGER_CRIMSON_DEEP} />
              </g>
            </g>
          </g>
        {/each}
      </g>
    {/if}

    {#each tokenItems as item (item.id)}
      <g
        data-solo-token={item.kind}
        data-solo-token-centered={item.isCenteredOnRoleHex ? 'true' : undefined}
        data-solo-token-active={item.isActive ? 'true' : undefined}
        data-solo-partner-active={item.kind === 'partner' && item.isActive ? 'true' : undefined}
        opacity={item.stunned ? '0.62' : '1'}
      >
        {#if item.isCenteredOnRoleHex}
          <circle
            cx={item.x.toFixed(2)}
            cy={item.y.toFixed(2)}
            r="16.5"
            fill="#ffffff"
            fill-opacity="0.86"
            stroke={item.color}
            stroke-width="1.35"
            stroke-opacity="0.45"
          />
        {/if}
        <ExplorerPiece25D
          x={item.x}
          y={item.y}
          angleDeg={item.angleDeg}
          color={item.color}
          isActive={item.isActive}
          scale={item.scale}
          screenX={item.screenX}
          screenY={item.screenY}
          vpW={viewport.w}
          vpH={viewport.h}
        />
      </g>
    {/each}
  </g>
{/if}
