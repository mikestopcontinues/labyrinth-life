import { createEffect, createMemo, createSignal, For, Show } from 'solid-js';
import {
  coordKey,
  getAllBoardTiles,
  getTileVisualAnchor,
  hexToPixel,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameState,
  type HexCoord,
  type PlacedCard,
  type Portal,
  type TilePos,
  tilePosEqual,
} from '@labyrinth-life/engine';
import { CARD_INNER_R, CARD_OUTER_R, OUTER_HEX_PATH, SQRT3 } from '../cardGeometry';
import { CardSvgGroup } from './CardSvg';

export type PlacementPreview = {
  readonly cardId: number;
  readonly coord: HexCoord;
  readonly rotation: EdgeIdx;
};

export type TileHighlight = {
  readonly pos: TilePos;
  readonly kind: 'branch' | 'stealth' | 'explorer-start' | 'next-step';
  readonly label?: string;
  readonly onSelect: () => void;
};

export type HexBoardProps = {
  readonly state: GameState;
  readonly placementSlots: readonly HexCoord[];
  readonly preview: PlacementPreview | null;
  readonly onSelectSlot: (coord: HexCoord) => void;
  readonly targetableCardKeys: ReadonlySet<CoordKey>;
  readonly selectedCardKeys: ReadonlySet<CoordKey>;
  readonly onSelectBoardCard: (key: CoordKey) => void;
  readonly tileHighlights: readonly TileHighlight[];
  readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly goalPowerFilter?: readonly [string, string] | null;
};

// Adjacent cards sit flush along their outer borders (center-to-center distance = OUTER_R * sqrt(3))
const HEX_GRID_R = CARD_OUTER_R;

export function HexBoard(props: HexBoardProps) {
  const [svgEl, setSvgEl] = createSignal<SVGSVGElement | null>(null);

  const [pan, setPan] = createSignal({ x: 0, y: 0 });
  const [zoom, setZoom] = createSignal(0.85);
  const [viewport, setViewport] = createSignal({ w: 960, h: 640 });
  const [isDragging, setIsDragging] = createSignal(false);

  createEffect(
    () => svgEl(),
    (el) => {
      if (!el) return;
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

  const placedCards = createMemo(() => Object.values(props.state.board));

  const fitBoard = () => {
    const el = svgEl();
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const coords: HexCoord[] = [...placedCards().map((c) => c.coord), ...props.placementSlots];
    if (coords.length === 0) {
      setPan({ x: 0, y: 0 });
      setZoom(0.95);
      return;
    }

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const c of coords) {
      const [px, py] = hexToPixel(c, HEX_GRID_R);
      minX = Math.min(minX, px - HEX_GRID_R * 1.15);
      maxX = Math.max(maxX, px + HEX_GRID_R * 1.15);
      minY = Math.min(minY, py - HEX_GRID_R * 1.05);
      maxY = Math.max(maxY, py + HEX_GRID_R * 1.05);
    }

    const worldW = Math.max(260, maxX - minX);
    const worldH = Math.max(240, maxY - minY);
    const pad = 0.86;
    const nextZoom = Math.min(
      1.6,
      Math.max(0.22, Math.min((rect.width * pad) / worldW, (rect.height * pad) / worldH)),
    );
    const midX = (minX + maxX) / 2;
    const midY = (minY + maxY) / 2;
    setZoom(nextZoom);
    setPan({ x: -midX * nextZoom, y: -midY * nextZoom });
  };

  // Auto-fit once when board first gets its initial card
  let lastCardCount = 0;
  createEffect(
    () => placedCards().length,
    (count) => {
      if (count > 0 && lastCardCount === 0) {
        queueMicrotask(fitBoard);
      }
      lastCardCount = count;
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
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomAtClientPoint(e.clientX, e.clientY, factor);
  };

  const handlePointerDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    movedDistance = 0;

    if (pointers.size === 1) {
      const curr = pan();
      dragStart = { x: e.clientX, y: e.clientY, panX: curr.x, panY: curr.y };
      pinchStart = null;
      setIsDragging(true);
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
      setPan({ x: dragStart.panX + dx, y: dragStart.panY + dy });
    }
  };

  const handlePointerUp = (e: PointerEvent) => {
    pointers.delete(e.pointerId);
    if (pointers.size < 2) pinchStart = null;
    if (pointers.size === 0) {
      dragStart = null;
      setIsDragging(false);
    }
  };

  // Subtle background hex grid rings around current board bounds
  const bgGridCoords = createMemo(() => {
    const set = new Map<CoordKey, HexCoord>();
    const placed = placedCards();
    const minQ = placed.length ? Math.min(...placed.map((p) => p.coord.q)) - 3 : -4;
    const maxQ = placed.length ? Math.max(...placed.map((p) => p.coord.q)) + 3 : 4;
    const minR = placed.length ? Math.min(...placed.map((p) => p.coord.r)) - 3 : -4;
    const maxR = placed.length ? Math.max(...placed.map((p) => p.coord.r)) + 3 : 4;
    for (let q = minQ; q <= maxQ; q++) {
      for (let r = minR; r <= maxR; r++) {
        set.set(`${q},${r}`, { q, r });
      }
    }
    return Array.from(set.values());
  });

  // Group explorers sharing the exact same gray tile so they offset slightly instead of stacking blindly
  const explorerRenderList = createMemo(() => {
    const groups = new Map<string, number[]>();
    for (const p of props.state.players) {
      if (!p.explorer) continue;
      const k = `${p.explorer.pos.cardKey}:${p.explorer.pos.worldEdge}:${p.explorer.pos.portal}`;
      const list = groups.get(k) ?? [];
      list.push(p.id);
      groups.set(k, list);
    }

    return props.state.players
      .filter((p) => p.explorer !== null)
      .map((p) => {
        const exp = p.explorer!;
        const placed = props.state.board[exp.pos.cardKey];
        const [cx, cy] = placed ? hexToPixel(placed.coord, HEX_GRID_R) : [0, 0];
        const anchor = getTileVisualAnchor(
          exp.pos.worldEdge,
          exp.pos.portal,
          exp.facing,
          CARD_INNER_R,
        );
        const k = `${exp.pos.cardKey}:${exp.pos.worldEdge}:${exp.pos.portal}`;
        const siblings = groups.get(k) ?? [p.id];
        const idx = siblings.indexOf(p.id);
        const offset = siblings.length > 1 ? (idx - (siblings.length - 1) / 2) * 11 : 0;
        const perpRad = ((anchor.angleDeg + 90) * Math.PI) / 180;

        return {
          player: p,
          x: cx + anchor.x + Math.cos(perpRad) * offset,
          y: cy + anchor.y + Math.sin(perpRad) * offset,
          angleDeg: anchor.angleDeg,
          isActive: p.id === props.state.activePlayerIndex,
        };
      });
  });

  const getTileWorldPos = (pos: TilePos, facing: Facing = 'out') => {
    const placed = props.state.board[pos.cardKey];
    if (!placed) return { x: 0, y: 0, angleDeg: 0 };
    const [cx, cy] = hexToPixel(placed.coord, HEX_GRID_R);
    const a = getTileVisualAnchor(pos.worldEdge, pos.portal, facing, CARD_INNER_R);
    return { x: cx + a.x, y: cy + a.y, angleDeg: a.angleDeg };
  };

  const cardHighlightFor = (placed: PlacedCard): 'selected' | 'target' | 'goal-match' | null => {
    const key = coordKey(placed.coord);
    if (props.selectedCardKeys.has(key)) return 'selected';
    if (props.targetableCardKeys.has(key)) return 'target';
    const filter = props.goalPowerFilter;
    if (filter) {
      const def = props.state.cardsById[placed.cardId]!;
      if (def.powers.includes(filter[0] as never) || def.powers.includes(filter[1] as never)) {
        return 'goal-match';
      }
    }
    return null;
  };

  // Expose helper to silence unused import warning if needed
  void getAllBoardTiles;
  void SQRT3;

  return (
    <div class="board-shell">
      <svg
        ref={(el) => setSvgEl(el)}
        class={`board-svg${isDragging() ? ' is-dragging' : ''}`}
        onWheel={handleWheel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
      >
        <g
          transform={`translate(${(viewport().w / 2 + pan().x).toFixed(2)} ${(viewport().h / 2 + pan().y).toFixed(2)}) scale(${zoom().toFixed(4)})`}
        >
          {/* Subtle infinite hex grid background */}
          <g class="bg-hex-grid" pointer-events="none">
            <For each={bgGridCoords()}>
              {(c) => {
                const [px, py] = hexToPixel(c, HEX_GRID_R);
                return (
                  <g transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}>
                    <path d={OUTER_HEX_PATH} class="bg-hex-cell" />
                  </g>
                );
              }}
            </For>
          </g>

          {/* Snapping placement slot ghosts */}
          <g class="placement-slots">
            <For each={props.placementSlots}>
              {(coord) => {
                const [px, py] = hexToPixel(coord, HEX_GRID_R);
                const isPreviewHere = () =>
                  props.preview !== null &&
                  props.preview.coord.q === coord.q &&
                  props.preview.coord.r === coord.r;
                return (
                  <g
                    transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                    class={`snap-slot${isPreviewHere() ? ' is-selected' : ''}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (movedDistance > 6) return;
                      props.onSelectSlot(coord);
                    }}
                  >
                    <path d={OUTER_HEX_PATH} class="snap-slot-hex" />
                    <Show when={!isPreviewHere()}>
                      <text
                        x="0"
                        y="2"
                        text-anchor="middle"
                        dominant-baseline="middle"
                        class="snap-slot-label"
                      >
                        +
                      </text>
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Placed cards */}
          <g class="board-cards">
            <For each={placedCards()}>
              {(placed) => {
                const [px, py] = hexToPixel(placed.coord, HEX_GRID_R);
                const key = coordKey(placed.coord);
                const def = () => props.state.cardsById[placed.cardId]!;
                return (
                  <g transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}>
                    <CardSvgGroup
                      card={def()}
                      rotation={placed.rotation}
                      clipId={`board-card-${placed.cardId}-${key.replace(',', '_')}`}
                      highlight={cardHighlightFor(placed)}
                      stackCount={placed.underStack.length}
                      onClick={() => {
                        if (movedDistance > 6) return;
                        if (props.targetableCardKeys.has(key)) {
                          props.onSelectBoardCard(key);
                        }
                      }}
                    />
                  </g>
                );
              }}
            </For>
          </g>

          {/* Live snapped card preview before confirming placement */}
          <Show when={props.preview}>
            {(prev) => {
              const pos = () => hexToPixel(prev().coord, HEX_GRID_R);
              const def = () => props.state.cardsById[prev().cardId]!;
              return (
                <g
                  transform={`translate(${pos()[0].toFixed(2)} ${pos()[1].toFixed(2)})`}
                  pointer-events="none"
                >
                  <CardSvgGroup
                    card={def()}
                    rotation={prev().rotation}
                    clipId={`preview-card-${prev().cardId}`}
                    ghost={true}
                    highlight="selected"
                  />
                </g>
              );
            }}
          </Show>

          {/* Clickable tile highlights (setup-explorer, fork branches, STEALTH targets) */}
          <g class="tile-highlights">
            <For each={props.tileHighlights}>
              {(hl) => {
                const pt = () => getTileWorldPos(hl.pos);
                const isSelectedStart = () =>
                  props.selectedExplorerStart !== null &&
                  tilePosEqual(props.selectedExplorerStart.pos, hl.pos);
                return (
                  <g
                    transform={`translate(${pt().x.toFixed(2)} ${pt().y.toFixed(2)})`}
                    class={`tile-target target-${hl.kind}${isSelectedStart() ? ' is-selected' : ''}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (movedDistance > 6) return;
                      hl.onSelect();
                    }}
                  >
                    <circle r={hl.kind === 'explorer-start' ? 9.5 : 13} class="tile-target-ring" />
                    <Show when={hl.label}>
                      <text
                        x="0"
                        y="0.5"
                        text-anchor="middle"
                        dominant-baseline="middle"
                        class="tile-target-text"
                      >
                        {hl.label}
                      </text>
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Preview arrow for explorer starting placement */}
          <Show when={props.selectedExplorerStart}>
            {(sel) => {
              const pt = () => getTileWorldPos(sel().pos, sel().facing);
              const acting = () =>
                props.state.players[
                  props.state.phase.kind === 'setup-explorer'
                    ? props.state.phase.playerIndex
                    : props.state.activePlayerIndex
                ];
              return (
                <g
                  transform={`translate(${pt().x.toFixed(2)} ${pt().y.toFixed(2)}) rotate(${pt().angleDeg})`}
                  pointer-events="none"
                >
                  <polygon
                    points="15,0 -9,-9 -5,0 -9,9"
                    fill={acting()?.color ?? '#18181b'}
                    stroke="#ffffff"
                    stroke-width="2.5"
                    stroke-linejoin="round"
                    opacity="0.92"
                  />
                </g>
              );
            }}
          </Show>

          {/* Directional SVG Explorer tokens */}
          <g class="explorers-layer" pointer-events="none">
            <For each={explorerRenderList()}>
              {(item) => (
                <g
                  transform={`translate(${item.x.toFixed(2)} ${item.y.toFixed(2)})`}
                  class={`explorer-token${item.isActive ? ' is-active' : ''}`}
                >
                  <Show when={item.isActive}>
                    <circle
                      r="17"
                      fill="none"
                      stroke={item.player.color}
                      stroke-width="2.4"
                      opacity="0.55"
                    />
                  </Show>
                  <g transform={`rotate(${item.angleDeg})`}>
                    <polygon
                      points="14,0 -10,-9.5 -5.5,0 -10,9.5"
                      fill={item.player.color}
                      stroke="#ffffff"
                      stroke-width="2.4"
                      stroke-linejoin="round"
                    />
                  </g>
                </g>
              )}
            </For>
          </g>
        </g>
      </svg>

      {/* Google Maps-style floating zoom controls */}
      <div class="board-zoom-hud">
        <button
          type="button"
          class="hud-icon-btn"
          title="Zoom in"
          onClick={() => {
            const el = svgEl();
            if (!el) return;
            const r = el.getBoundingClientRect();
            zoomAtClientPoint(r.left + r.width / 2, r.top + r.height / 2, 1.25);
          }}
        >
          +
        </button>
        <span class="zoom-readout">{Math.round(zoom() * 100)}%</span>
        <button
          type="button"
          class="hud-icon-btn"
          title="Zoom out"
          onClick={() => {
            const el = svgEl();
            if (!el) return;
            const r = el.getBoundingClientRect();
            zoomAtClientPoint(r.left + r.width / 2, r.top + r.height / 2, 1 / 1.25);
          }}
        >
          &minus;
        </button>
        <button type="button" class="hud-fit-btn" title="Fit board in view" onClick={fitBoard}>
          Fit
        </button>
      </div>
    </div>
  );
}
