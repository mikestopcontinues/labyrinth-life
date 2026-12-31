<script lang="ts">
  import type { WireExplorerState } from '@lablife/contract';
  import { coordKey, hexToPixel, type CoordKey, type HexCoord } from '@lablife/engine';
  import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
  import { toEdgeIdx } from '../search';
  import { SOLO_TOKEN_COLORS } from './boardCraftGeometry';
  import ExplorerPiece25D from './ExplorerPiece25D.svelte';
  import type { SoloBoardEntities, SoloEntityToken } from './soloEntityTypes';
  import { HEX_GRID_R, resolveSteppingStoneWorld } from './tileCorridorGeometry';

  const COORD_KEY_RE = /^(-?\d+),(-?\d+)$/;
  const toCoordKey = (raw: string): CoordKey | null => {
    const m = COORD_KEY_RE.exec(raw);
    if (!m) return null;
    return coordKey({ q: Number(m[1]), r: Number(m[2]) });
  };

  const edgeRay = (coord: HexCoord, edge: number) => {
    const [cx, cy] = hexToPixel(coord, HEX_GRID_R);
    const rad = ((-90 + toEdgeIdx(edge) * 60) * Math.PI) / 180;
    return {
      x1: cx + Math.cos(rad) * 44,
      y1: cy + Math.sin(rad) * 44,
      x2: cx + Math.cos(rad) * 144,
      y2: cy + Math.sin(rad) * 144,
      ax: cx + Math.cos(rad) * 108,
      ay: cy + Math.sin(rad) * 108,
      angleDeg: -90 + toEdgeIdx(edge) * 60,
    };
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

  const beamItems = $derived.by(() =>
    (entities?.beams ?? []).map((beam) => ({
      id: beam.id,
      color: beam.color,
      ray: edgeRay(beam.coord, beam.edge),
    })),
  );

  const tokenItems = $derived.by(() =>
    (entities?.tokens ?? []).flatMap((token) => {
      const pt = resolveTokenPos(board, cardsById, token.pos);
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
          screenX: scr.x,
          screenY: scr.y,
        },
      ];
    }),
  );
</script>

{#if entities}
  <g pointer-events="none" data-layer="solo-entities">
    {#each beamItems as beam (beam.id)}
      <g opacity="0.72">
        <line
          x1={beam.ray.x1.toFixed(1)}
          y1={beam.ray.y1.toFixed(1)}
          x2={beam.ray.x2.toFixed(1)}
          y2={beam.ray.y2.toFixed(1)}
          stroke="#ffffff"
          stroke-width="6"
          stroke-linecap="round"
        />
        <line
          x1={beam.ray.x1.toFixed(1)}
          y1={beam.ray.y1.toFixed(1)}
          x2={beam.ray.x2.toFixed(1)}
          y2={beam.ray.y2.toFixed(1)}
          stroke={beam.color}
          stroke-width="2.8"
          stroke-linecap="round"
          stroke-dasharray="7 5"
        />
        <g
          transform={`translate(${beam.ray.ax.toFixed(1)} ${beam.ray.ay.toFixed(1)}) rotate(${String(beam.ray.angleDeg)})`}
        >
          <polygon
            points="7.2,0 -5.2,-5.0 -2.3,0 -5.2,5.0"
            fill={beam.color}
            stroke="#0e0e11"
            stroke-width="0.75"
            stroke-linejoin="round"
          />
        </g>
      </g>
    {/each}

    {#each tokenItems as item (item.id)}
      <g
        data-solo-token={item.kind}
        data-solo-token-active={item.isActive ? 'true' : undefined}
        data-solo-partner-active={item.kind === 'partner' && item.isActive ? 'true' : undefined}
        opacity={item.stunned ? '0.62' : '1'}
      >
        <ExplorerPiece25D
          x={item.x}
          y={item.y}
          angleDeg={item.angleDeg}
          color={item.color}
          isActive={item.isActive}
          screenX={item.screenX}
          screenY={item.screenY}
          vpW={viewport.w}
          vpH={viewport.h}
        />
      </g>
    {/each}
  </g>
{/if}
