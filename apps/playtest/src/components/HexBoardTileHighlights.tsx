import { tilePosEqual, type Facing, type TilePos } from '@lablife/engine';
import { svgButtonProps } from '@lablife/ui';
import { For, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import type { RouteFilament } from './boardCraftGeometry';
import styles from './HexBoard.module.css';
import { getTileWorldPos } from './hexBoardGeometry';
import { resolveSteppingStoneWorld } from './tileCorridorGeometry';

export type TileHighlight = {
  readonly pos: TilePos;
  readonly kind: 'branch' | 'stealth' | 'explorer-start' | 'next-step' | 'dead-end' | 'void';
  readonly label?: string;
  readonly onSelect: () => void;
};

export interface HexBoardTileHighlightsProps {
  readonly board: TableBoardViewState['board'];
  readonly cardsById: TableBoardViewState['cardsById'];
  readonly tileHighlights: readonly TileHighlight[];
  readonly routeFilaments?: readonly RouteFilament[];
  readonly activeColor?: string;
  readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly shouldIgnoreClick: () => boolean;
}

const tileTargetKindClass = (kind: TileHighlight['kind'], label?: string): string => {
  switch (kind) {
    case 'stealth':
      return styles.targetStealth ?? '';
    case 'branch':
      return label === 'B' ? (styles.targetBranchB ?? '') : (styles.targetBranchA ?? '');
    case 'next-step':
      return styles.targetNextStep ?? '';
    case 'dead-end':
      return styles.targetDeadEnd ?? '';
    case 'void':
      return styles.targetVoid ?? '';
    case 'explorer-start':
      return styles.targetExplorerStart ?? '';
    default: {
      const exhaustive: never = kind;
      return String(exhaustive);
    }
  }
};

const filamentClass = (kind: TileHighlight['kind'], label?: string): string => {
  if (kind === 'branch') {
    return label === 'B'
      ? (styles.routeFilamentBranchB ?? '')
      : (styles.routeFilamentBranchA ?? '');
  }
  return styles.routeFilamentNext ?? '';
};

const showCentroidBadge = (hl: TileHighlight): boolean =>
  Boolean(hl.label) && (hl.kind === 'branch' || hl.kind === 'dead-end' || hl.kind === 'void');

export function HexBoardTileHighlights(props: HexBoardTileHighlightsProps) {
  return (
    <g
      data-layer="tile-highlights"
      style={{ '--active-seat-color': props.activeColor ?? '#154d66' }}
    >
      {/* Crisp directional corridor filaments connecting active piece to reachable stones */}
      <Show when={(props.routeFilaments?.length ?? 0) > 0}>
        <g pointer-events="none" data-layer="route-filaments">
          <For each={props.routeFilaments}>
            {(seg) => (
              <>
                <line
                  x1={seg.x1.toFixed(2)}
                  y1={seg.y1.toFixed(2)}
                  x2={seg.x2.toFixed(2)}
                  y2={seg.y2.toFixed(2)}
                  class={styles.routeFilamentHalo}
                />
                <line
                  x1={seg.x1.toFixed(2)}
                  y1={seg.y1.toFixed(2)}
                  x2={seg.x2.toFixed(2)}
                  y2={seg.y2.toFixed(2)}
                  class={`${styles.routeFilament} ${filamentClass(seg.kind, seg.label)}`}
                />
              </>
            )}
          </For>
        </g>
      </Show>

      <For each={props.tileHighlights}>
        {(hl) => {
          const stone = () => resolveSteppingStoneWorld(props.board, props.cardsById, hl.pos);
          const fallbackPt = () => getTileWorldPos(props.board, hl.pos);
          const isSelectedStart = () =>
            props.selectedExplorerStart !== null &&
            tilePosEqual(props.selectedExplorerStart.pos, hl.pos);

          const baseX = () => stone()?.cx ?? fallbackPt().x;
          const baseY = () => stone()?.cy ?? fallbackPt().y;
          const isOccupiedCue = () => hl.kind === 'dead-end' || hl.kind === 'void';
          const badgeOffset = () => {
            if (!isOccupiedCue()) return { dx: 0, dy: 0 };
            const ang = ((stone()?.angleDeg ?? fallbackPt().angleDeg) * Math.PI) / 180;
            return { dx: Math.cos(ang) * 16, dy: Math.sin(ang) * 16 };
          };
          const labelX = () => baseX() + badgeOffset().dx;
          const labelY = () => baseY() + badgeOffset().dy;

          return (
            <g
              class={`${styles.tileTarget} ${tileTargetKindClass(hl.kind, hl.label)}${isSelectedStart() ? ` ${styles.isSelected}` : ''}`}
              {...svgButtonProps({
                label: `Tile ${hl.pos.cardKey} edge ${hl.pos.worldEdge} ${hl.pos.portal}`,
                onActivate: () => hl.onSelect(),
                shouldIgnoreClick: props.shouldIgnoreClick,
              })}
            >
              <Show
                when={stone()}
                fallback={
                  <circle
                    cx={fallbackPt().x}
                    cy={fallbackPt().y}
                    r={hl.kind === 'explorer-start' ? 8 : 10}
                    class={styles.tileStonePath}
                  />
                }
              >
                {(st) => (
                  <g
                    transform={`translate(${st().cardX.toFixed(2)} ${st().cardY.toFixed(2)}) rotate(${st().cardRotDeg})`}
                  >
                    <path d={st().path} class={styles.tileStonePath} />
                  </g>
                )}
              </Show>

              <Show when={hl.kind === 'explorer-start'}>
                <circle
                  cx={baseX().toFixed(2)}
                  cy={baseY().toFixed(2)}
                  r={isSelectedStart() ? '3.6' : '2.3'}
                  class={styles.tileStartBead}
                  pointer-events="none"
                />
              </Show>

              <Show when={hl.kind === 'next-step'}>
                <g
                  transform={`translate(${labelX().toFixed(2)} ${labelY().toFixed(2)}) rotate(45)`}
                  pointer-events="none"
                >
                  <rect
                    x="-4.2"
                    y="-4.2"
                    width="8.4"
                    height="8.4"
                    rx="1.2"
                    class={styles.tileStepBeacon}
                  />
                  <rect
                    x="-1.7"
                    y="-1.7"
                    width="3.4"
                    height="3.4"
                    rx="0.5"
                    class={styles.tileStepCore}
                  />
                </g>
              </Show>

              <Show when={showCentroidBadge(hl)}>
                <g
                  transform={`translate(${labelX().toFixed(2)} ${labelY().toFixed(2)})`}
                  pointer-events="none"
                >
                  <circle r="8.2" class={styles.tileBadgePill} />
                  <text
                    x="0"
                    y="0.6"
                    text-anchor="middle"
                    dominant-baseline="middle"
                    class={styles.tileTargetText}
                  >
                    {hl.label}
                  </text>
                </g>
              </Show>
            </g>
          );
        }}
      </For>
    </g>
  );
}
