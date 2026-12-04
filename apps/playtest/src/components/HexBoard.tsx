import { createEffect, createMemo, createSignal, For, Show } from 'solid-js';
import {
  ALL_EDGES,
  coordKey,
  getCoordsWithinRadius,
  getEffectivePlaymatRadius,
  getPlaymatRimFeatures,
  getTileVisualAnchor,
  hexToPixel,
  neighborCoord,
  POWER_META,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameState,
  type HexCoord,
  type PlacedCard,
  type TilePos,
  tilePosEqual,
} from '@labyrinth-life/engine';
import { CARD_INNER_R, CARD_OUTER_R, OUTER_HEX_PATH } from '../cardGeometry';
import { CardSvgGroup } from './CardSvg';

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

export type HexBoardProps = {
  readonly state: GameState;
  readonly placementSlots: readonly HexCoord[];
  readonly previews: readonly PlacementPreview[];
  readonly onSelectSlot: (coord: HexCoord) => void;
  readonly targetableCardKeys: ReadonlySet<CoordKey>;
  readonly selectedCardKeys: ReadonlySet<CoordKey>;
  readonly dimmedCardKeys: ReadonlySet<CoordKey>;
  readonly onSelectBoardCard: (key: CoordKey) => void;
  readonly tileHighlights: readonly TileHighlight[];
  readonly selectedExplorerStart: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly goalPowerFilter?: readonly [string, string] | null;
};

// Adjacent cards sit flush along their outer borders (center-to-center distance = OUTER_R * sqrt(3))
const HEX_GRID_R = CARD_OUTER_R;

// All 8 canonical bold power colors in OKLCH rainbow order (from seedCardColors.ts via POWER_META).
// Across the 24 rim features (18 U-turn loops + 6 corner nexus portals), each of the 8 colors
// appears EXACTLY 3 times with 120° 3-fold rotational symmetry:
// - 0: coral (3-way corner nexus N ↔ SE ↔ SW)
// - 1, 2, 3: orange, gold, green (side U-turn loops × 3)
// - 4: aqua (3-way corner nexus NE ↔ S ↔ NW)
// - 5, 6, 7: blue, orchid, rose (side U-turn loops × 3)
const PLAYMAT_BOLD_COLORS = [
  POWER_META.charm.hex, // 0: coral
  POWER_META.brawn.hex, // 1: orange
  POWER_META.creativity.hex, // 2: gold
  POWER_META.greed.hex, // 3: green
  POWER_META.gusto.hex, // 4: aqua
  POWER_META.command.hex, // 5: blue
  POWER_META.faith.hex, // 6: orchid
  POWER_META.lust.hex, // 7: rose
] as const;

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
  let capturedPointerId: number | null = null;

  const boardKeys = createMemo(() => Object.keys(props.state.board) as CoordKey[]);
  const placedCards = createMemo(() => Object.values(props.state.board));
  const playmatRadius = createMemo(() => getEffectivePlaymatRadius(props.state.ruleset));
  const playmatRim = createMemo(() => {
    const r = playmatRadius();
    return r !== null ? getPlaymatRimFeatures(r) : null;
  });

  const fitBoard = (maxZoom = 1.5) => {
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
      setPan({ x: 0, y: 0 });
      setZoom(0.95);
      return;
    }

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const margin = pmRadius !== null ? 1.5 : 1.15;
    for (const c of coords) {
      const [px, py] = hexToPixel(c, HEX_GRID_R);
      minX = Math.min(minX, px - HEX_GRID_R * margin);
      maxX = Math.max(maxX, px + HEX_GRID_R * margin);
      minY = Math.min(minY, py - HEX_GRID_R * margin);
      maxY = Math.max(maxY, py + HEX_GRID_R * margin);
    }

    const worldW = Math.max(260, maxX - minX);
    const worldH = Math.max(240, maxY - minY);
    const pad = 0.88;
    const nextZoom = Math.min(
      maxZoom,
      Math.max(0.22, Math.min((rect.width * pad) / worldW, (rect.height * pad) / worldH)),
    );
    const midX = (minX + maxX) / 2;
    const midY = (minY + maxY) / 2;
    setZoom(nextZoom);
    setPan({ x: -midX * nextZoom, y: -midY * nextZoom });
  };

  // Auto-fit on initial mount/new game (including Infinite Play Mat), first card, and setup completion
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
        queueMicrotask(() => fitBoard(pm !== null ? 1.0 : 1.22));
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
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomAtClientPoint(e.clientX, e.clientY, factor);
  };

  const handlePointerDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    movedDistance = 0;

    if (pointers.size === 1) {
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
      const el = svgEl();
      if (el) {
        try {
          el.setPointerCapture(e.pointerId);
          capturedPointerId = e.pointerId;
        } catch {
          // ignore if pointer cannot be captured
        }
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
        if (capturedPointerId === null) {
          const el = svgEl();
          if (el) {
            try {
              el.setPointerCapture(e.pointerId);
              capturedPointerId = e.pointerId;
            } catch {
              // ignore
            }
          }
          setIsDragging(true);
        }
        setPan({ x: dragStart.panX + dx, y: dragStart.panY + dy });
      }
    }
  };

  const handlePointerUp = (e: PointerEvent) => {
    pointers.delete(e.pointerId);
    if (capturedPointerId === e.pointerId) {
      const el = svgEl();
      if (el && el.hasPointerCapture(e.pointerId)) {
        el.releasePointerCapture(e.pointerId);
      }
      capturedPointerId = null;
    }
    if (pointers.size < 2) pinchStart = null;
    if (pointers.size === 0) {
      dragStart = null;
      setIsDragging(false);
    }
  };

  // Background hex grid:
  // - Infinite Play Mat: exact 37-hex radius-3 mat
  // - Standard open table: starts as a 7-hex flower (center + 6 neighbors) and expands 1 ring around placed cards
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

  // Group explorers sharing the exact same gray tile using a FIXED tile-local perpendicular axis
  // (independent of each explorer's facing, so opposite-facing explorers don't cancel out and stack!)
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
      }
    >();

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
      // Use canonical 'out' angle for sibling spread so two explorers facing opposite directions separate cleanly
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
      });
    }
    return map;
  });

  // Render active player LAST so their token & halo always stay clearly visible on top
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
          {/* Infinite Play Mat perimeter connector loops (18) & opposite-axis warp portals (3 pairs) — rendered UNDER opaque hexes */}
          <Show when={playmatRim()}>
            {(rim) => (
              <g class="playmat-rim-layer" pointer-events="none">
                <For each={rim().loops.map((l) => l.id)}>
                  {(id) => {
                    const loop = () => rim().loops.find((l) => l.id === id)!;
                    const pathD = () => {
                      const l = loop();
                      const [ax, ay] = edgeMidpoint(l.coordA, l.edgeA);
                      const [bx, by] = edgeMidpoint(l.coordB, l.edgeB);
                      const [nax, nay] = edgeOutNormal(l.edgeA);
                      const [nbx, nby] = edgeOutNormal(l.edgeB);
                      // Exact 120° circular arc of radius HEX_GRID_R / 2 centered at the shared outer vertex,
                      // perpendicular to both hex edges, with 8px stems tucked cleanly under the opaque hex cells.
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
                        class="playmat-rim-loop"
                      />
                    );
                  }}
                </For>

                <For each={rim().axisPortals.map((p) => p.id)}>
                  {(id) => {
                    const portal = () => rim().axisPortals.find((p) => p.id === id)!;
                    const color = () => PLAYMAT_BOLD_COLORS[portal().colorIndex];
                    const pts = () => {
                      const p = portal();
                      const [mx, my] = edgeMidpoint(p.coord, p.edge);
                      const [nx, ny] = edgeOutNormal(p.edge);
                      const tuck = 8;
                      const len = HEX_GRID_R * 0.44;
                      return {
                        x1: mx - nx * tuck,
                        y1: my - ny * tuck,
                        x2: mx + nx * len,
                        y2: my + ny * len,
                      };
                    };
                    return (
                      <g class="playmat-axis-portal">
                        <line
                          x1={pts().x1.toFixed(2)}
                          y1={pts().y1.toFixed(2)}
                          x2={pts().x2.toFixed(2)}
                          y2={pts().y2.toFixed(2)}
                          stroke={color()}
                          stroke-width="14"
                          stroke-linecap="round"
                        />
                        <circle
                          cx={pts().x2.toFixed(2)}
                          cy={pts().y2.toFixed(2)}
                          r="16"
                          fill={color()}
                        />
                        <circle
                          cx={pts().x2.toFixed(2)}
                          cy={pts().y2.toFixed(2)}
                          r="5.5"
                          fill="#ffffff"
                        />
                      </g>
                    );
                  }}
                </For>
              </g>
            )}
          </Show>

          {/* Background hex grid (7-hex flower expanding with board, or 37-hex Infinite Play Mat) */}
          <g class="bg-hex-grid" pointer-events="none">
            <For each={bgGridKeys()}>
              {(key) => {
                const [px, py] = hexToPixel(parseCoordKey(key), HEX_GRID_R);
                return (
                  <g transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}>
                    <path
                      d={OUTER_HEX_PATH}
                      class={playmatRadius() !== null ? 'playmat-hex-cell' : 'bg-hex-cell'}
                    />
                    <Show when={playmatRadius() !== null}>
                      <circle r="5" class="playmat-center-dot" />
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Snapping placement slot ghosts */}
          <g class="placement-slots">
            <For each={placementSlotKeys()}>
              {(key) => {
                const coord = parseCoordKey(key);
                const [px, py] = hexToPixel(coord, HEX_GRID_R);
                const isPreviewHere = () =>
                  props.previews.some((p) => p.coord.q === coord.q && p.coord.r === coord.r);
                return (
                  <g
                    transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
                    class={`snap-slot${isPreviewHere() ? ' is-selected' : ''}`}
                    role="button"
                    aria-label={`Place card at (${coord.q}, ${coord.r})`}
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

          {/* Placed cards (keyed by primitive CoordKey for stable SVG DOM) */}
          <g class="board-cards">
            <For each={boardKeys()}>
              {(key) => {
                const [px, py] = hexToPixel(parseCoordKey(key), HEX_GRID_R);
                const placed = () => props.state.board[key];
                return (
                  <Show when={placed()}>
                    {(p) => {
                      const def = () => props.state.cardsById[p().cardId]!;
                      const isTargetable = () => props.targetableCardKeys.has(key);
                      const roleText = () => def().roleName.replace(/\s+/g, ' ').trim();
                      return (
                        <g transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}>
                          <CardSvgGroup
                            card={def()}
                            rotation={p().rotation}
                            clipId={`board-card-${key.replace(',', '_')}`}
                            highlight={cardHighlightFor(p())}
                            dimmed={props.dimmedCardKeys.has(key)}
                            stackCount={p().underStack.length}
                            ariaLabel={`Select board card at (${p().coord.q}, ${p().coord.r}): ${roleText()}`}
                            onClick={
                              isTargetable()
                                ? () => {
                                    if (movedDistance > 6) return;
                                    props.onSelectBoardCard(key);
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

          {/* Live snapped card preview(s) before confirming placement, rotation, exchange, or swap */}
          <g class="preview-cards" pointer-events="none">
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
                            card={def()}
                            rotation={p().rotation}
                            clipId={`preview-card-${idx}`}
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

          {/* Clickable tile highlights (setup-explorer, fork branches, dead-end/void, STEALTH targets) */}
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
                    role="button"
                    aria-label={`Tile ${hl.pos.cardKey} edge ${hl.pos.worldEdge} ${hl.pos.portal}`}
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

          {/* Preview arrow for explorer starting placement / STEALTH arrival */}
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

          {/* Directional SVG Explorer tokens (keyed by primitive player ID) */}
          <g class="explorers-layer" pointer-events="none">
            <For each={orderedExplorerIds()}>
              {(playerId) => {
                const geom = () => explorerGeometryById().get(playerId);
                return (
                  <Show when={geom()}>
                    {(g) => (
                      <g
                        transform={`translate(${g().x.toFixed(2)} ${g().y.toFixed(2)})`}
                        class={`explorer-token${g().isActive ? ' is-active' : ''}`}
                      >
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
                            points="14,0 -10,-9.5 -5.5,0 -10,9.5"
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
        <button
          type="button"
          class="hud-fit-btn"
          title="Fit board in view"
          onClick={() => fitBoard(1.5)}
        >
          Fit
        </button>
      </div>
    </div>
  );
}
