import type { Facing, TilePos } from '@lablife/engine';
import { For, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import { ExplorerPiece25D } from './ExplorerPiece25D';
import type { ExplorerGeometry } from './hexBoardGeometry';
import { resolveSteppingStoneWorld } from './tileCorridorGeometry';

export interface HexBoardExplorersProps {
  readonly board: TableBoardViewState['board'];
  readonly cardsById: TableBoardViewState['cardsById'];
  readonly orderedExplorerIds: readonly number[];
  readonly explorerGeometryById: ReadonlyMap<number, ExplorerGeometry>;
  readonly hiddenExplorerIds: ReadonlySet<number>;
  readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly previewColor: string;
  readonly worldToScreen: (wx: number, wy: number) => { readonly x: number; readonly y: number };
  readonly viewport: { readonly w: number; readonly h: number };
}

export function HexBoardExplorers(props: HexBoardExplorersProps) {
  return (
    <>
      {/* Sculpted 2.5D preview pawn for starting placement / STEALTH arrival */}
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
          const scr = () => props.worldToScreen(pt().x, pt().y);
          return (
            <g pointer-events="none" data-layer="explorer-preview">
              <ExplorerPiece25D
                x={pt().x}
                y={pt().y}
                angleDeg={pt().angleDeg}
                color={props.previewColor}
                isActive={true}
                isPreview={true}
                scale={1.06}
                screenX={scr().x}
                screenY={scr().y}
                vpW={props.viewport.w}
                vpH={props.viewport.h}
              />
            </g>
          );
        }}
      </Show>

      {/* Sculpted 2.5D Explorer pawns with pan-aware perspective parallax */}
      <g pointer-events="none" data-layer="explorers">
        <For each={props.orderedExplorerIds}>
          {(playerId) => {
            const geom = () => props.explorerGeometryById.get(playerId);
            return (
              <Show when={geom()}>
                {(g) => {
                  const scr = () => props.worldToScreen(g().x, g().y);
                  return (
                    <ExplorerPiece25D
                      x={g().x}
                      y={g().y}
                      angleDeg={g().angleDeg}
                      color={g().color}
                      isActive={g().isActive}
                      isShielded={g().isShielded}
                      hidden={props.hiddenExplorerIds.has(playerId)}
                      shieldDataPlayerId={g().isShielded ? playerId : undefined}
                      screenX={scr().x}
                      screenY={scr().y}
                      vpW={props.viewport.w}
                      vpH={props.viewport.h}
                    />
                  );
                }}
              </Show>
            );
          }}
        </For>
      </g>
    </>
  );
}
