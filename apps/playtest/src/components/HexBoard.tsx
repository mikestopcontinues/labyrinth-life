import {
  coordKey,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  getPlaymatRimFeatures,
  hexToPixel,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type HexCoord,
  type PlacedCard,
  type PowerName,
  type TilePos,
} from '@lablife/engine';
import { CardSvgGroup, OUTER_HEX_PATH, STANDARD_CARD_LAYOUT, svgButtonProps } from '@lablife/ui';
import { createEffect, createMemo, createSignal, For, onCleanup, Show } from 'solid-js';
import type { TableBoardViewState } from '../controllers/tableSessionAdapter';
import { getCardRolePrintText } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import styles from './HexBoard.module.css';
import { HexBoardExplorers } from './HexBoardExplorers';
import { HexBoardSoloEntities, type SoloBoardEntities } from './HexBoardSoloEntities';
import {
  computeBgGridKeys,
  computeExplorerGeometryMap,
  computeRimLoopPath,
  getTileWorldPos,
  HEX_GRID_R,
  parseCoordKey,
  PLAYMAT_BOLD_COLORS,
} from './hexBoardGeometry';
import { HexBoardTileHighlights, type TileHighlight } from './HexBoardTileHighlights';
import { StagedActionToolbar, type StagedHexOverlay } from './StagedActionToolbar';
import { useHexBoardCamera } from './useHexBoardCamera';

export type { StagedHexOverlay } from './StagedActionToolbar';
export type { TileHighlight } from './HexBoardTileHighlights';

export type PlacementPreview = {
  readonly cardId: number;
  readonly coord: HexCoord;
  readonly rotation: EdgeIdx;
};

export type HexBoardProps = {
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
  readonly cardTitleOverrides?: Readonly<Record<string, string>>;
  readonly cardBlurbOverrides?: Readonly<Record<string, string>>;
};

const cardHighlightClass = (kind: 'selected' | 'target' | 'goal-match'): string => {
  if (kind === 'selected') return styles.boardCardRingSelected ?? '';
  if (kind === 'target') return styles.boardCardRingTarget ?? '';
  return styles.boardCardRingGoalMatch ?? '';
};

export function HexBoard(props: HexBoardProps) {
  const placedCards = createMemo(() => Object.values(props.state.board));
  const boardKeys = createMemo<CoordKey[]>(() => placedCards().map((c) => coordKey(c.coord)));
  const [recentPlacedKey, setRecentPlacedKey] = createSignal<CoordKey | null>(null);
  let knownBoardKeys: Set<CoordKey> | null = null;
  let snapPulseTimer: number | null = null;

  createEffect(
    () => boardKeys(),
    (keys) => {
      if (knownBoardKeys === null) {
        knownBoardKeys = new Set(keys);
        return;
      }
      let addedKey: CoordKey | null = null;
      for (const k of keys) {
        if (!knownBoardKeys.has(k)) {
          addedKey = k;
        }
      }
      knownBoardKeys = new Set(keys);
      if (addedKey !== null && typeof window !== 'undefined') {
        if (snapPulseTimer !== null) {
          window.clearTimeout(snapPulseTimer);
        }
        setRecentPlacedKey(addedKey);
        snapPulseTimer = window.setTimeout(() => {
          snapPulseTimer = null;
          setRecentPlacedKey(null);
        }, 420);
      }
    },
  );

  onCleanup(() => {
    if (snapPulseTimer !== null && typeof window !== 'undefined') {
      window.clearTimeout(snapPulseTimer);
      snapPulseTimer = null;
    }
  });

  const shieldVisuals = createMemo(() => computeShieldVisuals(props.state));
  const shieldedHexKeys = createMemo<CoordKey[]>(() =>
    Array.from(shieldVisuals().shieldedHexes.keys()),
  );
  const playmatRadius = createMemo(() => getEffectivePlaymatRadius(props.state.ruleset));
  const playmatRimMode = createMemo(() => getEffectivePlaymatRimMode(props.state.ruleset));
  const playmatRim = createMemo(() => {
    const r = playmatRadius();
    return r !== null ? getPlaymatRimFeatures(r, playmatRimMode()) : null;
  });
  const playmatRimPaths = createMemo(() => {
    const rim = playmatRim();
    if (!rim) return [];
    return rim.loops.map((loop) => ({
      id: loop.id,
      d: computeRimLoopPath(loop),
      stroke: PLAYMAT_BOLD_COLORS[loop.colorIndex],
    }));
  });

  const camera = useHexBoardCamera({
    placedCards,
    placementSlots: () => props.placementSlots,
    phaseKind: () => props.state.phase.kind,
    playmatRadius,
    stagedOverlay: () => props.stagedOverlay,
  });

  const explorerPreviewPlayer = createMemo(
    () =>
      props.state.players[
        'playerIndex' in props.state.phase && typeof props.state.phase.playerIndex === 'number'
          ? props.state.phase.playerIndex
          : props.state.activePlayerIndex
      ],
  );

  const bgGridKeys = createMemo<CoordKey[]>(() =>
    computeBgGridKeys(playmatRadius(), placedCards()),
  );

  const explorerGeometryById = createMemo(() =>
    computeExplorerGeometryMap(props.state, shieldVisuals()),
  );

  const orderedExplorerIds = createMemo<number[]>(() => {
    const activeId = props.state.activePlayerIndex;
    const ids = props.state.players.filter((p) => p.explorer !== null).map((p) => p.id);
    ids.sort((a, b) => (a === activeId ? 1 : b === activeId ? -1 : a - b));
    return ids;
  });

  const placementSlotKeys = createMemo<CoordKey[]>(() =>
    props.placementSlots.map((c) => coordKey(c)),
  );

  const stagedOverlayAnchor = createMemo(() => {
    const overlay = props.stagedOverlay;
    if (!overlay) return null;
    const vp = camera.viewport();
    const bottomReserve = vp.w >= 1025 ? 245 : 185;
    let sx: number;
    let sy: number;
    if (overlay.kind === 'tile') {
      const placed = props.state.board[overlay.pos.cardKey];
      if (placed) {
        // Place the toolbar clear of the card's corridors & role text
        const [wx, wy] = hexToPixel(placed.coord, HEX_GRID_R);
        const upperHalf =
          overlay.pos.worldEdge === 5 || overlay.pos.worldEdge === 0 || overlay.pos.worldEdge === 1;
        const s = camera.worldToScreen(
          wx,
          upperHalf ? wy - HEX_GRID_R * 1.48 : wy + HEX_GRID_R * 1.06,
        );
        sx = s.x;
        sy = s.y;
      } else {
        const pt = getTileWorldPos(
          props.state.board,
          overlay.pos,
          overlay.facing,
          props.state.cardsById,
        );
        const s = camera.worldToScreen(pt.x, pt.y + 38);
        sx = s.x;
        sy = s.y;
      }
    } else {
      const [wx, wy] = hexToPixel(overlay.coord, HEX_GRID_R);
      const s = camera.worldToScreen(wx, wy + HEX_GRID_R * 0.98);
      sx = s.x;
      sy = s.y;
    }
    return {
      x: Math.max(136, Math.min(vp.w - 136, sx)),
      y: Math.max(76, Math.min(vp.h - bottomReserve, sy)),
    };
  });

  const cardHighlightFor = (placed: PlacedCard): 'selected' | 'target' | 'goal-match' | null => {
    const key = coordKey(placed.coord);
    if (props.selectedCardKeys.has(key)) return 'selected';
    if (props.targetableCardKeys.has(key)) return 'target';
    const filter = props.goalPowerFilter;
    if (filter) {
      const def = props.state.cardsById[placed.cardId]!;
      if (def.powers.includes(filter[0]) || def.powers.includes(filter[1])) {
        return 'goal-match';
      }
    }
    return null;
  };

  return (
    <div class={styles.boardShell}>
      <svg
        ref={(el) => camera.setSvgEl(el)}
        class={`${styles.boardSvg}${camera.isDragging() ? ` ${styles.isDragging}` : ''}`}
        onWheel={camera.handleWheel}
        onPointerDown={camera.handlePointerDown}
        onPointerMove={camera.handlePointerMove}
        onPointerUp={camera.handlePointerUp}
        onPointerCancel={camera.handlePointerUp}
      >
        <defs>
          <clipPath id="ll-board-in">
            <path d={STANDARD_CARD_LAYOUT.innerMaskPath} />
          </clipPath>
          <clipPath id="ll-board-trim">
            <path d={STANDARD_CARD_LAYOUT.trimOuterPath} />
          </clipPath>
        </defs>
        <g
          transform={`translate(${(camera.viewport().w / 2 + camera.pan().x).toFixed(2)} ${(camera.viewport().h / 2 + camera.pan().y).toFixed(2)}) scale(${camera.zoom().toFixed(4)})`}
        >
          {/* Infinite Play Mat perimeter connector loops */}
          <Show when={playmatRimPaths().length > 0}>
            <g pointer-events="none">
              <For each={playmatRimPaths()}>
                {(loop) => (
                  <path
                    d={loop.d}
                    fill="none"
                    stroke={loop.stroke}
                    stroke-width="15"
                    stroke-linecap="round"
                    class={styles.playmatRimLoop}
                  />
                )}
              </For>
            </g>
          </Show>

          {/* Subtle table hex grid */}
          <g pointer-events="none">
            <For each={bgGridKeys()}>
              {(key) => {
                const [px, py] = hexToPixel(parseCoordKey(key), HEX_GRID_R);
                return (
                  <g transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}>
                    <path
                      d={OUTER_HEX_PATH}
                      class={playmatRadius() !== null ? styles.playmatHexCell : styles.bgHexCell}
                    />
                    <Show when={playmatRadius() !== null}>
                      <circle r="4.5" class={styles.playmatCenterDot} />
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Inset pure-hex placement slot wells (zero dash bleed onto neighboring cards) */}
          <g data-layer="placement-slots">
            <For each={placementSlotKeys()}>
              {(key) => {
                const coord = parseCoordKey(key);
                const [px, py] = hexToPixel(coord, HEX_GRID_R);
                const isPreviewHere = () =>
                  props.previews.some((p) => p.coord.q === coord.q && p.coord.r === coord.r);
                return (
                  <g
                    transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                    class={`${styles.snapSlot}${isPreviewHere() ? ` ${styles.isSelected}` : ''}`}
                    {...svgButtonProps({
                      label: `Place card at (${coord.q}, ${coord.r})`,
                      onActivate: () => props.onSelectSlot(coord),
                      shouldIgnoreClick: camera.didDrag,
                    })}
                  >
                    <path d={OUTER_HEX_PATH} transform="scale(0.95)" class={styles.snapSlotHex} />
                    <Show when={!isPreviewHere()}>
                      <text
                        x="0"
                        y="2"
                        text-anchor="middle"
                        dominant-baseline="middle"
                        class={styles.snapSlotLabel}
                      >
                        +
                      </text>
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Placed cards with flat vector tabletop elevation & inset pure-hex rings */}
          <g data-layer="placed-cards">
            <For each={boardKeys()}>
              {(key) => {
                const [px, py] = hexToPixel(parseCoordKey(key), HEX_GRID_R);
                const placed = () => props.state.board[key];
                return (
                  <Show when={placed()}>
                    {(p) => {
                      const def = () => props.state.cardsById[p().cardId]!;
                      const isTargetable = () => props.targetableCardKeys.has(key);
                      const canInspect = () => !isTargetable() && Boolean(props.onInspectBoardCard);
                      const roleText = () => def().roleName.replace(/\s+/g, ' ').trim();
                      const highlightKind = () => cardHighlightFor(p());
                      return (
                        <g
                          transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                          class={`${styles.boardCardWrap}${canInspect() ? ` ${styles.inspectableCard}` : ''}`}
                        >
                          <path
                            d={OUTER_HEX_PATH}
                            transform="translate(0 3.5)"
                            class={styles.cardFlatShadow}
                            pointer-events="none"
                          />
                          <Show when={recentPlacedKey() === key}>
                            <path
                              d={OUTER_HEX_PATH}
                              class={styles.cardSnapPulse}
                              pointer-events="none"
                            />
                          </Show>
                          <CardSvgGroup
                            roleText={getCardRolePrintText(def())}
                            powers={def().powers}
                            corridors={def().tiles}
                            roleSpin={def().roleSpin}
                            rotation={p().rotation}
                            clipId={`board-card-${key.replace(',', '_')}`}
                            sharedClipPrefix="ll-board"
                            titleOverrides={props.cardTitleOverrides}
                            blurbOverrides={props.cardBlurbOverrides}
                            highlight={null}
                            dimmed={props.dimmedCardKeys.has(key)}
                            stackCount={p().underStack.length}
                            ariaLabel={
                              isTargetable()
                                ? `Select board card at (${p().coord.q}, ${p().coord.r}): ${roleText()}`
                                : `Inspect board card at (${p().coord.q}, ${p().coord.r}): ${roleText()}`
                            }
                            onClick={
                              isTargetable()
                                ? () => props.onSelectBoardCard(key)
                                : props.onInspectBoardCard
                                  ? () => props.onInspectBoardCard?.(p().cardId, p().coord)
                                  : undefined
                            }
                            shouldIgnoreClick={camera.didDrag}
                          />
                          <Show when={highlightKind()}>
                            {(hk) => (
                              <>
                                <Show when={hk() === 'selected'}>
                                  <path
                                    d={OUTER_HEX_PATH}
                                    transform="scale(0.955)"
                                    fill="none"
                                    pointer-events="none"
                                    class={styles.boardCardRingHalo}
                                  />
                                </Show>
                                <path
                                  d={OUTER_HEX_PATH}
                                  transform="scale(0.955)"
                                  fill="none"
                                  pointer-events="none"
                                  class={`${styles.boardCardRing} ${cardHighlightClass(hk())}`}
                                />
                              </>
                            )}
                          </Show>
                          <path
                            d={OUTER_HEX_PATH}
                            transform="scale(0.955)"
                            fill="none"
                            pointer-events="none"
                            class={styles.boardCardFocusRing}
                          />
                        </g>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </g>

          {/* Active Sanctuary 7-card perimeter shields, strictly inset inside each hex */}
          <g pointer-events="none" data-layer="sanctuary-shields">
            <For each={shieldedHexKeys()}>
              {(key) => {
                const shield = () => shieldVisuals().shieldedHexes.get(key);
                return (
                  <Show when={shield()}>
                    {(sh) => {
                      const [px, py] = hexToPixel(sh().coord, HEX_GRID_R);
                      return (
                        <g
                          transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                          data-sanctuary-hex={key}
                          data-sanctuary-anchor={sh().isAnchor ? 'true' : undefined}
                        >
                          <path
                            d={OUTER_HEX_PATH}
                            transform="scale(0.925)"
                            fill="none"
                            stroke="rgb(255 255 255 / 78%)"
                            stroke-width={sh().isAnchor ? '6.4' : '4.8'}
                            stroke-dasharray={sh().isAnchor ? undefined : '9 5'}
                            stroke-linejoin="round"
                          />
                          <path
                            d={OUTER_HEX_PATH}
                            transform="scale(0.925)"
                            fill={sh().primaryColor}
                            fill-opacity={sh().isAnchor ? '0.13' : '0.07'}
                            stroke={sh().primaryColor}
                            stroke-width={sh().isAnchor ? '4.0' : '2.8'}
                            stroke-dasharray={sh().isAnchor ? undefined : '9 5'}
                            stroke-linejoin="round"
                          />
                          <Show when={sh().isAnchor}>
                            <g transform="translate(-58, -58)">
                              <circle cy="1.5" r="13.6" fill="rgb(14 14 17 / 24%)" />
                              <circle
                                r="13"
                                fill={sh().primaryColor}
                                stroke="#ffffff"
                                stroke-width="2.4"
                              />
                              <path
                                d="M 0 -7 L 6 -4.2 L 6 1.2 C 6 5.2 3.2 7.4 0 8.5 C -3.2 7.4 -6 5.2 -6 1.2 L -6 -4.2 Z"
                                fill="#ffffff"
                              />
                            </g>
                          </Show>
                        </g>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </g>

          {/* Live snapped card preview(s) */}
          <g pointer-events="none" data-layer="card-previews">
            <For each={Array.from({ length: props.previews.length }, (_, i) => i)}>
              {(idx) => {
                const prev = () => props.previews[idx];
                return (
                  <Show when={prev()}>
                    {(p) => {
                      const pos = () => hexToPixel(p().coord, HEX_GRID_R);
                      const def = () => props.state.cardsById[p().cardId]!;
                      return (
                        <g transform={`translate(${pos()[0].toFixed(2)} ${pos()[1].toFixed(2)})`}>
                          <path
                            d={OUTER_HEX_PATH}
                            transform="translate(0 7)"
                            class={styles.previewFlatShadow}
                          />
                          <CardSvgGroup
                            roleText={getCardRolePrintText(def())}
                            powers={def().powers}
                            corridors={def().tiles}
                            roleSpin={def().roleSpin}
                            rotation={p().rotation}
                            clipId={`preview-card-${idx}`}
                            sharedClipPrefix="ll-board"
                            titleOverrides={props.cardTitleOverrides}
                            blurbOverrides={props.cardBlurbOverrides}
                            ghost={true}
                            highlight={null}
                          />
                          <path
                            d={OUTER_HEX_PATH}
                            transform="scale(0.955)"
                            fill="none"
                            class={styles.boardCardRingHalo}
                          />
                          <path
                            d={OUTER_HEX_PATH}
                            transform="scale(0.955)"
                            fill="none"
                            class={`${styles.boardCardRing} ${styles.boardCardRingSelected}`}
                          />
                        </g>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </g>

          {/* Tile-native illuminated corridor highlights */}
          <HexBoardTileHighlights
            board={props.state.board}
            cardsById={props.state.cardsById}
            tileHighlights={props.tileHighlights}
            selectedExplorerStart={props.selectedExplorerStart}
            shouldIgnoreClick={camera.didDrag}
          />

          {/* Mode-specific Solo tokens & sightline rays (when active) */}
          <HexBoardSoloEntities
            board={props.state.board}
            cardsById={props.state.cardsById}
            entities={props.soloEntities}
          />

          {/* Optically centered directional Explorer tokens & placement preview */}
          <HexBoardExplorers
            board={props.state.board}
            cardsById={props.state.cardsById}
            orderedExplorerIds={orderedExplorerIds()}
            explorerGeometryById={explorerGeometryById()}
            selectedExplorerStart={props.selectedExplorerStart}
            previewColor={explorerPreviewPlayer()?.color ?? '#18181b'}
          />
        </g>
      </svg>

      {/* Anchored on-board direct manipulation controls */}
      <StagedActionToolbar overlay={props.stagedOverlay} anchor={stagedOverlayAnchor()} />

      {/* Quiet floating zoom controls */}
      <div class={styles.boardZoomHud} aria-label="Board camera controls">
        <button
          type="button"
          class={styles.hudIconBtn}
          title="Zoom in"
          aria-label="Zoom in"
          onClick={() => camera.zoomCenter(1.25)}
        >
          +
        </button>
        <span class={styles.zoomReadout}>{Math.round(camera.zoom() * 100)}%</span>
        <button
          type="button"
          class={styles.hudIconBtn}
          title="Zoom out"
          aria-label="Zoom out"
          onClick={() => camera.zoomCenter(1 / 1.25)}
        >
          &minus;
        </button>
        <button
          type="button"
          class={styles.hudFitBtn}
          title="Fit board in view"
          onClick={() => camera.fitBoard(1.4)}
        >
          Fit
        </button>
      </div>
    </div>
  );
}
