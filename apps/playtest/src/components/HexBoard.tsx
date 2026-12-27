import {
  ALL_EDGES,
  CANONICAL_THEME,
  coordKey,
  getCoordsWithinRadius,
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  getPlaymatRimFeatures,
  getThemeBoldColors,
  getTileVisualAnchor,
  hexToPixel,
  neighborCoord,
  tilePosEqual,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameState,
  type HexCoord,
  type PlacedCard,
  type PowerName,
  type TilePos,
} from '@lablife/engine';
import { CARD_INNER_R, CARD_OUTER_R, CardSvgGroup, OUTER_HEX_PATH } from '@lablife/ui';
import { Check, FlipHorizontal2, RotateCcw, RotateCw, X } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onCleanup, Show } from 'solid-js';
import { getCardRolePrintText } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import styles from './HexBoard.module.css';

export type PlacementPreview = {
  readonly cardId: number;
  readonly coord: HexCoord;
  readonly rotation: EdgeIdx;
};

export type TileHighlight = {
  readonly pos: TilePos;
  readonly kind: 'branch' | 'stealth' | 'explorer-start' | 'next-step' | 'dead-end' | 'void';
  readonly label?: string;
  readonly onSelect: () => void;
};

export type StagedHexOverlay =
  | {
      readonly kind: 'card';
      readonly coord: HexCoord;
      readonly confirmLabel: string;
      readonly canRotate: boolean;
      readonly onRotateLeft?: () => void;
      readonly onRotateRight?: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'deviance';
      readonly coord: HexCoord;
      readonly onRotateA: () => void;
      readonly onRotateB: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'tile';
      readonly pos: TilePos;
      readonly facing: Facing;
      readonly confirmLabel: string;
      readonly onFlip: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    };

export type HexBoardProps = {
  readonly state: GameState;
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
  readonly cardTitleOverrides?: Readonly<Record<string, string>>;
  readonly cardBlurbOverrides?: Readonly<Record<string, string>>;
};

const HEX_GRID_R = CARD_OUTER_R;

const PLAYMAT_BOLD_COLORS: readonly string[] = getThemeBoldColors(CANONICAL_THEME).map(
  (c) => c.hex,
);

const parseCoordKey = (key: CoordKey): HexCoord => {
  const [qStr, rStr] = key.split(',');
  return { q: Number(qStr), r: Number(rStr) };
};

const edgeMidpoint = (coord: HexCoord, edge: EdgeIdx): readonly [number, number] => {
  const [cx, cy] = hexToPixel(coord, HEX_GRID_R);
  const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
  const apothem = (HEX_GRID_R * Math.sqrt(3)) / 2;
  return [cx + Math.cos(angleRad) * apothem, cy + Math.sin(angleRad) * apothem];
};

const edgeOutNormal = (edge: EdgeIdx): readonly [number, number] => {
  const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
  return [Math.cos(angleRad), Math.sin(angleRad)];
};

const tileTargetKindClass = (kind: TileHighlight['kind']): string => {
  switch (kind) {
    case 'stealth':
      return styles.targetStealth ?? '';
    case 'branch':
      return styles.targetBranch ?? '';
    case 'next-step':
      return styles.targetNextStep ?? '';
    case 'dead-end':
      return styles.targetDeadEnd ?? '';
    case 'void':
      return styles.targetVoid ?? '';
    case 'explorer-start':
      return '';
    default: {
      const exhaustive: never = kind;
      return String(exhaustive);
    }
  }
};

export function HexBoard(props: HexBoardProps) {
  const [svgEl, setSvgEl] = createSignal<SVGSVGElement | null>(null);

  const [pan, setPan] = createSignal({ x: 0, y: 0 });
  const [zoom, setZoom] = createSignal(0.88);
  const [viewport, setViewport] = createSignal({ w: 1200, h: 800 });
  const [isDragging, setIsDragging] = createSignal(false);

  createEffect(
    () => svgEl(),
    (el) => {
      if (!el) return undefined;
      const update = () => {
        const rect = el.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) {
          setViewport({ w: rect.width, h: rect.height });
        }
      };
      update();
      const ro = new ResizeObserver(update);
      ro.observe(el);
      return () => ro.disconnect();
    },
  );

  const pointers = new Map<number, { x: number; y: number }>();
  const capturedPointerIds = new Set<number>();
  let dragStart: { x: number; y: number; panX: number; panY: number } | null = null;
  let pinchStart: {
    dist: number;
    zoom: number;
    midX: number;
    midY: number;
    panX: number;
    panY: number;
  } | null = null;
  let movedDistance = 0;
  let windowPointerListenersAttached = false;

  const capturePointer = (pointerId: number) => {
    if (capturedPointerIds.has(pointerId)) return;
    const el = svgEl();
    if (!el) return;
    try {
      el.setPointerCapture(pointerId);
      capturedPointerIds.add(pointerId);
    } catch {
      // ignore if pointer cannot be captured
    }
  };

  const releasePointer = (pointerId: number) => {
    capturedPointerIds.delete(pointerId);
    const el = svgEl();
    if (el && el.hasPointerCapture(pointerId)) {
      try {
        el.releasePointerCapture(pointerId);
      } catch {
        // ignore if already released
      }
    }
  };

  const releaseAllCapturedPointers = () => {
    for (const id of Array.from(capturedPointerIds)) {
      releasePointer(id);
    }
  };

  const placedCards = createMemo(() => Object.values(props.state.board));
  const boardKeys = createMemo<CoordKey[]>(() => placedCards().map((c) => coordKey(c.coord)));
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

  const explorerPreviewPlayer = createMemo(
    () =>
      props.state.players[
        props.state.phase.kind === 'setup-explorer'
          ? props.state.phase.playerIndex
          : props.state.activePlayerIndex
      ],
  );

  const fitBoard = (maxZoom = 1.4) => {
    const el = svgEl();
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const pmRadius = playmatRadius();
    const coords: HexCoord[] =
      pmRadius !== null
        ? getCoordsWithinRadius(pmRadius)
        : placedCards().length > 0
          ? [...placedCards().map((c) => c.coord), ...props.placementSlots]
          : getCoordsWithinRadius(1);
    if (coords.length === 0) {
      setPan({ x: 0, y: -24 });
      setZoom(0.95);
      return;
    }

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const margin = pmRadius !== null ? 1.5 : 1.2;
    for (const c of coords) {
      const [px, py] = hexToPixel(c, HEX_GRID_R);
      minX = Math.min(minX, px - HEX_GRID_R * margin);
      maxX = Math.max(maxX, px + HEX_GRID_R * margin);
      minY = Math.min(minY, py - HEX_GRID_R * margin);
      maxY = Math.max(maxY, py + HEX_GRID_R * margin);
    }

    const worldW = Math.max(280, maxX - minX);
    const worldH = Math.max(260, maxY - minY);
    // Reserve modest vertical breathing room for top pill & bottom peeking hand fan
    const usableH = Math.max(240, rect.height - 150);
    const pad = 0.84;
    const nextZoom = Math.min(
      maxZoom,
      Math.max(0.22, Math.min((rect.width * pad) / worldW, (usableH * pad) / worldH)),
    );
    const midX = (minX + maxX) / 2;
    const midY = (minY + maxY) / 2;
    setZoom(nextZoom);
    setPan({ x: -midX * nextZoom, y: -midY * nextZoom - 22 });
  };

  let lastCardCount = -1;
  let lastPhaseKind = '';
  let lastPlaymat: number | null | undefined = undefined;
  createEffect(
    () => ({
      count: placedCards().length,
      phaseKind: props.state.phase.kind,
      pm: playmatRadius(),
    }),
    ({ count, phaseKind, pm }) => {
      const switchedMode = lastPlaymat !== pm;
      const enteredFirstCard = count > 0 && lastCardCount === 0 && pm === null;
      const finishedSetupPlace =
        lastPhaseKind === 'setup-place' && phaseKind !== 'setup-place' && pm === null;
      if (switchedMode || enteredFirstCard || finishedSetupPlace) {
        queueMicrotask(() => fitBoard(pm !== null ? 1.0 : 1.18));
      }
      lastCardCount = count;
      lastPhaseKind = phaseKind;
      lastPlaymat = pm;
    },
  );

  const zoomAtClientPoint = (clientX: number, clientY: number, factor: number) => {
    const el = svgEl();
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const cx = clientX - rect.left - rect.width / 2;
    const cy = clientY - rect.top - rect.height / 2;
    const oldZoom = zoom();
    const nextZoom = Math.min(2.6, Math.max(0.18, oldZoom * factor));
    const ratio = nextZoom / oldZoom;
    const curr = pan();
    setZoom(nextZoom);
    setPan({
      x: cx - (cx - curr.x) * ratio,
      y: cy - (cy - curr.y) * ratio,
    });
  };

  const handleWheel = (e: WheelEvent) => {
    e.preventDefault();
    const overlay = props.stagedOverlay;
    if (overlay?.kind === 'card' && overlay.canRotate && e.shiftKey) {
      if (e.deltaY > 0) overlay.onRotateRight?.();
      else overlay.onRotateLeft?.();
      return;
    }
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomAtClientPoint(e.clientX, e.clientY, factor);
  };

  const handlePointerUp = (e: PointerEvent) => {
    if (!pointers.has(e.pointerId) && !capturedPointerIds.has(e.pointerId)) return;
    pointers.delete(e.pointerId);
    releasePointer(e.pointerId);

    if (pointers.size < 2) {
      pinchStart = null;
    }

    if (pointers.size === 1) {
      const remaining = pointers.values().next().value;
      if (remaining) {
        const curr = pan();
        dragStart = { x: remaining.x, y: remaining.y, panX: curr.x, panY: curr.y };
      }
      return;
    }

    if (pointers.size === 0) {
      dragStart = null;
      setIsDragging(false);
      releaseAllCapturedPointers();
      detachWindowPointerListeners();
    }
  };

  const attachWindowPointerListeners = () => {
    if (windowPointerListenersAttached || typeof window === 'undefined') return;
    windowPointerListenersAttached = true;
    window.addEventListener('pointerup', handlePointerUp);
    window.addEventListener('pointercancel', handlePointerUp);
  };

  const detachWindowPointerListeners = () => {
    if (!windowPointerListenersAttached || typeof window === 'undefined') return;
    windowPointerListenersAttached = false;
    window.removeEventListener('pointerup', handlePointerUp);
    window.removeEventListener('pointercancel', handlePointerUp);
  };

  onCleanup(() => {
    detachWindowPointerListeners();
    releaseAllCapturedPointers();
    pointers.clear();
  });

  const handlePointerDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    attachWindowPointerListeners();

    if (pointers.size === 1) {
      movedDistance = 0;
      const curr = pan();
      dragStart = { x: e.clientX, y: e.clientY, panX: curr.x, panY: curr.y };
      pinchStart = null;
    } else if (pointers.size === 2) {
      const pts = Array.from(pointers.values());
      const dist = Math.hypot(pts[1]!.x - pts[0]!.x, pts[1]!.y - pts[0]!.y);
      const curr = pan();
      pinchStart = {
        dist: Math.max(10, dist),
        zoom: zoom(),
        midX: (pts[0]!.x + pts[1]!.x) / 2,
        midY: (pts[0]!.y + pts[1]!.y) / 2,
        panX: curr.x,
        panY: curr.y,
      };
      dragStart = null;
      for (const id of pointers.keys()) {
        capturePointer(id);
      }
    }
  };

  const handlePointerMove = (e: PointerEvent) => {
    if (!pointers.has(e.pointerId)) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });

    if (pointers.size === 2 && pinchStart) {
      const el = svgEl();
      if (!el) return;
      const pts = Array.from(pointers.values());
      const dist = Math.hypot(pts[1]!.x - pts[0]!.x, pts[1]!.y - pts[0]!.y);
      const midX = (pts[0]!.x + pts[1]!.x) / 2;
      const midY = (pts[0]!.y + pts[1]!.y) / 2;
      const rect = el.getBoundingClientRect();
      const cx = pinchStart.midX - rect.left - rect.width / 2;
      const cy = pinchStart.midY - rect.top - rect.height / 2;
      const nextZoom = Math.min(2.6, Math.max(0.18, pinchStart.zoom * (dist / pinchStart.dist)));
      const ratio = nextZoom / pinchStart.zoom;
      setZoom(nextZoom);
      setPan({
        x: cx - (cx - pinchStart.panX) * ratio + (midX - pinchStart.midX),
        y: cy - (cy - pinchStart.panY) * ratio + (midY - pinchStart.midY),
      });
      movedDistance = 99;
      return;
    }

    if (dragStart) {
      const dx = e.clientX - dragStart.x;
      const dy = e.clientY - dragStart.y;
      movedDistance = Math.max(movedDistance, Math.hypot(dx, dy));
      if (movedDistance > 5) {
        if (!capturedPointerIds.has(e.pointerId)) {
          capturePointer(e.pointerId);
          setIsDragging(true);
        }
        setPan({ x: dragStart.panX + dx, y: dragStart.panY + dy });
      }
    }
  };

  const bgGridKeys = createMemo<CoordKey[]>(() => {
    const pmRadius = playmatRadius();
    if (pmRadius !== null) {
      return getCoordsWithinRadius(pmRadius).map((c) => coordKey(c));
    }
    const keySet = new Set<CoordKey>();
    for (const c of getCoordsWithinRadius(1)) {
      keySet.add(coordKey(c));
    }
    for (const placed of placedCards()) {
      keySet.add(coordKey(placed.coord));
      for (const edge of ALL_EDGES) {
        keySet.add(coordKey(neighborCoord(placed.coord, edge)));
      }
    }
    return Array.from(keySet);
  });

  const explorerGeometryById = createMemo(() => {
    const groups = new Map<string, number[]>();
    for (const p of props.state.players) {
      if (!p.explorer) continue;
      const k = `${p.explorer.pos.cardKey}:${p.explorer.pos.worldEdge}:${p.explorer.pos.portal}`;
      const list = groups.get(k) ?? [];
      list.push(p.id);
      groups.set(k, list);
    }

    const map = new Map<
      number,
      {
        readonly x: number;
        readonly y: number;
        readonly angleDeg: number;
        readonly color: string;
        readonly isActive: boolean;
        readonly isShielded: boolean;
      }
    >();

    const badges = shieldVisuals().playerBadges;
    for (const p of props.state.players) {
      if (!p.explorer) continue;
      const exp = p.explorer;
      const placed = props.state.board[exp.pos.cardKey];
      const [cx, cy] = placed ? hexToPixel(placed.coord, HEX_GRID_R) : [0, 0];
      const anchor = getTileVisualAnchor(
        exp.pos.worldEdge,
        exp.pos.portal,
        exp.facing,
        CARD_INNER_R,
      );
      const canonicalAnchor = getTileVisualAnchor(
        exp.pos.worldEdge,
        exp.pos.portal,
        'out',
        CARD_INNER_R,
      );
      const k = `${exp.pos.cardKey}:${exp.pos.worldEdge}:${exp.pos.portal}`;
      const siblings = groups.get(k) ?? [p.id];
      const idx = siblings.indexOf(p.id);
      const offset = siblings.length > 1 ? (idx - (siblings.length - 1) / 2) * 14 : 0;
      const perpRad = ((canonicalAnchor.angleDeg + 90) * Math.PI) / 180;

      map.set(p.id, {
        x: cx + anchor.x + Math.cos(perpRad) * offset,
        y: cy + anchor.y + Math.sin(perpRad) * offset,
        angleDeg: anchor.angleDeg,
        color: p.color,
        isActive: p.id === props.state.activePlayerIndex,
        isShielded: Boolean(badges.get(p.id)?.isExplorerShielded),
      });
    }
    return map;
  });

  const orderedExplorerIds = createMemo<number[]>(() => {
    const activeId = props.state.activePlayerIndex;
    const ids = props.state.players.filter((p) => p.explorer !== null).map((p) => p.id);
    ids.sort((a, b) => (a === activeId ? 1 : b === activeId ? -1 : a - b));
    return ids;
  });

  const placementSlotKeys = createMemo<CoordKey[]>(() =>
    props.placementSlots.map((c) => coordKey(c)),
  );

  const getTileWorldPos = (pos: TilePos, facing: Facing = 'out') => {
    const placed = props.state.board[pos.cardKey];
    if (!placed) return { x: 0, y: 0, angleDeg: 0 };
    const [cx, cy] = hexToPixel(placed.coord, HEX_GRID_R);
    const a = getTileVisualAnchor(pos.worldEdge, pos.portal, facing, CARD_INNER_R);
    return { x: cx + a.x, y: cy + a.y, angleDeg: a.angleDeg };
  };

  const worldToScreen = (wx: number, wy: number): { readonly x: number; readonly y: number } => {
    const vp = viewport();
    const p = pan();
    const z = zoom();
    return {
      x: vp.w / 2 + p.x + wx * z,
      y: vp.h / 2 + p.y + wy * z,
    };
  };

  const stagedCardOverlay = createMemo(() =>
    props.stagedOverlay?.kind === 'card' ? props.stagedOverlay : null,
  );
  const stagedDevianceOverlay = createMemo(() =>
    props.stagedOverlay?.kind === 'deviance' ? props.stagedOverlay : null,
  );
  const stagedTileOverlay = createMemo(() =>
    props.stagedOverlay?.kind === 'tile' ? props.stagedOverlay : null,
  );

  const stagedOverlayAnchor = createMemo(() => {
    const overlay = props.stagedOverlay;
    if (!overlay) return null;
    const vp = viewport();
    let sx: number;
    let sy: number;
    if (overlay.kind === 'tile') {
      const pt = getTileWorldPos(overlay.pos, overlay.facing);
      const s = worldToScreen(pt.x, pt.y + 30);
      sx = s.x;
      sy = s.y;
    } else {
      const [wx, wy] = hexToPixel(overlay.coord, HEX_GRID_R);
      const s = worldToScreen(wx, wy + HEX_GRID_R * 0.98);
      sx = s.x;
      sy = s.y;
    }
    const clampedX = Math.max(120, Math.min(vp.w - 120, sx));
    const clampedY = Math.max(84, Math.min(vp.h - 175, sy));
    return { x: clampedX, y: clampedY };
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
        ref={(el) => setSvgEl(el)}
        class={`${styles.boardSvg}${isDragging() ? ` ${styles.isDragging}` : ''}`}
        onWheel={handleWheel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
      >
        <g
          transform={`translate(${(viewport().w / 2 + pan().x).toFixed(2)} ${(viewport().h / 2 + pan().y).toFixed(2)}) scale(${zoom().toFixed(4)})`}
        >
          {/* Infinite Play Mat perimeter connector loops */}
          <Show when={playmatRim()}>
            {(rim) => (
              <g pointer-events="none">
                <For each={rim().loops.map((l) => l.id)}>
                  {(id) => {
                    const loop = () => rim().loops.find((l) => l.id === id)!;
                    const pathD = () => {
                      const l = loop();
                      const [ax, ay] = edgeMidpoint(l.coordA, l.edgeA);
                      const [bx, by] = edgeMidpoint(l.coordB, l.edgeB);
                      const [nax, nay] = edgeOutNormal(l.edgeA);
                      const [nbx, nby] = edgeOutNormal(l.edgeB);
                      const tuck = 8;
                      const sx = ax - nax * tuck;
                      const sy = ay - nay * tuck;
                      const ex = bx - nbx * tuck;
                      const ey = by - nby * tuck;
                      const r = HEX_GRID_R / 2;
                      const cross = nax * (by - ay) - nay * (bx - ax);
                      const sweep = cross > 0 ? 1 : 0;
                      return `M ${sx.toFixed(2)} ${sy.toFixed(2)} L ${ax.toFixed(2)} ${ay.toFixed(2)} A ${r.toFixed(2)} ${r.toFixed(2)} 0 0 ${sweep} ${bx.toFixed(2)} ${by.toFixed(2)} L ${ex.toFixed(2)} ${ey.toFixed(2)}`;
                    };
                    return (
                      <path
                        d={pathD()}
                        fill="none"
                        stroke={PLAYMAT_BOLD_COLORS[loop().colorIndex]}
                        stroke-width="15"
                        stroke-linecap="round"
                        class={styles.playmatRimLoop}
                      />
                    );
                  }}
                </For>
              </g>
            )}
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

          {/* Snapping placement slot ghosts */}
          <g>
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
                    role="button"
                    aria-label={`Place card at (${coord.q}, ${coord.r})`}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (movedDistance > 6) return;
                      props.onSelectSlot(coord);
                    }}
                  >
                    <path d={OUTER_HEX_PATH} class={styles.snapSlotHex} />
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

          {/* Placed cards with tactile tabletop elevation */}
          <g class={styles.placedCardsLayer}>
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
                      return (
                        <g
                          transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                          class={canInspect() ? styles.inspectableCard : undefined}
                        >
                          <CardSvgGroup
                            roleText={getCardRolePrintText(def())}
                            powers={def().powers}
                            corridors={def().tiles}
                            roleSpin={def().roleSpin}
                            rotation={p().rotation}
                            clipId={`board-card-${key.replace(',', '_')}`}
                            titleOverrides={props.cardTitleOverrides}
                            blurbOverrides={props.cardBlurbOverrides}
                            highlight={cardHighlightFor(p())}
                            dimmed={props.dimmedCardKeys.has(key)}
                            stackCount={p().underStack.length}
                            ariaLabel={
                              isTargetable()
                                ? `Select board card at (${p().coord.q}, ${p().coord.r}): ${roleText()}`
                                : `Inspect board card at (${p().coord.q}, ${p().coord.r}): ${roleText()}`
                            }
                            onClick={
                              isTargetable()
                                ? () => {
                                    if (movedDistance > 6) return;
                                    props.onSelectBoardCard(key);
                                  }
                                : props.onInspectBoardCard
                                  ? () => {
                                      if (movedDistance > 6) return;
                                      props.onInspectBoardCard?.(p().cardId, p().coord);
                                    }
                                  : undefined
                            }
                          />
                        </g>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </g>

          {/* Active Sanctuary 7-card perimeter shield overlays */}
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
                            fill={sh().primaryColor}
                            fill-opacity={sh().isAnchor ? '0.13' : '0.07'}
                            stroke={sh().primaryColor}
                            stroke-width={sh().isAnchor ? '4.5' : '3.2'}
                            stroke-dasharray={sh().isAnchor ? undefined : '10 6'}
                            stroke-linejoin="round"
                            class={styles.sanctuaryHexRing}
                          />
                          <Show when={sh().isAnchor}>
                            <g transform="translate(-62, -62)" class={styles.sanctuaryAnchorBadge}>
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
          <g pointer-events="none" class={styles.previewCardsLayer}>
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
                          <CardSvgGroup
                            roleText={getCardRolePrintText(def())}
                            powers={def().powers}
                            corridors={def().tiles}
                            roleSpin={def().roleSpin}
                            rotation={p().rotation}
                            clipId={`preview-card-${idx}`}
                            titleOverrides={props.cardTitleOverrides}
                            blurbOverrides={props.cardBlurbOverrides}
                            ghost={true}
                            highlight="selected"
                          />
                        </g>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </g>

          {/* Clickable tile highlights */}
          <g>
            <For each={props.tileHighlights}>
              {(hl) => {
                const pt = () => getTileWorldPos(hl.pos);
                const isSelectedStart = () =>
                  props.selectedExplorerStart !== null &&
                  tilePosEqual(props.selectedExplorerStart.pos, hl.pos);
                return (
                  <g
                    transform={`translate(${pt().x.toFixed(2)} ${pt().y.toFixed(2)})`}
                    class={`${styles.tileTarget} ${tileTargetKindClass(hl.kind)}${isSelectedStart() ? ` ${styles.isSelected}` : ''}`}
                    role="button"
                    aria-label={`Tile ${hl.pos.cardKey} edge ${hl.pos.worldEdge} ${hl.pos.portal}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (movedDistance > 6) return;
                      hl.onSelect();
                    }}
                  >
                    <circle
                      r={hl.kind === 'explorer-start' ? 10 : 13.5}
                      class={styles.tileTargetRing}
                    />
                    <Show when={hl.label}>
                      <text
                        x="0"
                        y="0.5"
                        text-anchor="middle"
                        dominant-baseline="middle"
                        class={styles.tileTargetText}
                      >
                        {hl.label}
                      </text>
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Preview arrow for explorer starting placement / STEALTH arrival */}
          <Show when={props.selectedExplorerStart}>
            {(sel) => {
              const pt = () => getTileWorldPos(sel().pos, sel().facing);
              return (
                <g
                  transform={`translate(${pt().x.toFixed(2)} ${pt().y.toFixed(2)}) rotate(${pt().angleDeg})`}
                  pointer-events="none"
                >
                  <polygon
                    points="16,0 -9.5,-9.5 -5,0 -9.5,9.5"
                    fill={explorerPreviewPlayer()?.color ?? '#18181b'}
                    stroke="#ffffff"
                    stroke-width="2.6"
                    stroke-linejoin="round"
                    opacity="0.94"
                  />
                </g>
              );
            }}
          </Show>

          {/* Directional SVG Explorer tokens */}
          <g pointer-events="none">
            <For each={orderedExplorerIds()}>
              {(playerId) => {
                const geom = () => explorerGeometryById().get(playerId);
                return (
                  <Show when={geom()}>
                    {(g) => (
                      <g transform={`translate(${g().x.toFixed(2)} ${g().y.toFixed(2)})`}>
                        <Show when={g().isShielded}>
                          <circle
                            r="22"
                            fill="none"
                            stroke="#ffffff"
                            stroke-width="4.2"
                            opacity="0.92"
                          />
                          <circle
                            r="22"
                            fill="none"
                            stroke={g().color}
                            stroke-width="2.6"
                            stroke-dasharray="5 3"
                            data-explorer-shield={playerId}
                          />
                        </Show>
                        <Show when={g().isActive}>
                          <circle
                            r="17"
                            fill="none"
                            stroke={g().color}
                            stroke-width="2.4"
                            opacity="0.55"
                          />
                        </Show>
                        <g transform={`rotate(${g().angleDeg})`}>
                          <polygon
                            points="14.5,0 -10,-9.5 -5.5,0 -10,9.5"
                            fill={g().color}
                            stroke="#ffffff"
                            stroke-width="2.4"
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
        </g>
      </svg>

      {/* Anchored on-board direct manipulation controls */}
      <Show when={stagedOverlayAnchor()}>
        {(anchor) => (
          <div
            class={styles.onBoardActionPill}
            style={{
              left: `${anchor().x.toFixed(1)}px`,
              top: `${anchor().y.toFixed(1)}px`,
            }}
            role="toolbar"
            aria-label="Staged action controls"
          >
            <Show when={stagedCardOverlay()}>
              {(cardOv) => (
                <>
                  <Show when={cardOv().canRotate}>
                    <button
                      type="button"
                      class={styles.onBoardIconBtn}
                      title="Rotate counter-clockwise (Q)"
                      aria-label="Rotate counter-clockwise"
                      onClick={() => cardOv().onRotateLeft?.()}
                    >
                      <RotateCcw size={15} />
                    </button>
                    <button
                      type="button"
                      class={styles.onBoardIconBtn}
                      title="Rotate clockwise (E)"
                      aria-label="Rotate clockwise"
                      onClick={() => cardOv().onRotateRight?.()}
                    >
                      <RotateCw size={15} />
                    </button>
                  </Show>
                  <button
                    type="button"
                    class={styles.onBoardConfirmBtn}
                    onClick={() => cardOv().onConfirm()}
                  >
                    <Check size={15} />
                    <span>{cardOv().confirmLabel}</span>
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardIconBtn}
                    title="Cancel (Esc)"
                    aria-label="Cancel staged action"
                    onClick={() => cardOv().onCancel()}
                  >
                    <X size={15} />
                  </button>
                </>
              )}
            </Show>

            <Show when={stagedDevianceOverlay()}>
              {(devOv) => (
                <>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => devOv().onRotateA()}
                  >
                    ↻ A
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => devOv().onRotateB()}
                  >
                    ↻ B
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardConfirmBtn}
                    onClick={() => devOv().onConfirm()}
                  >
                    <Check size={15} />
                    <span>Confirm Swap</span>
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardIconBtn}
                    aria-label="Cancel swap"
                    onClick={() => devOv().onCancel()}
                  >
                    <X size={15} />
                  </button>
                </>
              )}
            </Show>

            <Show when={stagedTileOverlay()}>
              {(tileOv) => (
                <>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => tileOv().onFlip()}
                  >
                    <FlipHorizontal2 size={14} />
                    <span>Flip ({tileOv().facing})</span>
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardConfirmBtn}
                    onClick={() => tileOv().onConfirm()}
                  >
                    <Check size={15} />
                    <span>{tileOv().confirmLabel}</span>
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardIconBtn}
                    aria-label="Cancel explorer placement"
                    onClick={() => tileOv().onCancel()}
                  >
                    <X size={15} />
                  </button>
                </>
              )}
            </Show>
          </div>
        )}
      </Show>

      {/* Quiet floating zoom controls */}
      <div class={styles.boardZoomHud} aria-label="Board camera controls">
        <button
          type="button"
          class={styles.hudIconBtn}
          title="Zoom in"
          aria-label="Zoom in"
          onClick={() => {
            const el = svgEl();
            if (!el) return;
            const r = el.getBoundingClientRect();
            zoomAtClientPoint(r.left + r.width / 2, r.top + r.height / 2, 1.25);
          }}
        >
          +
        </button>
        <span class={styles.zoomReadout}>{Math.round(zoom() * 100)}%</span>
        <button
          type="button"
          class={styles.hudIconBtn}
          title="Zoom out"
          aria-label="Zoom out"
          onClick={() => {
            const el = svgEl();
            if (!el) return;
            const r = el.getBoundingClientRect();
            zoomAtClientPoint(r.left + r.width / 2, r.top + r.height / 2, 1 / 1.25);
          }}
        >
          &minus;
        </button>
        <button
          type="button"
          class={styles.hudFitBtn}
          title="Fit board in view"
          onClick={() => fitBoard(1.4)}
        >
          Fit
        </button>
      </div>
    </div>
  );
}
