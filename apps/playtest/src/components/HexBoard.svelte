<script lang="ts">
  import {
    coordKey,
    getEffectivePlaymatRadius,
    getEffectivePlaymatRimMode,
    getPlaymatRimFeatures,
    hexToPixel,
    type CoordKey,
    type Facing,
    type HexCoord,
    type PlacedCard,
    type PowerName,
    type TilePos,
  } from '@lablife/engine';
  import { CardSvgGroup, STANDARD_CARD_LAYOUT, svgButtonAttrs } from '@lablife/ui';
  import { untrack } from 'svelte';
  import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
  import { getCardRolePrintText } from '../rulesetCardCopy';
  import { computeShieldVisuals } from '../shieldVisuals';
  import BoardCardItem from './BoardCardItem.svelte';
  import {
    computeBoardInteractionHighlights,
    resolveActiveMover,
    SANCTUARY_COBALT,
    SHARED_HEX_BORDER_PATH,
  } from './boardCraftGeometry';
  import styles from './HexBoard.module.css';
  import HexBoardExplorers from './HexBoardExplorers.svelte';
  import {
    computeBgGridKeys,
    computeExplorerGeometryMap,
    computeRimLoopPath,
    getTileWorldPos,
    HEX_GRID_R,
    parseCoordKey,
    PLAYMAT_BOLD_COLORS,
  } from './hexBoardGeometry';
  import HexBoardSoloEntities from './HexBoardSoloEntities.svelte';
  import HexBoardTileHighlights from './HexBoardTileHighlights.svelte';
  import SanctuaryCrest from './SanctuaryCrest.svelte';
  import type { SoloBoardEntities } from './soloEntityTypes';
  import StagedActionToolbar from './StagedActionToolbar.svelte';
  import type { PlacementPreview, StagedHexOverlay, TileHighlight } from './stagedOverlayTypes';
  import { useHexBoardCamera } from './useHexBoardCamera.svelte';

  interface Props {
    readonly state: TableBoardViewState;
    readonly placementSlots: readonly HexCoord[];
    readonly previews: readonly PlacementPreview[];
    readonly onSelectSlot: (coord: HexCoord) => void;
    readonly targetableCardKeys: ReadonlySet<CoordKey>;
    readonly selectedCardKeys: ReadonlySet<CoordKey>;
    readonly dimmedCardKeys: ReadonlySet<CoordKey>;
    readonly onSelectBoardCard: (key: CoordKey) => void;
    readonly onInspectBoardCard?: (cardId: number, coord: HexCoord) => void;
    readonly tileHighlights: readonly TileHighlight[];
    readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
    readonly stagedOverlay?: StagedHexOverlay | null;
    readonly goalPowerFilter?: readonly [PowerName, PowerName] | null;
    readonly soloEntities?: SoloBoardEntities | null;
    readonly cardBlurbOverrides?: Readonly<Record<string, string>>;
    readonly resetKey?: string | number;
  }

  let {
    state: boardState,
    placementSlots,
    previews,
    onSelectSlot,
    targetableCardKeys,
    selectedCardKeys,
    dimmedCardKeys,
    onSelectBoardCard,
    onInspectBoardCard,
    tileHighlights,
    selectedExplorerStart,
    stagedOverlay,
    goalPowerFilter,
    soloEntities,
    cardBlurbOverrides,
    resetKey = 0,
  }: Props = $props();

  const placedCards = $derived(Object.values(boardState.board));
  const boardKeys = $derived<CoordKey[]>(placedCards.map((c) => coordKey(c.coord)));
  let recentPlacedKey = $state<CoordKey | null>(null);
  let knownBoardKeys: Set<CoordKey> | null = null;
  let lastResetKey: string | number | null = null;
  let snapPulseTimer: number | null = null;

  $effect(() => {
    const keys = boardKeys;
    const rk = resetKey;
    if (knownBoardKeys === null || lastResetKey !== rk) {
      lastResetKey = rk;
      knownBoardKeys = new Set(keys);
      if (snapPulseTimer !== null && typeof window !== 'undefined') {
        window.clearTimeout(snapPulseTimer);
        snapPulseTimer = null;
      }
      recentPlacedKey = null;
      return;
    }
    const prevCount = knownBoardKeys.size;
    let addedKey: CoordKey | null = null;
    let addedCount = 0;
    for (const k of keys) {
      if (!knownBoardKeys.has(k)) {
        addedKey = k;
        addedCount += 1;
      }
    }
    knownBoardKeys = new Set(keys);
    if (
      addedCount === 1 &&
      keys.length === prevCount + 1 &&
      addedKey !== null &&
      typeof window !== 'undefined'
    ) {
      if (snapPulseTimer !== null) window.clearTimeout(snapPulseTimer);
      recentPlacedKey = addedKey;
      snapPulseTimer = window.setTimeout(() => {
        snapPulseTimer = null;
        recentPlacedKey = null;
      }, 420);
    }
  });

  $effect(() => () => {
    if (snapPulseTimer !== null && typeof window !== 'undefined') {
      window.clearTimeout(snapPulseTimer);
      snapPulseTimer = null;
    }
  });

  const shieldVisuals = $derived(computeShieldVisuals(boardState));
  const shieldedItems = $derived.by(() =>
    Array.from(shieldVisuals.shieldedHexes.entries()).map(([key, sh]) => {
      const [px, py] = hexToPixel(sh.coord, HEX_GRID_R);
      const placed = boardState.board[key];
      return {
        key,
        px,
        py,
        isAnchor: sh.isAnchor,
        hasPlacedCard: Boolean(placed),
        rotation: placed?.rotation ?? 0,
      };
    }),
  );

  const playmatRadius = $derived(getEffectivePlaymatRadius(boardState.ruleset));
  const playmatRimMode = $derived(getEffectivePlaymatRimMode(boardState.ruleset));
  const playmatRimPaths = $derived.by(() => {
    if (playmatRadius === null) return [];
    const rim = getPlaymatRimFeatures(playmatRadius, playmatRimMode);
    return rim.loops.map((loop) => ({
      id: loop.id,
      d: computeRimLoopPath(loop),
      stroke: PLAYMAT_BOLD_COLORS[loop.colorIndex],
    }));
  });

  const camera = useHexBoardCamera({
    placedCards: () => placedCards,
    placementSlots: () => placementSlots,
    phaseKind: () => boardState.phase.kind,
    playmatRadius: () => playmatRadius,
    stagedOverlay: () => stagedOverlay,
  });

  function attachSvg(el: SVGSVGElement): () => void {
    untrack(() => camera.setSvgEl(el));
    return () => {
      untrack(() => camera.setSvgEl(null));
    };
  }

  const activeMover = $derived(resolveActiveMover(boardState));
  const interaction = $derived(
    computeBoardInteractionHighlights(
      boardState,
      tileHighlights,
      placementSlots.length > 0,
      activeMover,
    ),
  );
  const isTileLightingActive = $derived(interaction.isPlacementMode || interaction.isMovementMode);

  const bgGridItems = $derived.by(() =>
    computeBgGridKeys(playmatRadius, placedCards).map((key) => {
      const [px, py] = hexToPixel(parseCoordKey(key), HEX_GRID_R);
      return { key, px, py };
    }),
  );

  const placedCoords = $derived.by(() =>
    boardKeys.flatMap((key) => {
      const placed = boardState.board[key];
      if (!placed) return [];
      const [px, py] = hexToPixel(placed.coord, HEX_GRID_R);
      return [{ key, px, py, placed }];
    }),
  );

  const slotItems = $derived.by(() =>
    placementSlots.map((coord) => {
      const key = coordKey(coord);
      const [px, py] = hexToPixel(coord, HEX_GRID_R);
      const isPreviewHere = previews.some((p) => p.coord.q === coord.q && p.coord.r === coord.r);
      return {
        key,
        px,
        py,
        isPreviewHere,
        attrs: svgButtonAttrs({
          label: `Place card at (${String(coord.q)}, ${String(coord.r)})`,
          onActivate: () => onSelectSlot(coord),
          shouldIgnoreClick: camera.didDrag,
        }),
      };
    }),
  );

  const previewItems = $derived.by(() =>
    previews.flatMap((p, idx) => {
      const def = boardState.cardsById[p.cardId];
      if (!def) return [];
      const [px, py] = hexToPixel(p.coord, HEX_GRID_R);
      return [{ idx, px, py, p, def }];
    }),
  );

  const explorerGeometryById = $derived(
    computeExplorerGeometryMap(boardState, shieldVisuals, activeMover),
  );

  const orderedExplorerIds = $derived.by<number[]>(() => {
    const activeId = activeMover.playerId;
    const ids = boardState.players.filter((p) => p.explorer !== null).map((p) => p.id);
    ids.sort((a, b) => (a === activeId ? 1 : b === activeId ? -1 : a - b));
    return ids;
  });

  const stagedOverlayAnchor = $derived.by(() => {
    if (!stagedOverlay) return null;
    const vp = camera.viewport();
    const bottomReserve = vp.w >= 1025 ? 245 : 185;
    let sx: number;
    let sy: number;
    if (stagedOverlay.kind === 'tile') {
      const placed = boardState.board[stagedOverlay.pos.cardKey];
      if (placed) {
        const [wx, wy] = hexToPixel(placed.coord, HEX_GRID_R);
        const upperHalf =
          stagedOverlay.pos.worldEdge === 5 ||
          stagedOverlay.pos.worldEdge === 0 ||
          stagedOverlay.pos.worldEdge === 1;
        const s = camera.worldToScreen(
          wx,
          upperHalf ? wy - HEX_GRID_R * 1.48 : wy + HEX_GRID_R * 1.06,
        );
        sx = s.x;
        sy = s.y;
      } else {
        const pt = getTileWorldPos(
          boardState.board,
          stagedOverlay.pos,
          stagedOverlay.facing,
          boardState.cardsById,
        );
        const s = camera.worldToScreen(pt.x, pt.y + 38);
        sx = s.x;
        sy = s.y;
      }
    } else {
      const [wx, wy] = hexToPixel(stagedOverlay.coord, HEX_GRID_R);
      const s = camera.worldToScreen(wx, wy + HEX_GRID_R * 0.98);
      sx = s.x;
      sy = s.y;
    }
    return {
      x: Math.max(136, Math.min(vp.w - 136, sx)),
      y: Math.max(76, Math.min(vp.h - bottomReserve, sy)),
    };
  });

  function highlightForCard(
    key: CoordKey,
    placed: PlacedCard,
  ): 'selected' | 'target' | 'goal-match' | null {
    if (selectedCardKeys.has(key)) return 'selected';
    if (targetableCardKeys.has(key)) return 'target';
    if (goalPowerFilter) {
      const def = boardState.cardsById[placed.cardId];
      if (
        def &&
        (def.powers.includes(goalPowerFilter[0]) || def.powers.includes(goalPowerFilter[1]))
      ) {
        return 'goal-match';
      }
    }
    return null;
  }

  const cameraTransform = $derived(
    `translate(${(camera.viewport().w / 2 + camera.pan().x).toFixed(2)} ${(camera.viewport().h / 2 + camera.pan().y).toFixed(2)}) scale(${camera.zoom().toFixed(4)})`,
  );
</script>

<div class={styles.boardShell}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <svg
    {@attach attachSvg}
    class={[styles.boardSvg, { [styles.isDragging ?? '']: camera.isDragging() }]}
    onwheel={camera.handleWheel}
    onpointerdown={camera.handlePointerDown}
    onpointermove={camera.handlePointerMove}
    onpointerup={camera.handlePointerUp}
    onpointercancel={camera.handlePointerUp}
  >
    <defs>
      <clipPath id="ll-board-in">
        <path d={STANDARD_CARD_LAYOUT.innerMaskPath} />
      </clipPath>
      <clipPath id="ll-board-trim">
        <path d={STANDARD_CARD_LAYOUT.trimOuterPath} />
      </clipPath>
    </defs>

    <g transform={cameraTransform}>
      {#if playmatRimPaths.length > 0}
        <g pointer-events="none">
          {#each playmatRimPaths as loop (loop.id)}
            <path
              d={loop.d}
              fill="none"
              stroke={loop.stroke}
              stroke-width="15"
              stroke-linecap="round"
              class={styles.playmatRimLoop}
            />
          {/each}
        </g>
      {/if}

      <g pointer-events="none">
        {#each bgGridItems as cell (cell.key)}
          <g transform={`translate(${cell.px.toFixed(2)} ${cell.py.toFixed(2)})`}>
            <path
              d={SHARED_HEX_BORDER_PATH}
              class={playmatRadius !== null ? styles.playmatHexCell : styles.bgHexCell}
            />
            {#if playmatRadius !== null}
              <circle r="4.5" class={styles.playmatCenterDot} />
            {/if}
          </g>
        {/each}
      </g>

      <g data-layer="placement-slots">
        {#each slotItems as slot (slot.key)}
          <g
            transform={`translate(${slot.px.toFixed(2)} ${slot.py.toFixed(2)})`}
            class={[styles.snapSlot, { [styles.isSelected ?? '']: slot.isPreviewHere }]}
            {...slot.attrs}
          >
            <path d={SHARED_HEX_BORDER_PATH} transform="scale(0.955)" class={styles.snapSlotHex} />
            {#if !slot.isPreviewHere}
              <text
                x="0"
                y="2"
                text-anchor="middle"
                dominant-baseline="middle"
                class={styles.snapSlotLabel}
              >
                +
              </text>
            {/if}
          </g>
        {/each}
      </g>

      <g pointer-events="none" data-layer="placed-card-shadows">
        {#each placedCoords as item (item.key)}
          <path
            d={SHARED_HEX_BORDER_PATH}
            transform={`translate(${item.px.toFixed(2)} ${(item.py + 4).toFixed(2)})`}
            class={styles.cardFlatShadow}
          />
        {/each}
      </g>

      <g data-layer="placed-cards" style:--active-seat-color={activeMover.color}>
        {#each placedCoords as item (item.key)}
          {#if boardState.cardsById[item.placed.cardId]}
            <BoardCardItem
              keyId={item.key}
              px={item.px}
              py={item.py}
              placed={item.placed}
              card={boardState.cardsById[item.placed.cardId]!}
              isTargetable={targetableCardKeys.has(item.key)}
              canInspect={!targetableCardKeys.has(item.key) && Boolean(onInspectBoardCard)}
              isEligible={isTileLightingActive && interaction.eligibleCardKeys.has(item.key)}
              isReceded={isTileLightingActive && !interaction.eligibleCardKeys.has(item.key)}
              isDimmed={dimmedCardKeys.has(item.key)}
              isRecent={recentPlacedKey === item.key}
              highlightKind={highlightForCard(item.key, item.placed)}
              blurbOverrides={cardBlurbOverrides}
              {onSelectBoardCard}
              {onInspectBoardCard}
              shouldIgnoreClick={camera.didDrag}
            />
          {/if}
        {/each}
      </g>

      <g pointer-events="none" data-layer="sanctuary-shields">
        {#each shieldedItems as sh (sh.key)}
          <g
            transform={`translate(${sh.px.toFixed(2)} ${sh.py.toFixed(2)})`}
            data-sanctuary-hex={sh.key}
            data-sanctuary-anchor={sh.isAnchor ? 'true' : undefined}
          >
            {#if sh.hasPlacedCard}
              <SanctuaryCrest isAnchor={sh.isAnchor} rotation={sh.rotation} />
            {:else}
              <path
                d={SHARED_HEX_BORDER_PATH}
                transform="scale(0.94)"
                fill="none"
                stroke={SANCTUARY_COBALT}
                stroke-width="1.8"
                stroke-opacity="0.42"
                stroke-dasharray="7 5"
                stroke-linejoin="round"
              />
            {/if}
          </g>
        {/each}
      </g>

      <g pointer-events="none" data-layer="card-previews">
        {#each previewItems as item (item.idx)}
          <g transform={`translate(${item.px.toFixed(2)} ${item.py.toFixed(2)})`}>
            <path
              d={SHARED_HEX_BORDER_PATH}
              transform="translate(0 7)"
              class={styles.previewFlatShadow}
            />
            <CardSvgGroup
              roleText={getCardRolePrintText(item.def)}
              powers={item.def.powers}
              corridors={item.def.tiles}
              roleSpin={item.def.roleSpin}
              rotation={item.p.rotation}
              clipId={`preview-card-${String(item.idx)}`}
              sharedClipPrefix="ll-board"
              blurbOverrides={cardBlurbOverrides}
              ghost={true}
              highlight={null}
            />
            <path
              d={SHARED_HEX_BORDER_PATH}
              transform="scale(0.946)"
              fill="none"
              class={styles.boardCardRingHalo}
            />
            <path
              d={SHARED_HEX_BORDER_PATH}
              transform="scale(0.946)"
              fill="none"
              class={`${styles.boardCardRing ?? ''} ${styles.boardCardRingSelected ?? ''}`}
            />
          </g>
        {/each}
      </g>

      <HexBoardTileHighlights
        board={boardState.board}
        cardsById={boardState.cardsById}
        {tileHighlights}
        routeFilaments={interaction.routeFilaments}
        activeColor={activeMover.color}
        {selectedExplorerStart}
        shouldIgnoreClick={camera.didDrag}
      />

      <HexBoardSoloEntities
        board={boardState.board}
        cardsById={boardState.cardsById}
        entities={soloEntities}
        activeEntityId={activeMover.entityId}
        worldToScreen={camera.worldToScreen}
        viewport={camera.viewport()}
      />

      <HexBoardExplorers
        board={boardState.board}
        cardsById={boardState.cardsById}
        {orderedExplorerIds}
        {explorerGeometryById}
        hiddenExplorerIds={interaction.hiddenExplorerIds}
        {selectedExplorerStart}
        previewColor={activeMover.color}
        worldToScreen={camera.worldToScreen}
        viewport={camera.viewport()}
      />
    </g>
  </svg>

  <StagedActionToolbar overlay={stagedOverlay} anchor={stagedOverlayAnchor} />

  <div class={styles.boardZoomHud} aria-label="Board camera controls">
    <button
      type="button"
      class={styles.hudIconBtn}
      title="Zoom in"
      aria-label="Zoom in"
      onclick={() => camera.zoomCenter(1.25)}
    >
      +
    </button>
    <span class={styles.zoomReadout}>{Math.round(camera.zoom() * 100)}%</span>
    <button
      type="button"
      class={styles.hudIconBtn}
      title="Zoom out"
      aria-label="Zoom out"
      onclick={() => camera.zoomCenter(1 / 1.25)}
    >
      &minus;
    </button>
    <button
      type="button"
      class={styles.hudFitBtn}
      title="Fit board in view"
      onclick={() => camera.fitBoard(1.4)}
    >
      Fit
    </button>
  </div>
</div>
