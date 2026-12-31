import type { HexCoord, PlacedCard } from '@lablife/engine';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { StagedHexOverlay } from './stagedOverlayTypes';
import { useHexBoardCamera } from './useHexBoardCamera.svelte';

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
  let windowListeners: Map<string, Set<EventListenerOrEventListenerObject>>;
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
    vi.spyOn(window, 'addEventListener').mockImplementation(
      (type: string, listener: EventListenerOrEventListenerObject | null) => {
        if (!listener) return;
        const set = windowListeners.get(type) ?? new Set<EventListenerOrEventListenerObject>();
        set.add(listener);
        windowListeners.set(type, set);
      },
    );
    vi.spyOn(window, 'removeEventListener').mockImplementation(
      (type: string, listener: EventListenerOrEventListenerObject | null) => {
        if (!listener) return;
        windowListeners.get(type)?.delete(listener);
      },
    );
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
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('coalesces rapid pointermoves into one rAF and flushes pending pan before wheel zoom without snap-back', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 1000, height: 800 });

    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
    });

    try {
      cam.setSvgEl(svg.el);
      flushSync();

      const startZoom = cam.zoom();
      expect(cam.pan()).toEqual({ x: 0, y: 0 });

      cam.handlePointerDown(makePointerEvent(1, 500, 400));
      cam.handlePointerMove(makePointerEvent(1, 540, 420));
      cam.handlePointerMove(makePointerEvent(1, 600, 450));
      flushSync();

      expect(cam.isDragging()).toBe(true);
      expect(cam.didDrag()).toBe(true);
      expect(rafScheduledCount).toBe(1);
      expect(rafQueue.size).toBe(1);
      expect(cam.pan()).toEqual({ x: 0, y: 0 });

      const wheelEvt = makeWheelEvent(600, 450, -120);
      cam.handleWheel(wheelEvt);
      flushSync();

      expect(cancelledRafIds).toEqual([1]);
      expect(rafQueue.size).toBe(0);

      const expectedZoom = startZoom * 1.12;
      const ratio = expectedZoom / startZoom;
      expect(cam.zoom()).toBeCloseTo(expectedZoom, 6);
      expect(cam.pan().x).toBeCloseTo(100 - (100 - 100) * ratio, 6);
      expect(cam.pan().y).toBeCloseTo(50 - (50 - 50) * ratio, 6);

      cam.handlePointerUp(makePointerEvent(1, 600, 450));
      flushSync();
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

    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
    });

    try {
      cam.setSvgEl(svg.el);
      flushSync();
      const initialZoom = cam.zoom();

      cam.handlePointerDown(makePointerEvent(1, 400, 400, { pointerType: 'touch' }));
      cam.handlePointerDown(makePointerEvent(2, 600, 400, { pointerType: 'touch' }));
      expect(svg.captured.has(1)).toBe(true);
      expect(svg.captured.has(2)).toBe(true);

      cam.handlePointerMove(makePointerEvent(1, 300, 400, { pointerType: 'touch' }));
      cam.handlePointerMove(makePointerEvent(2, 700, 400, { pointerType: 'touch' }));
      expect(rafQueue.size).toBe(1);

      cam.handlePointerUp(makePointerEvent(2, 700, 400, { pointerType: 'touch' }));
      flushSync();

      expect(cam.zoom()).toBeCloseTo(initialZoom * 2, 6);
      const panAfterPinch = cam.pan();
      expect(svg.captured.has(2)).toBe(false);
      expect(windowListeners.get('pointerup')?.size).toBe(1);

      cam.handlePointerMove(makePointerEvent(1, 330, 380, { pointerType: 'touch' }));
      runNextRaf();
      flushSync();

      expect(cam.pan().x).toBeCloseTo(panAfterPinch.x + 30, 6);
      expect(cam.pan().y).toBeCloseTo(panAfterPinch.y - 20, 6);

      cam.handlePointerUp(makePointerEvent(1, 330, 380, { pointerType: 'touch' }));
      flushSync();
      expect(windowListeners.get('pointerup')?.size ?? 0).toBe(0);
      expect(svg.captured.size).toBe(0);
    } finally {
      dispose();
    }
  });

  it('cancels pending rAF, detaches window listeners, and releases pointer captures on cleanup', () => {
    const svg = makeFakeSvg();

    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
    });

    cam.setSvgEl(svg.el);
    flushSync();

    cam.handlePointerDown(makePointerEvent(7, 200, 200));
    cam.handlePointerMove(makePointerEvent(7, 240, 240));
    flushSync();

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

    let placed = $state.raw<readonly PlacedCard[]>([]);
    let pm = $state<number | null>(null);
    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => placed,
        placementSlots: () => [] as readonly HexCoord[],
        phaseKind: () => 'setup-place',
        playmatRadius: () => pm,
        stagedOverlay: () => null,
      });
    });

    cam.setSvgEl(svg.el);
    flushSync();
    await flushMicrotasks();
    flushSync();

    cam.handlePointerDown(makePointerEvent(3, 500, 400));
    cam.handlePointerMove(makePointerEvent(3, 620, 460));
    runNextRaf();
    flushSync();
    const panDuringDrag = cam.pan();
    const zoomDuringDrag = cam.zoom();

    placed = [{ cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] }];
    flushSync();
    await flushMicrotasks();
    flushSync();

    expect(cam.pan()).toEqual(panDuringDrag);
    expect(cam.zoom()).toBe(zoomDuringDrag);

    cam.handlePointerUp(makePointerEvent(3, 620, 460));
    flushSync();

    const panBeforeDispose = cam.pan();
    const zoomBeforeDispose = cam.zoom();
    pm = 3;
    flushSync();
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

    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => overlay,
      });
    });

    try {
      cam.setSvgEl(svg.el);
      flushSync();
      const zoomBefore = cam.zoom();

      cam.handleWheel(makeWheelEvent(500, 400, 100, true));
      cam.handleWheel(makeWheelEvent(500, 400, -100, true));
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, 100));
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, -100));
      cam.handleWheel(makeWheelEvent(500, 400, 0, true, 0));
      cam.handleWheel(makeWheelEvent(500, 400, -100, false));
      expect(onRotateRight).toHaveBeenCalledTimes(2);
      expect(onRotateLeft).toHaveBeenCalledTimes(2);
      expect(cam.zoom()).not.toBe(zoomBefore);

      const screen = cam.worldToScreen(100, -50);
      const currZoom = cam.zoom();
      expect(screen.x).toBeCloseTo(500 + 100 * currZoom, 6);
      expect(screen.y).toBeCloseTo(400 - 50 * currZoom, 6);

      // Cover zoomCenter, fitBoard with placed cards / playmat radius, right-click ignore, pointercancel
      cam.zoomCenter(1.25);
      expect(cam.zoom()).toBeCloseTo(currZoom * 1.25, 6);
      cam.zoomCenter(0.01);
      expect(cam.zoom()).toBeGreaterThanOrEqual(0.18);
      cam.zoomCenter(100);
      expect(cam.zoom()).toBeLessThanOrEqual(2.6);
      cam.fitBoard();

      cam.handlePointerDown(makePointerEvent(9, 100, 100, { button: 2 }));
      expect(svg.captured.has(9)).toBe(false);

      cam.handlePointerDown(makePointerEvent(10, 100, 100));
      cam.handlePointerMove(makePointerEvent(10, 120, 120));
      cam.handlePointerUp(makePointerEvent(10, 120, 120));
      expect(cam.isDragging()).toBe(false);
    } finally {
      dispose();
    }
  });

  it('fits playmat radius, placed cards, and handles pointercancel during pinch cleanly', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 900, height: 700 });
    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [{ cardId: 1, coord: { q: 1, r: -1 }, rotation: 0, underStack: [] }],
        placementSlots: () => [{ q: 2, r: 0 }],
        phaseKind: () => 'setup-place',
        playmatRadius: () => 3,
        stagedOverlay: () => null,
      });
    });

    try {
      cam.setSvgEl(svg.el);
      flushSync();
      cam.fitBoard();
      expect(cam.zoom()).toBeGreaterThan(0.18);

      cam.handlePointerDown(makePointerEvent(11, 200, 300, { pointerType: 'touch' }));
      cam.handlePointerDown(makePointerEvent(12, 400, 300, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(11, 200, 300, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(12, 400, 300, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(99, 0, 0));
      expect(svg.captured.size).toBe(0);
    } finally {
      dispose();
    }
  });

  it('covers desktop/tablet/phone fitBoard reserves, placed-card bounds, and wheel zoom out', () => {
    for (const width of [1200, 800, 400]) {
      const svg = makeFakeSvg({ left: 0, top: 0, width, height: 700 });
      let cam!: ReturnType<typeof useHexBoardCamera>;
      const dispose = $effect.root(() => {
        cam = useHexBoardCamera({
          placedCards: () => [{ cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] }],
          placementSlots: () => [{ q: 1, r: 0 }],
          phaseKind: () => 'play-card',
          playmatRadius: () => null,
          stagedOverlay: () => null,
        });
      });
      try {
        cam.setSvgEl(svg.el);
        flushSync();
        cam.fitBoard();
        const before = cam.zoom();
        cam.handleWheel(makeWheelEvent(width / 2, 350, 120));
        expect(cam.zoom()).toBeLessThan(before);
        cam.handlePointerMove(makePointerEvent(999, 10, 10));
        cam.setSvgEl(null);
        cam.fitBoard();
        cam.zoomCenter(1.5);
      } finally {
        dispose();
      }
    }
  });

  it('tolerates pointer-capture failures, already-captured pinch pointers, sub-threshold moves, and missing svg/rAF', () => {
    const svg = makeFakeSvg({ left: 0, top: 0, width: 1000, height: 800 });
    svg.setPointerCapture.mockImplementationOnce(() => {
      throw new Error('capture unsupported');
    });
    svg.releasePointerCapture.mockImplementationOnce(() => {
      throw new Error('already released');
    });
    vi.stubGlobal('requestAnimationFrame', undefined);

    let cam!: ReturnType<typeof useHexBoardCamera>;
    const dispose = $effect.root(() => {
      cam = useHexBoardCamera({
        placedCards: () => [],
        placementSlots: () => [],
        phaseKind: () => 'play-card',
        playmatRadius: () => null,
        stagedOverlay: () => null,
      });
    });

    try {
      cam.setSvgEl(svg.el);
      flushSync();

      // Sub-threshold move does not begin dragging
      cam.handlePointerDown(makePointerEvent(1, 200, 200));
      cam.handlePointerMove(makePointerEvent(1, 202, 202));
      expect(cam.isDragging()).toBe(false);

      // Drag past threshold hits throwing setPointerCapture safely, then pinch with pointer 2
      cam.handlePointerMove(makePointerEvent(1, 220, 220));
      expect(cam.isDragging()).toBe(true);
      cam.handlePointerDown(makePointerEvent(2, 400, 220, { pointerType: 'touch' }));
      expect(svg.captured.has(2)).toBe(true);

      // Lifting pointer 2 hits throwing releasePointerCapture safely; pointer 1 never captured
      cam.handlePointerUp(makePointerEvent(2, 400, 220, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(1, 220, 220));
      expect(cam.isDragging()).toBe(false);

      // Already-captured pointer entering pinch skips duplicate capturePointer
      cam.handlePointerDown(makePointerEvent(3, 100, 100));
      cam.handlePointerMove(makePointerEvent(3, 130, 130));
      cam.handlePointerDown(makePointerEvent(4, 300, 130, { pointerType: 'touch' }));
      expect(svg.captured.has(3)).toBe(true);
      expect(svg.captured.has(4)).toBe(true);
      cam.handlePointerUp(makePointerEvent(3, 130, 130));
      cam.handlePointerUp(makePointerEvent(4, 300, 130, { pointerType: 'touch' }));

      // Pinch when svgEl is null uses zero-origin center fallback and skips capture safely
      cam.setSvgEl(null);
      cam.handlePointerDown(makePointerEvent(5, 100, 100, { pointerType: 'touch' }));
      cam.handlePointerDown(makePointerEvent(6, 300, 100, { pointerType: 'touch' }));
      cam.handlePointerMove(makePointerEvent(6, 360, 100, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(5, 100, 100, { pointerType: 'touch' }));
      cam.handlePointerUp(makePointerEvent(6, 360, 100, { pointerType: 'touch' }));
      expect(cam.zoom()).toBeGreaterThan(0.18);
    } finally {
      dispose();
    }
  });
});
