import type { WireExplorerState } from '@lablife/contract';
import { coordKey, hexToPixel, type CoordKey, type HexCoord } from '@lablife/engine';
import { For, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import { toEdgeIdx } from '../search';
import {
  EXPLORER_DART_POINTS,
  HEX_GRID_R,
  resolveSteppingStoneWorld,
} from './tileCorridorGeometry';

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
    x2: cx + Math.cos(rad) * 148,
    y2: cy + Math.sin(rad) * 148,
    ax: cx + Math.cos(rad) * 112,
    ay: cy + Math.sin(rad) * 112,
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

const isTokenStunned = (token: SoloEntityToken): boolean =>
  (token.kind === 'hunter' || token.kind === 'rival') && token.stunned;

export interface HexBoardSoloEntitiesProps {
  readonly board: TableBoardViewState['board'];
  readonly cardsById: TableBoardViewState['cardsById'];
  readonly entities: SoloBoardEntities | null | undefined;
}

export function HexBoardSoloEntities(props: HexBoardSoloEntitiesProps) {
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
                    stroke-width="6.5"
                    stroke-linecap="round"
                  />
                  <line
                    x1={ray().x1.toFixed(1)}
                    y1={ray().y1.toFixed(1)}
                    x2={ray().x2.toFixed(1)}
                    y2={ray().y2.toFixed(1)}
                    stroke={beam.color}
                    stroke-width="3.2"
                    stroke-linecap="round"
                    stroke-dasharray="7 5"
                  />
                  <g
                    transform={`translate(${ray().ax.toFixed(1)} ${ray().ay.toFixed(1)}) rotate(${ray().angleDeg})`}
                  >
                    <polygon
                      points="7.5,0 -5.5,-5.5 -2.5,0 -5.5,5.5"
                      fill={beam.color}
                      stroke="#ffffff"
                      stroke-width="1.6"
                      stroke-linejoin="round"
                    />
                  </g>
                </g>
              );
            }}
          </For>

          {/* Mode-specific pawns: Hunter, Rival/Auditor, Patron, or Twin Partner */}
          <For each={ents().tokens}>
            {(token) => {
              const pt = () => resolveTokenPos(props.board, props.cardsById, token.pos);
              return (
                <Show when={pt()}>
                  {(p) => (
                    <g
                      transform={`translate(${p().x.toFixed(2)} ${p().y.toFixed(2)})`}
                      data-solo-token={token.kind}
                    >
                      <Show when={token.kind === 'hunter'}>
                        <circle
                          r="12"
                          fill="oklch(0.18 0.04 20 / 28%)"
                          stroke="#7f1d1d"
                          stroke-width="2.2"
                          stroke-dasharray={isTokenStunned(token) ? '3 2' : undefined}
                        />
                        <g transform={`rotate(${p().angleDeg})`}>
                          <polygon
                            points={EXPLORER_DART_POINTS}
                            fill="#0e0e11"
                            stroke="#fca5a5"
                            stroke-width="1.9"
                            stroke-linejoin="round"
                          />
                        </g>
                      </Show>

                      <Show when={token.kind === 'rival'}>
                        <circle
                          r="12"
                          fill="oklch(0.75 0.14 75 / 26%)"
                          stroke="#b45309"
                          stroke-width="2.2"
                          stroke-dasharray={isTokenStunned(token) ? '3 2' : undefined}
                        />
                        <g transform={`rotate(${p().angleDeg})`}>
                          <polygon
                            points={EXPLORER_DART_POINTS}
                            fill="#d98b1e"
                            stroke="#ffffff"
                            stroke-width="1.9"
                            stroke-linejoin="round"
                          />
                        </g>
                      </Show>

                      <Show when={token.kind === 'patron'}>
                        <circle
                          r="12"
                          fill="oklch(0.6 0.16 300 / 24%)"
                          stroke="#6d28d9"
                          stroke-width="2"
                        />
                        <g transform={`rotate(${p().angleDeg})`}>
                          <polygon
                            points={EXPLORER_DART_POINTS}
                            fill="#8c4dd6"
                            stroke="#ffffff"
                            stroke-width="1.9"
                            stroke-linejoin="round"
                          />
                        </g>
                      </Show>

                      <Show when={token.kind === 'partner'}>
                        <Show when={token.kind === 'partner' && token.active}>
                          <circle
                            r="15.5"
                            fill="none"
                            stroke="#2d7dd2"
                            stroke-width="1.9"
                            stroke-dasharray="4 3"
                            data-solo-partner-active="true"
                          />
                        </Show>
                        <circle
                          r="11.2"
                          fill="oklch(1 0 0 / 50%)"
                          stroke="#2d7dd2"
                          stroke-width={token.kind === 'partner' && token.active ? '2.6' : '1.9'}
                        />
                        <g transform={`rotate(${p().angleDeg})`}>
                          <polygon
                            points={EXPLORER_DART_POINTS}
                            fill="#2d7dd2"
                            stroke="#ffffff"
                            stroke-width="1.9"
                            stroke-linejoin="round"
                          />
                        </g>
                      </Show>
                    </g>
                  )}
                </Show>
              );
            }}
          </For>
        </g>
      )}
    </Show>
  );
}
