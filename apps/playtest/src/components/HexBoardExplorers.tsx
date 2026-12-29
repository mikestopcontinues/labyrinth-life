import type { Facing, TilePos } from '@lablife/engine';
import { For, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import type { ExplorerGeometry } from './hexBoardGeometry';
import {
  EXPLORER_DART_POINTS,
  EXPLORER_PREVIEW_DART_POINTS,
  resolveSteppingStoneWorld,
} from './tileCorridorGeometry';

export interface HexBoardExplorersProps {
  readonly board: TableBoardViewState['board'];
  readonly cardsById: TableBoardViewState['cardsById'];
  readonly orderedExplorerIds: readonly number[];
  readonly explorerGeometryById: ReadonlyMap<number, ExplorerGeometry>;
  readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly previewColor: string;
}

export function HexBoardExplorers(props: HexBoardExplorersProps) {
  return (
    <>
      {/* Preview arrow for explorer starting placement / STEALTH arrival */}
      <Show when={props.selectedExplorerStart}>
        {(sel) => {
          const pt = () => {
            const st = resolveSteppingStoneWorld(
              props.board,
              props.cardsById,
              sel().pos,
              sel().facing,
            );
            if (st) return { x: st.cx, y: st.cy, angleDeg: st.angleDeg };
            return { x: 0, y: 0, angleDeg: 0 };
          };
          return (
            <g
              transform={`translate(${pt().x.toFixed(2)} ${pt().y.toFixed(2)})`}
              pointer-events="none"
              data-layer="explorer-preview"
            >
              <circle
                r="11.5"
                fill="oklch(1 0 0 / 52%)"
                stroke={props.previewColor}
                stroke-width="1.8"
              />
              <g transform={`rotate(${pt().angleDeg})`}>
                <polygon
                  points={EXPLORER_PREVIEW_DART_POINTS}
                  transform="translate(0 1.2)"
                  fill="oklch(0.11 0.005 180 / 28%)"
                />
                <polygon
                  points={EXPLORER_PREVIEW_DART_POINTS}
                  fill={props.previewColor}
                  stroke="#ffffff"
                  stroke-width="2.1"
                  stroke-linejoin="round"
                  opacity="0.96"
                />
              </g>
            </g>
          );
        }}
      </Show>

      {/* Directional SVG Explorer tokens centered on true stepping-stone centroids */}
      <g pointer-events="none" data-layer="explorers">
        <For each={props.orderedExplorerIds}>
          {(playerId) => {
            const geom = () => props.explorerGeometryById.get(playerId);
            return (
              <Show when={geom()}>
                {(g) => (
                  <g transform={`translate(${g().x.toFixed(2)} ${g().y.toFixed(2)})`}>
                    <Show when={g().isShielded}>
                      <circle
                        r="13.8"
                        fill="none"
                        stroke="#ffffff"
                        stroke-width="3.2"
                        opacity="0.92"
                      />
                      <circle
                        r="13.8"
                        fill="none"
                        stroke={g().color}
                        stroke-width="2.1"
                        stroke-dasharray="4 3"
                        data-explorer-shield={playerId}
                      />
                    </Show>
                    <Show when={g().isActive}>
                      <circle
                        r="10.8"
                        fill="oklch(1 0 0 / 45%)"
                        stroke={g().color}
                        stroke-width="1.8"
                        opacity="0.82"
                      />
                    </Show>
                    <g transform={`rotate(${g().angleDeg})`}>
                      <polygon
                        points={EXPLORER_DART_POINTS}
                        transform="translate(0 1.2)"
                        fill="oklch(0.11 0.005 180 / 28%)"
                      />
                      <polygon
                        points={EXPLORER_DART_POINTS}
                        fill={g().color}
                        stroke="#ffffff"
                        stroke-width="2"
                        stroke-linejoin="round"
                      />
                    </g>
                  </g>
                )}
              </Show>
            );
          }}
        </For>
      </g>
    </>
  );
}
