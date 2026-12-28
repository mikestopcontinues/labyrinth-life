import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import type { HexCoord, PlacedCard } from '@lablife/engine';
import type * as SolidJs from 'solid-js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('solid-js', async () => {
  const testDir = path.dirname(fileURLToPath(import.meta.url));
  const clientSolidUrl = pathToFileURL(
    path.resolve(testDir, '../../node_modules/solid-js/dist/solid.dev.js'),
  ).href;
  return (await import(clientSolidUrl)) as typeof SolidJs;
});

vi.mock('@lablife/ui', async () => await import('@lablife/contract'));

import { createRoot, createSignal, flush } from 'solid-js';
import type { StagedHexOverlay } from './StagedActionToolbar';
import { useHexBoardCamera } from './useHexBoardCamera';

type RafCallback = (ts: number) => void;

class MockResizeObserver {
  static instances: MockResizeObserver[] = [];
  readonly callback: ResizeObserverCallback;
  disconnected = false;

  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    MockResizeObserver.instances.push(this);
  }

  observe(): void {}
  unobserve(): void {}
  disconnect(): void {
    this.disconnected = true;
  }
}

function makeFakeSvg(rect = { left: 0, top: 0, width: 1000, height: 800 }) {
  const captured = new Set<number>();
  const setPointerCapture = vi.fn((id: number) => {
    captured.add(id);
  });
  const releasePointerCapture = vi.fn((id: number) => {
    captured.delete(id);
  });
  const hasPointerCapture = vi.fn((id: number) => captured.has(id));

  const el = {
    getBoundingClientRect: () => ({
      ...rect,
      right: rect.left + rect.width,
      bottom: rect.top + rect.height,
      x: rect.left,
      y: rect.top,
      toJSON: () => ({}),
    }),
    setPointerCapture,
    releasePointerCapture,
    hasPointerCapture,
  } as unknown as SVGSVGElement;

  return { el, captured, setPointerCapture, releasePointerCapture, hasPointerCapture };
}

function makePointerEvent(
  pointerId: number,
  clientX: number,
  clientY: number,
  overrides: Partial<PointerEvent> = {},
): PointerEvent {
  return {
    pointerId,
    clientX,
    clientY,
    button: 0,
    pointerType: 'mouse',
    ...overrides,
  } as PointerEvent;
}

function makeWheelEvent(
  clientX: number,
  clientY: number,
  deltaY: number,
  shiftKey = false,
  deltaX = 0,
): WheelEvent {
  return {
    clientX,
    clientY,
    deltaX,
    deltaY,
    shiftKey,
    preventDefault: vi.fn(),
  } as unknown as WheelEvent;
}

function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe('useHexBoardCamera', () => {
  let windowListeners: Map<string, Set<EventListener>>;
  let rafQueue: Map<number, RafCallback>;
  let nextRafId: number;
  let rafScheduledCount: number;
  let cancelledRafIds: number[];

  const runNextRaf = () => {
    const entries = Array.from(rafQueue.entries());
    rafQueue.clear();
    for (const [, cb] of entries) {
      cb(16);
    }
  };

  beforeEach(() => {
    MockResizeObserver.instances = [];
    windowListeners = new Map();
    rafQueue = new Map();
    nextRafId = 1;
    rafScheduledCount = 0;
    cancelledRafIds = [];

    vi.stubGlobal('ResizeObserver', MockResizeObserver);
    vi.stubGlobal('window', {
      addEventListener: vi.fn((type: string, listener: EventListener) => {
        const set = windowListeners.get(type) ?? new Set<EventListener>();
        set.add(listener);
        windowListeners.set(type, set);
      }),
      removeEventListener: vi.fn((type: string, listener: EventListener) => {
        windowListeners.get(type)?.delete(listener);
      }),
    });
    vi.stubGlobal(
      'requestAnimationFrame',
      vi.fn((cb: RafCallback) => {
        const id = nextRafId++;
        rafScheduledCount += 1;
        rafQueue.set(id, cb);
        return id;
      }),
    );
    vi.stubGlobal(
      'cancelAnimationFrame',
      vi.fn((id: number) => {
        cancelledRafIds.push(id);
        rafQueue.delete(id);
      }),
    );
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('coalesces rapid pointermoves into one rAF and flushes pending pan before wheel zoom without snap-back', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 1000, height: 800 });

    const { cam, dispose } = createRoot((d) => {
      const c = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
      return { cam: c, dispose: d };
    });

    try {
      cam.setSvgEl(svg.el);
      flush();

      const startZoom = cam.zoom();
      expect(cam.pan()).toEqual({ x: 0, y: 0 });

      // Rapid pointerdown -> multiple pointermoves before rAF fires
      cam.handlePointerDown(makePointerEvent(1, 500, 400));
      cam.handlePointerMove(makePointerEvent(1, 540, 420));
      cam.handlePointerMove(makePointerEvent(1, 600, 450));
      flush();

      expect(cam.isDragging()).toBe(true);
      expect(cam.didDrag()).toBe(true);
      expect(rafScheduledCount).toBe(1);
      expect(rafQueue.size).toBe(1);
      // Pending pan has not run rAF yet
      expect(cam.pan()).toEqual({ x: 0, y: 0 });

      // Wheel zoom fires BEFORE rAF executes -> must flush pending pan (100, 50) first!
      const wheelEvt = makeWheelEvent(600, 450, -120);
      cam.handleWheel(wheelEvt);
      flush();

      expect(cancelledRafIds).toEqual([1]);
      expect(rafQueue.size).toBe(0);

      const expectedZoom = startZoom * 1.12;
      const ratio = expectedZoom / startZoom;
      // cx = 600 - 0 - 500 = 100, cy = 450 - 0 - 400 = 50; flushed pan was (100, 50)
      // Since cursor matches pan offset (cx === curr.x, cy === curr.y), pan remains (100, 50)!
      expect(cam.zoom()).toBeCloseTo(expectedZoom, 6);
      expect(cam.pan().x).toBeCloseTo(100 - (100 - 100) * ratio, 6);
      expect(cam.pan().y).toBeCloseTo(50 - (50 - 50) * ratio, 6);

      // Lifting pointer preserves the post-wheel camera and detaches listeners
      cam.handlePointerUp(makePointerEvent(1, 600, 450));
      flush();
      expect(cam.isDragging()).toBe(false);
      expect(windowListeners.get('pointerup')?.size ?? 0).toBe(0);
      expect(windowListeners.get('pointercancel')?.size ?? 0).toBe(0);
      expect(svg.captured.size).toBe(0);
    } finally {
      dispose();
    }
  });

  it('transitions smoothly from 2-finger pinch to 1-finger drag on lift without jumping or snapping back', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 1000, height: 800 });

    const { cam, dispose } = createRoot((d) => {
      const c = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
      return { cam: c, dispose: d };
    });

    try {
      cam.setSvgEl(svg.el);
      flush();
      const initialZoom = cam.zoom();

      // 2-finger pinch centered on viewport center (500, 400), initial dist = 200
      cam.handlePointerDown(makePointerEvent(1, 400, 400, { pointerType: 'touch' }));
      cam.handlePointerDown(makePointerEvent(2, 600, 400, { pointerType: 'touch' }));
      expect(svg.captured.has(1)).toBe(true);
      expect(svg.captured.has(2)).toBe(true);

      // Spread fingers to dist = 400 (2x zoom), midpoint still (500, 400)
      cam.handlePointerMove(makePointerEvent(1, 300, 400, { pointerType: 'touch' }));
      cam.handlePointerMove(makePointerEvent(2, 700, 400, { pointerType: 'touch' }));
      expect(rafQueue.size).toBe(1);

      // Lift finger 2 BEFORE rAF runs -> must flush pinch zoom & re-anchor dragStart to finger 1
      cam.handlePointerUp(makePointerEvent(2, 700, 400, { pointerType: 'touch' }));
      flush();

      expect(cam.zoom()).toBeCloseTo(initialZoom * 2, 6);
      const panAfterPinch = cam.pan();
      expect(svg.captured.has(2)).toBe(false);
      // Window listeners stay attached while finger 1 is still down
      expect(windowListeners.get('pointerup')?.size).toBe(1);

      // Continuing with finger 1 pans smoothly relative to finger 1's lift position (300, 400)
      cam.handlePointerMove(makePointerEvent(1, 330, 380, { pointerType: 'touch' }));
      runNextRaf();
      flush();

      expect(cam.pan().x).toBeCloseTo(panAfterPinch.x + 30, 6);
      expect(cam.pan().y).toBeCloseTo(panAfterPinch.y - 20, 6);

      // Lift final finger -> clears drag state & window listeners
      cam.handlePointerUp(makePointerEvent(1, 330, 380, { pointerType: 'touch' }));
      flush();
      expect(windowListeners.get('pointerup')?.size ?? 0).toBe(0);
      expect(svg.captured.size).toBe(0);
    } finally {
      dispose();
    }
  });

  it('cancels pending rAF, detaches window listeners, and releases pointer captures on cleanup', () => {
    const svg = makeFakeSvg();

    const { cam, dispose } = createRoot((d) => {
      const c = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
      return { cam: c, dispose: d };
    });

    cam.setSvgEl(svg.el);
    flush();

    cam.handlePointerDown(makePointerEvent(7, 200, 200));
    cam.handlePointerMove(makePointerEvent(7, 240, 240));
    flush();

    expect(rafQueue.size).toBe(1);
    expect(windowListeners.get('pointerup')?.size).toBe(1);
    expect(windowListeners.get('pointercancel')?.size).toBe(1);
    expect(svg.captured.has(7)).toBe(true);

    dispose();

    expect(cancelledRafIds).toEqual([1]);
    expect(rafQueue.size).toBe(0);
    expect(windowListeners.get('pointerup')?.size ?? 0).toBe(0);
    expect(windowListeners.get('pointercancel')?.size ?? 0).toBe(0);
    expect(svg.releasePointerCapture).toHaveBeenCalledWith(7);
    expect(svg.captured.size).toBe(0);
    expect(MockResizeObserver.instances[0]?.disconnected).toBe(true);
  });

  it('does not let queued auto-fit microtask stomp on an active pointer gesture or disposed root', async () => {
    const svg = makeFakeSvg();

    const { cam, setPlaced, setPm, dispose } = createRoot((d) => {
      const [placed, setP] = createSignal<readonly PlacedCard[]>([]);
      const [pm, setRadius] = createSignal<number | null>(null);
      const c = useHexBoardCamera({
        placedCards: placed,
        placementSlots: () => [] as readonly HexCoord[],
        phaseKind: () => 'setup-place',
        playmatRadius: pm,
        stagedOverlay: () => null,
      });
      return { cam: c, setPlaced: setP, setPm: setRadius, dispose: d };
    });

    cam.setSvgEl(svg.el);
    flush();
    // Drain initial auto-fit from first effect run
    await flushMicrotasks();
    flush();

    // Drag to a custom camera position and keep pointer held down when first card arrives
    cam.handlePointerDown(makePointerEvent(3, 500, 400));
    cam.handlePointerMove(makePointerEvent(3, 620, 460));
    runNextRaf();
    flush();
    const panDuringDrag = cam.pan();
    const zoomDuringDrag = cam.zoom();

    // Entering first card schedules queueMicrotask(() => fitBoard(...))
    setPlaced([{ cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] }]);
    flush();
    await flushMicrotasks();
    flush();

    // Because pointer 3 is active (pointers.size > 0), fitBoard must NOT stomp the camera
    expect(cam.pan()).toEqual(panDuringDrag);
    expect(cam.zoom()).toBe(zoomDuringDrag);

    cam.handlePointerUp(makePointerEvent(3, 620, 460));
    flush();

    // Switching playmat mode queues a microtask; disposing before it runs must suppress fitBoard
    const panBeforeDispose = cam.pan();
    const zoomBeforeDispose = cam.zoom();
    setPm(3);
    flush();
    dispose();
    await flushMicrotasks();

    expect(cam.pan()).toEqual(panBeforeDispose);
    expect(cam.zoom()).toBe(zoomBeforeDispose);
  });

  it('routes shift+wheel to staged card rotation and maps worldToScreen accurately', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 1000, height: 800 });
    const onRotateRight = vi.fn();
    const onRotateLeft = vi.fn();
    const overlay: StagedHexOverlay = {
      kind: 'card',
      coord: { q: 0, r: 0 },
      canRotate: true,
      confirmLabel: 'Place Card',
      onRotateRight,
      onRotateLeft,
      onConfirm: vi.fn(),
      onCancel: vi.fn(),
    };

    const { cam, dispose } = createRoot((d) => {
      const c = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => overlay,
      });
      return { cam: c, dispose: d };
    });

    try {
      cam.setSvgEl(svg.el);
      flush();
      const zoomBefore = cam.zoom();

      cam.handleWheel(makeWheelEvent(500, 400, 100, true));
      cam.handleWheel(makeWheelEvent(500, 400, -100, true));
      // macOS Shift+wheel emits deltaY === 0 and puts scroll delta into deltaX
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, 100));
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, -100));
      // Zero delta is ignored cleanly
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, 0));
      expect(onRotateRight).toHaveBeenCalledTimes(2);
      expect(onRotateLeft).toHaveBeenCalledTimes(2);
      expect(cam.zoom()).toBe(zoomBefore);

      const screen = cam.worldToScreen(100, -50);
      expect(screen.x).toBeCloseTo(500 + 100 * zoomBefore, 6);
      expect(screen.y).toBeCloseTo(400 - 50 * zoomBefore, 6);
    } finally {
      dispose();
    }
  });
});
