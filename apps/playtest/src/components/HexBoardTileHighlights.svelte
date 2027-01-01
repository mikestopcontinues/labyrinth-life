<script lang="ts">
  import { tilePosEqual, type Facing, type TilePos } from '@lablife/engine';
  import { svgButtonAttrs } from '@lablife/ui';
  import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
  import type { RouteFilament } from './boardCraftGeometry';
  import styles from './HexBoard.module.css';
  import { getTileWorldPos } from './hexBoardGeometry';
  import type { TileHighlight } from './stagedOverlayTypes';
  import { resolveSteppingStoneWorld } from './tileCorridorGeometry';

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
    }
    return kind satisfies never;
  };

  const filamentClass = (kind: TileHighlight['kind'], label?: string): string => {
    if (kind === 'branch') {
      return label === 'B'
        ? (styles.routeFilamentBranchB ?? '')
        : (styles.routeFilamentBranchA ?? '');
    }
    return styles.routeFilamentNext ?? '';
  };

  interface Props {
    readonly board: TableBoardViewState['board'];
    readonly cardsById: TableBoardViewState['cardsById'];
    readonly tileHighlights: readonly TileHighlight[];
    readonly routeFilaments?: readonly RouteFilament[];
    readonly activeColor?: string;
    readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
    readonly shouldIgnoreClick: () => boolean;
  }

  let {
    board,
    cardsById,
    tileHighlights,
    routeFilaments = [],
    activeColor = '#154d66',
    selectedExplorerStart,
    shouldIgnoreClick,
  }: Props = $props();

  const highlightItems = $derived.by(() =>
    tileHighlights.map((hl) => {
      const stone = resolveSteppingStoneWorld(board, cardsById, hl.pos);
      const fallbackPt = getTileWorldPos(board, hl.pos);
      const baseX = stone?.cx ?? fallbackPt.x;
      const baseY = stone?.cy ?? fallbackPt.y;
      const isOccupiedCue = hl.kind === 'dead-end' || hl.kind === 'void';
      const ang = ((stone?.angleDeg ?? fallbackPt.angleDeg) * Math.PI) / 180;
      const labelX = isOccupiedCue ? baseX + Math.cos(ang) * 16 : baseX;
      const labelY = isOccupiedCue ? baseY + Math.sin(ang) * 16 : baseY;
      const key = `${hl.pos.cardKey}:${String(hl.pos.worldEdge)}:${hl.pos.portal}:${hl.kind}`;
      return {
        key,
        hl,
        stone,
        fallbackPt,
        baseX,
        baseY,
        labelX,
        labelY,
        showBadge:
          Boolean(hl.label) &&
          (hl.kind === 'branch' || hl.kind === 'dead-end' || hl.kind === 'void'),
        attrs: svgButtonAttrs({
          label: `Tile ${hl.pos.cardKey} edge ${String(hl.pos.worldEdge)} ${hl.pos.portal}`,
          onActivate: () => hl.onSelect(),
          shouldIgnoreClick,
        }),
      };
    }),
  );

  function isSelectedTileStart(pos: TilePos): boolean {
    return selectedExplorerStart !== null && tilePosEqual(selectedExplorerStart.pos, pos);
  }
</script>

<g data-layer="tile-highlights" style:--active-seat-color={activeColor}>
  {#if routeFilaments.length > 0}
    <g pointer-events="none" data-layer="route-filaments">
      {#each
        routeFilaments as seg, idx (`${idx}-${seg.kind}-${seg.x2.toFixed(1)}-${seg.y2.toFixed(1)}`)
      }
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
          class={`${styles.routeFilament ?? ''} ${filamentClass(seg.kind, seg.label)}`}
        />
      {/each}
    </g>
  {/if}

  {#each highlightItems as item (item.key)}
    <g
      class={[
        styles.tileTarget,
        tileTargetKindClass(item.hl.kind, item.hl.label),
        { [styles.isSelected ?? '']: isSelectedTileStart(item.hl.pos) },
      ]}
      {...item.attrs}
    >
      {#if item.stone}
        <g
          transform={`translate(${item.stone.cardX.toFixed(2)} ${item.stone.cardY.toFixed(2)}) rotate(${String(item.stone.cardRotDeg)})`}
        >
          <path d={item.stone.path} class={styles.tileStonePath} />
        </g>
      {:else}
        <circle
          cx={item.fallbackPt.x}
          cy={item.fallbackPt.y}
          r={item.hl.kind === 'explorer-start' ? 8 : 10}
          class={styles.tileStonePath}
        />
      {/if}

      {#if item.hl.kind === 'explorer-start'}
        <circle
          cx={item.baseX.toFixed(2)}
          cy={item.baseY.toFixed(2)}
          r={isSelectedTileStart(item.hl.pos) ? '3.6' : '2.3'}
          class={styles.tileStartBead}
          pointer-events="none"
        />
      {/if}

      {#if item.hl.kind === 'next-step'}
        <g
          transform={`translate(${item.labelX.toFixed(2)} ${item.labelY.toFixed(2)}) rotate(45)`}
          pointer-events="none"
        >
          <rect x="-4.2" y="-4.2" width="8.4" height="8.4" rx="1.2" class={styles.tileStepBeacon} />
          <rect x="-1.7" y="-1.7" width="3.4" height="3.4" rx="0.5" class={styles.tileStepCore} />
        </g>
      {/if}

      {#if item.showBadge}
        <g
          transform={`translate(${item.labelX.toFixed(2)} ${item.labelY.toFixed(2)})`}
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
            {item.hl.label}
          </text>
        </g>
      {/if}
    </g>
  {/each}
</g>
