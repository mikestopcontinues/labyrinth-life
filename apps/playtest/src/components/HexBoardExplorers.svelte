<script lang="ts">
  import type { Facing, TilePos } from '@lablife/engine';
  import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
  import ExplorerPiece25D from './ExplorerPiece25D.svelte';
  import type { ExplorerGeometry } from './hexBoardGeometry';
  import { resolveSteppingStoneWorld } from './tileCorridorGeometry';

  interface Props {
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

  let {
    board,
    cardsById,
    orderedExplorerIds,
    explorerGeometryById,
    hiddenExplorerIds,
    selectedExplorerStart,
    previewColor,
    worldToScreen,
    viewport,
  }: Props = $props();

  const previewPawn = $derived.by(() => {
    if (!selectedExplorerStart) return null;
    const st = resolveSteppingStoneWorld(
      board,
      cardsById,
      selectedExplorerStart.pos,
      selectedExplorerStart.facing,
    );
    const x = st?.cx ?? 0;
    const y = st?.cy ?? 0;
    const angleDeg = st?.angleDeg ?? 0;
    const scr = worldToScreen(x, y);
    return { x, y, angleDeg, screenX: scr.x, screenY: scr.y };
  });

  const explorerItems = $derived.by(() =>
    orderedExplorerIds.flatMap((playerId) => {
      const g = explorerGeometryById.get(playerId);
      if (!g) return [];
      const scr = worldToScreen(g.x, g.y);
      return [
        {
          playerId,
          x: g.x,
          y: g.y,
          angleDeg: g.angleDeg,
          color: g.color,
          isActive: g.isActive,
          isShielded: g.isShielded,
          hidden: hiddenExplorerIds.has(playerId),
          screenX: scr.x,
          screenY: scr.y,
        },
      ];
    }),
  );
</script>

{#if previewPawn}
  <g pointer-events="none" data-layer="explorer-preview">
    <ExplorerPiece25D
      x={previewPawn.x}
      y={previewPawn.y}
      angleDeg={previewPawn.angleDeg}
      color={previewColor}
      isActive={true}
      isPreview={true}
      scale={1.06}
      screenX={previewPawn.screenX}
      screenY={previewPawn.screenY}
      vpW={viewport.w}
      vpH={viewport.h}
    />
  </g>
{/if}

<g pointer-events="none" data-layer="explorers">
  {#each explorerItems as item (item.playerId)}
    <ExplorerPiece25D
      x={item.x}
      y={item.y}
      angleDeg={item.angleDeg}
      color={item.color}
      isActive={item.isActive}
      isShielded={item.isShielded}
      hidden={item.hidden}
      shieldDataPlayerId={item.isShielded ? item.playerId : undefined}
      screenX={item.screenX}
      screenY={item.screenY}
      vpW={viewport.w}
      vpH={viewport.h}
    />
  {/each}
</g>
