import { getCoordsWithinRadius, hexToPixel, type HexCoord, type PlacedCard } from '@lablife/engine';
import { CARD_OUTER_R } from '@lablife/ui';
import { createEffect, createSignal, onCleanup, type Accessor } from 'solid-js';
import type { StagedHexOverlay } from './StagedActionToolbar';

const HEX_GRID_R = CARD_OUTER_R;

export interface UseHexBoardCameraOptions {
  readonly placedCards: Accessor<readonly PlacedCard[]>;
  readonly placementSlots: Accessor<readonly HexCoord[]>;
  readonly phaseKind: Accessor<string>;
  readonly playmatRadius: Accessor<number | null>;
  readonly stagedOverlay: Accessor<StagedHexOverlay | null | undefined>;
}

export function useHexBoardCamera(options: UseHexBoardCameraOptions) {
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
    centerX: number;
    centerY: number;
  } | null = null;
  let movedDistance = 0;
  let windowPointerListenersAttached = false;
  let disposed = false;
  let moveRafId: number | null = null;
  let pendingCameraUpdate: {
    readonly pan: { readonly x: number; readonly y: number };
    readonly zoom?: number;
  } | null = null;

  const cancelPendingCameraRaf = () => {
    if (moveRafId !== null && typeof cancelAnimationFrame !== 'undefined') {
      cancelAnimationFrame(moveRafId);
    }
    moveRafId = null;
    pendingCameraUpdate = null;
  };

  const flushPendingCameraUpdate = (): {
    readonly pan: { readonly x: number; readonly y: number };
    readonly zoom?: number;
  } | null => {
    if (moveRafId !== null && typeof cancelAnimationFrame !== 'undefined') {
      cancelAnimationFrame(moveRafId);
    }
    moveRafId = null;
    const pending = pendingCameraUpdate;
    if (!pending) return null;
    pendingCameraUpdate = null;
    if (pending.zoom !== undefined) {
      setZoom(pending.zoom);
    }
    setPan(pending.pan);
    return pending;
  };

  const scheduleCameraUpdate = (
    nextPan: { readonly x: number; readonly y: number },
    nextZoom?: number,
  ) => {
    pendingCameraUpdate =
      nextZoom !== undefined ? { pan: nextPan, zoom: nextZoom } : { pan: nextPan };
    if (moveRafId !== null) return;
    if (typeof requestAnimationFrame === 'undefined') {
      flushPendingCameraUpdate();
      return;
    }
    moveRafId = requestAnimationFrame(() => {
      moveRafId = null;
      const pending = pendingCameraUpdate;
      if (!pending) return;
      pendingCameraUpdate = null;
      if (pending.zoom !== undefined) {
        setZoom(pending.zoom);
      }
      setPan(pending.pan);
    });
  };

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

  const fitBoard = (maxZoom = 1.4) => {
    cancelPendingCameraRaf();
    const el = svgEl();
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const pmRadius = options.playmatRadius();
    const placed = options.placedCards();
    const coords: HexCoord[] =
      pmRadius !== null
        ? getCoordsWithinRadius(pmRadius)
        : placed.length > 0
          ? [...placed.map((c) => c.coord), ...options.placementSlots()]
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
    const bottomReserve = rect.width >= 1025 ? 260 : rect.width >= 721 ? 190 : 165;
    const centerBiasY = rect.width >= 1025 ? 74 : rect.width >= 721 ? 48 : 34;
    const usableH = Math.max(240, rect.height - bottomReserve);
    const pad = 0.86;
    const nextZoom = Math.min(
      maxZoom,
      Math.max(0.22, Math.min((rect.width * pad) / worldW, (usableH * pad) / worldH)),
    );
    const midX = (minX + maxX) / 2;
    const midY = (minY + maxY) / 2;
    setZoom(nextZoom);
    setPan({ x: -midX * nextZoom, y: -midY * nextZoom - centerBiasY });
  };

  let lastCardCount = -1;
  let lastPhaseKind = '';
  let lastPlaymat: number | null | undefined = undefined;
  createEffect(
    () => ({
      count: options.placedCards().length,
      phaseKind: options.phaseKind(),
      pm: options.playmatRadius(),
    }),
    ({ count, phaseKind, pm }) => {
      const switchedMode = lastPlaymat !== pm;
      const enteredFirstCard = count > 0 && lastCardCount === 0 && pm === null;
      const finishedSetupPlace =
        lastPhaseKind === 'setup-place' && phaseKind !== 'setup-place' && pm === null;
      if (switchedMode || enteredFirstCard || finishedSetupPlace) {
        queueMicrotask(() => {
          if (disposed || pointers.size > 0) return;
          fitBoard(pm !== null ? 1.0 : 1.18);
        });
      }
      lastCardCount = count;
      lastPhaseKind = phaseKind;
      lastPlaymat = pm;
    },
  );

  const zoomAtClientPoint = (clientX: number, clientY: number, factor: number) => {
    const flushed = flushPendingCameraUpdate();
    const el = svgEl();
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const cx = clientX - rect.left - rect.width / 2;
    const cy = clientY - rect.top - rect.height / 2;
    const oldZoom = flushed?.zoom ?? zoom();
    const nextZoom = Math.min(2.6, Math.max(0.18, oldZoom * factor));
    const ratio = nextZoom / oldZoom;
    const curr = flushed?.pan ?? pan();
    setZoom(nextZoom);
    setPan({
      x: cx - (cx - curr.x) * ratio,
      y: cy - (cy - curr.y) * ratio,
    });
  };

  const zoomCenter = (factor: number) => {
    const el = svgEl();
    if (!el) return;
    const r = el.getBoundingClientRect();
    zoomAtClientPoint(r.left + r.width / 2, r.top + r.height / 2, factor);
  };

  const handleWheel = (e: WheelEvent) => {
    e.preventDefault();
    const overlay = options.stagedOverlay();
    if (overlay?.kind === 'card' && overlay.canRotate && e.shiftKey) {
      const delta = e.deltaY !== 0 ? e.deltaY : e.deltaX;
      if (delta === 0) return;
      if (delta > 0) overlay.onRotateRight?.();
      else overlay.onRotateLeft?.();
      return;
    }
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    zoomAtClientPoint(e.clientX, e.clientY, factor);
  };

  const handlePointerUp = (e: PointerEvent) => {
    if (!pointers.has(e.pointerId) && !capturedPointerIds.has(e.pointerId)) return;
    const flushed = flushPendingCameraUpdate();
    pointers.delete(e.pointerId);
    releasePointer(e.pointerId);

    if (pointers.size < 2) {
      pinchStart = null;
    }

    if (pointers.size === 1) {
      const remaining = pointers.values().next().value;
      if (remaining) {
        const curr = flushed?.pan ?? pan();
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
    disposed = true;
    cancelPendingCameraRaf();
    detachWindowPointerListeners();
    releaseAllCapturedPointers();
    pointers.clear();
  });

  const handlePointerDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    const flushed = flushPendingCameraUpdate();
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    attachWindowPointerListeners();

    if (pointers.size === 1) {
      movedDistance = 0;
      const curr = flushed?.pan ?? pan();
      dragStart = { x: e.clientX, y: e.clientY, panX: curr.x, panY: curr.y };
      pinchStart = null;
    } else if (pointers.size === 2) {
      const el = svgEl();
      const rect = el?.getBoundingClientRect();
      const pts = Array.from(pointers.values());
      const dist = Math.hypot(pts[1]!.x - pts[0]!.x, pts[1]!.y - pts[0]!.y);
      const curr = flushed?.pan ?? pan();
      const midX = (pts[0]!.x + pts[1]!.x) / 2;
      const midY = (pts[0]!.y + pts[1]!.y) / 2;
      pinchStart = {
        dist: Math.max(10, dist),
        zoom: flushed?.zoom ?? zoom(),
        midX,
        midY,
        panX: curr.x,
        panY: curr.y,
        centerX: rect ? midX - rect.left - rect.width / 2 : 0,
        centerY: rect ? midY - rect.top - rect.height / 2 : 0,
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
      const pts = Array.from(pointers.values());
      const dist = Math.hypot(pts[1]!.x - pts[0]!.x, pts[1]!.y - pts[0]!.y);
      const midX = (pts[0]!.x + pts[1]!.x) / 2;
      const midY = (pts[0]!.y + pts[1]!.y) / 2;
      const nextZoom = Math.min(2.6, Math.max(0.18, pinchStart.zoom * (dist / pinchStart.dist)));
      const ratio = nextZoom / pinchStart.zoom;
      movedDistance = 99;
      scheduleCameraUpdate(
        {
          x:
            pinchStart.centerX -
            (pinchStart.centerX - pinchStart.panX) * ratio +
            (midX - pinchStart.midX),
          y:
            pinchStart.centerY -
            (pinchStart.centerY - pinchStart.panY) * ratio +
            (midY - pinchStart.midY),
        },
        nextZoom,
      );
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
        scheduleCameraUpdate({ x: dragStart.panX + dx, y: dragStart.panY + dy });
      }
    }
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

  const didDrag = () => movedDistance > 6;

  return {
    setSvgEl,
    pan,
    zoom,
    viewport,
    isDragging,
    fitBoard,
    zoomCenter,
    worldToScreen,
    didDrag,
    handleWheel,
    handlePointerDown,
    handlePointerMove,
    handlePointerUp,
  };
}
