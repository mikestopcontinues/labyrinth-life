import type { WireExplorerState } from '@lablife/contract';
import { coordKey, hexToPixel, type CoordKey, type HexCoord } from '@lablife/engine';
import { For, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import { toEdgeIdx } from '../search';
import { SOLO_TOKEN_COLORS } from './boardCraftGeometry';
import { ExplorerPiece25D } from './ExplorerPiece25D';
import { HEX_GRID_R, resolveSteppingStoneWorld } from './tileCorridorGeometry';

export type SoloEntityToken =
  | {
      readonly kind: 'hunter';
      readonly id: string;
      readonly pos: WireExplorerState;
      readonly gazeEdge: number;
      readonly stunned: boolean;
    }
  | {
      readonly kind: 'rival';
      readonly id: string;
      readonly pos: WireExplorerState;
      readonly spotlightEdge: number;
      readonly stunned: boolean;
    }
  | {
      readonly kind: 'patron';
      readonly id: string;
      readonly pos: WireExplorerState;
      readonly sightlineEdge: number;
    }
  | {
      readonly kind: 'partner';
      readonly id: string;
      readonly pos: WireExplorerState;
      readonly label: string;
      readonly active?: boolean;
    };

export type SoloSightlineBeam = {
  readonly id: string;
  readonly coord: HexCoord;
  readonly edge: number;
  readonly color: string;
};

export type SoloBoardEntities = {
  readonly tokens: readonly SoloEntityToken[];
  readonly beams: readonly SoloSightlineBeam[];
};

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
  board: TableBoardViewState['board'],
  cardsById: TableBoardViewState['cardsById'],
  exp: WireExplorerState,
) => {
  const key = toCoordKey(exp.pos.cardKey);
  if (key === null) return null;
  const st = resolveSteppingStoneWorld(
    board,
    cardsById,
    {
      cardKey: key,
      worldEdge: toEdgeIdx(exp.pos.worldEdge),
      portal: exp.pos.portal,
    },
    exp.facing,
  );
  return st ? { x: st.cx, y: st.cy, angleDeg: st.angleDeg } : null;
};

const tokenColor = (token: SoloEntityToken): string => SOLO_TOKEN_COLORS[token.kind];

const isTokenStunned = (token: SoloEntityToken): boolean =>
  (token.kind === 'hunter' || token.kind === 'rival') && token.stunned;

export interface HexBoardSoloEntitiesProps {
  readonly board: TableBoardViewState['board'];
  readonly cardsById: TableBoardViewState['cardsById'];
  readonly entities: SoloBoardEntities | null | undefined;
  readonly activeEntityId?: string | null;
  readonly worldToScreen?: (wx: number, wy: number) => { readonly x: number; readonly y: number };
  readonly viewport?: { readonly w: number; readonly h: number };
}

export function HexBoardSoloEntities(props: HexBoardSoloEntitiesProps) {
  const vp = () => props.viewport ?? { w: 1200, h: 800 };
  const toScreen = (x: number, y: number) =>
    props.worldToScreen ? props.worldToScreen(x, y) : { x: vp().w / 2, y: vp().h / 2 };

  return (
    <Show when={props.entities}>
      {(ents) => (
        <g pointer-events="none" data-layer="solo-entities">
          {/* Gaze / Spotlight / Patron sightline rays */}
          <For each={ents().beams}>
            {(beam) => {
              const ray = () => edgeRay(beam.coord, beam.edge);
              return (
                <g opacity="0.72">
                  <line
                    x1={ray().x1.toFixed(1)}
                    y1={ray().y1.toFixed(1)}
                    x2={ray().x2.toFixed(1)}
                    y2={ray().y2.toFixed(1)}
                    stroke="#ffffff"
                    stroke-width="6"
                    stroke-linecap="round"
                  />
                  <line
                    x1={ray().x1.toFixed(1)}
                    y1={ray().y1.toFixed(1)}
                    x2={ray().x2.toFixed(1)}
                    y2={ray().y2.toFixed(1)}
                    stroke={beam.color}
                    stroke-width="2.8"
                    stroke-linecap="round"
                    stroke-dasharray="7 5"
                  />
                  <g
                    transform={`translate(${ray().ax.toFixed(1)} ${ray().ay.toFixed(1)}) rotate(${ray().angleDeg})`}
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
              );
            }}
          </For>

          {/* Sculpted 2.5D mode-specific pawns: Hunter, Rival/Auditor, Patron, or Twin Partner */}
          <For each={ents().tokens}>
            {(token) => {
              const pt = () => resolveTokenPos(props.board, props.cardsById, token.pos);
              return (
                <Show when={pt()}>
                  {(p) => {
                    const scr = () => toScreen(p().x, p().y);
                    const isActiveToken = () =>
                      props.activeEntityId !== undefined
                        ? token.id === props.activeEntityId
                        : token.kind === 'partner' && Boolean(token.active);
                    return (
                      <g
                        data-solo-token={token.kind}
                        data-solo-token-active={isActiveToken() ? 'true' : undefined}
                        data-solo-partner-active={
                          token.kind === 'partner' && isActiveToken() ? 'true' : undefined
                        }
                        opacity={isTokenStunned(token) ? '0.62' : '1'}
                      >
                        <ExplorerPiece25D
                          x={p().x}
                          y={p().y}
                          angleDeg={p().angleDeg}
                          color={tokenColor(token)}
                          isActive={isActiveToken()}
                          screenX={scr().x}
                          screenY={scr().y}
                          vpW={vp().w}
                          vpH={vp().h}
                        />
                      </g>
                    );
                  }}
                </Show>
              );
            }}
          </For>
        </g>
      )}
    </Show>
  );
}
