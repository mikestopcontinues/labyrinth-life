import { describe, expect, test } from 'vitest';
import {
  computePowerValueDelta,
  computePowerValueTotals,
  createCanonicalDeck,
  generateCanonicalDeck,
} from './deck';
import {
  flipFacing,
  getAllBoardTiles,
  getCardTiles,
  getPathConnectedNeighbors,
  getStealthShortcuts,
  getTileVisualAnchor,
  isBoardConnectivityValid,
  stepExplorer,
  tilePosEqual,
  tilePosKey,
} from './graph';
import {
  ALL_EDGES,
  ccwEdge,
  coordKey,
  cwEdge,
  getCoordsWithinRadius,
  getPlaymatRimExit,
  getPlaymatRimFeatures,
  hexDistance,
  INFINITE_PLAYMAT_RADIUS,
  hexToPixel,
  localToWorldEdge,
  neighborCoord,
  oppositeEdge,
  parseCoordKey,
  pixelToHex,
  worldToLocalEdge,
} from './hex';
import type { CardDef, CoordKey, PlacedCard, PlaymatRimMode } from './types';

const makeCard = (
  id: number,
  tiles: CardDef['tiles'],
  powers: CardDef['powers'] = ['gusto', 'faith'],
): CardDef => ({
  id,
  roleName: `role ${id}`,
  powers,
  tiles,
  roleSpin: 0,
});

describe('hex geometry and Rust-WASM deck generation', () => {
  test('hex axial math round-trips cleanly', () => {
    const c = { q: 2, r: -1 };
    expect(parseCoordKey(coordKey(c))).toEqual(c);
    expect(oppositeEdge(0)).toBe(3);
    expect(cwEdge(5)).toBe(0);
    expect(ccwEdge(0)).toBe(5);
    expect(worldToLocalEdge(localToWorldEdge(2, 4), 4)).toBe(2);
    expect(hexDistance({ q: 0, r: 0 }, neighborCoord({ q: 0, r: 0 }, 1))).toBe(1);
    expect(getCoordsWithinRadius(1)).toHaveLength(7);

    const [px, py] = hexToPixel(c, 100);
    expect(pixelToHex(px, py, 100)).toEqual(c);
  });

  test('canonical deck has 120 unique cards with maxDelta <= 1 via Rust WASM', () => {
    const generated = generateCanonicalDeck('deck-test-seed');
    const deck = createCanonicalDeck('deck-test-seed');
    expect(deck).toEqual(generated.cards);
    expect(deck).toHaveLength(120);
    expect(new Set(deck.map((c) => c.id)).size).toBe(120);
    expect(generated.powerValueDelta).toBeLessThanOrEqual(1);
    expect(computePowerValueDelta(deck)).toBe(generated.powerValueDelta);
    const totals = computePowerValueTotals(deck);
    expect(Object.keys(totals)).toHaveLength(16);
    for (const card of deck) {
      expect(card.tiles.every((t) => t === 'wall')).toBe(false);
      expect(card.tiles.every((t) => t === 'loop')).toBe(false);
    }
  });
});

describe('gray tile graph and explorer movement via Rust WASM', () => {
  test('steps across sectors, forks, cards, dead-ends, and voids', () => {
    expect(flipFacing('in')).toBe('out');
    expect(flipFacing('out')).toBe('in');
    expect(tilePosKey({ cardKey: '0,0', worldEdge: 0, portal: 'outer' })).toBe('0,0:0:outer');

    const c1 = makeCard(1, ['fork', 'loop', 'west', 'wall', 'east', 'loop']);
    const c2 = makeCard(2, ['wall', 'east', 'loop', 'fork', 'west', 'wall']);
    const c3 = makeCard(3, ['east', 'loop', 'west', 'wall', 'wall', 'wall']);

    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2, 3: c3 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '0,-1': { cardId: 2, coord: { q: 0, r: -1 }, rotation: 0, underStack: [] },
      '1,0': { cardId: 3, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
    };

    expect(getCardTiles(board['0,0']!, cardsById)).toHaveLength(11);
    expect(getAllBoardTiles(board, cardsById).length).toBeGreaterThan(20);
    expect(getPathConnectedNeighbors(board, cardsById, '0,0')).toEqual(['0,-1']);

    const cross = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
      facing: 'out',
    });
    expect(cross.kind).toBe('move');
    if (cross.kind === 'move') {
      expect(cross.enteredCardKey).toBe('0,-1');
      expect(cross.next.pos).toEqual({ cardKey: '0,-1', worldEdge: 3, portal: 'outer' });
      expect(cross.next.facing).toBe('in');
    }

    const choice = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
      facing: 'in',
    });
    expect(choice.kind).toBe('choice');
    if (choice.kind === 'choice') {
      expect(choice.options.map((o) => o.branch)).toEqual(['ccw', 'cw']);
    }

    const radial = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 0, portal: 'cw' },
      facing: 'out',
    });
    expect(radial.kind).toBe('move');
    if (radial.kind === 'move') {
      expect(radial.next).toEqual({
        pos: { cardKey: '0,0', worldEdge: 1, portal: 'ccw' },
        facing: 'in',
      });
    }

    const deadEnd = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 2, portal: 'outer' },
      facing: 'out',
    });
    expect(deadEnd.kind).toBe('dead-end');

    const voidStep = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 4, portal: 'outer' },
      facing: 'out',
    });
    expect(voidStep.kind).toBe('void');

    const anchor = getTileVisualAnchor(0, 'outer', 'out', 100);
    expect(Number.isFinite(anchor.x)).toBe(true);
    expect(Number.isFinite(anchor.y)).toBe(true);
  });

  test('STEALTH traverses same-card and cross-card unmarked white regions', () => {
    const c1 = makeCard(1, ['fork', 'loop', 'west', 'wall', 'east', 'loop']);
    const c2 = makeCard(2, ['wall', 'wall', 'east', 'loop', 'west', 'wall']);
    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '0,1': { cardId: 2, coord: { q: 0, r: 1 }, rotation: 0, underStack: [] },
    };

    const shortcuts = getStealthShortcuts(board, cardsById, {
      cardKey: '0,0',
      worldEdge: 2,
      portal: 'outer',
    });
    expect(shortcuts.length).toBeGreaterThan(2);
    expect(shortcuts.some((s) => s.dest.cardKey === '0,1')).toBe(true);
    expect(
      shortcuts.some((s) =>
        tilePosEqual(s.dest, { cardKey: '0,0', worldEdge: 4, portal: 'outer' }),
      ),
    ).toBe(true);

    const forkShortcuts = getStealthShortcuts(board, cardsById, {
      cardKey: '0,0',
      worldEdge: 0,
      portal: 'ccw',
    });
    expect(forkShortcuts).toHaveLength(0);

    const noRevisit = getStealthShortcuts(
      board,
      cardsById,
      { cardKey: '0,0', worldEdge: 2, portal: 'outer' },
      { stealthMode: 'same-card-only' },
    );
    expect(noRevisit.every((s) => s.dest.cardKey === '0,0')).toBe(true);

    const localTeleport = getStealthShortcuts(
      board,
      cardsById,
      { cardKey: '0,0', worldEdge: 2, portal: 'outer' },
      { stealthMode: 'local-teleport' },
    );
    expect(localTeleport.length).toBeGreaterThan(noRevisit.length);
  });

  test('infinite playmat exposes 37 hexes, 18 rim U-turn loops (6 bold colors × 3), and 6 open corner voids', () => {
    expect(getCoordsWithinRadius(INFINITE_PLAYMAT_RADIUS)).toHaveLength(37);
    const { loops } = getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS);
    expect(loops).toHaveLength(18);

    const colorCounts = new Map<number, number>();
    for (const l of loops) colorCounts.set(l.colorIndex, (colorCounts.get(l.colorIndex) ?? 0) + 1);
    expect(colorCounts.size).toBe(6);
    for (const count of colorCounts.values()) {
      expect(count).toBe(3);
    }

    expect(getPlaymatRimExit({ q: 0, r: -3 }, 0, 3)).toBeNull();

    const loop = getPlaymatRimExit({ q: 0, r: -3 }, 1, 3);
    expect(loop?.kind).toBe('loop');
    if (loop?.kind === 'loop') {
      expect(loop.targetCoord).toEqual({ q: 1, r: -3 });
      expect(loop.targetEdge).toBe(0);
    }

    const c1 = makeCard(1, ['fork', 'fork', 'loop', 'loop', 'loop', 'loop']);
    const c2 = makeCard(2, ['fork', 'loop', 'loop', 'loop', 'loop', 'loop']);
    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,-3': { cardId: 1, coord: { q: 0, r: -3 }, rotation: 0, underStack: [] },
      '1,-3': { cardId: 2, coord: { q: 1, r: -3 }, rotation: 0, underStack: [] },
    };

    const cornerVoid = stepExplorer(
      board,
      cardsById,
      { pos: { cardKey: '0,-3', worldEdge: 0, portal: 'outer' }, facing: 'out' },
      3,
    );
    expect(cornerVoid.kind).toBe('void');

    const rimStep = stepExplorer(
      board,
      cardsById,
      { pos: { cardKey: '0,-3', worldEdge: 1, portal: 'outer' }, facing: 'out' },
      3,
    );
    expect(rimStep.kind).toBe('move');
    if (rimStep.kind === 'move') {
      expect(rimStep.enteredCardKey).toBe('1,-3');
      expect(rimStep.next).toEqual({
        pos: { cardKey: '1,-3', worldEdge: 0, portal: 'outer' },
        facing: 'in',
      });
    }
  });

  test('connectivity validation works cleanly via Rust WASM', () => {
    const c1 = makeCard(1, ['east', 'west', 'wall', 'wall', 'wall', 'wall']);
    const c2 = makeCard(2, ['wall', 'wall', 'wall', 'east', 'west', 'wall']);
    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '0,-1': { cardId: 2, coord: { q: 0, r: -1 }, rotation: 0, underStack: [] },
    };

    expect(isBoardConnectivityValid(board, cardsById, ['0,-1'])).toBe(true);
  });

  test('TS Play Mat rim geometry matches Rust WASM stepExplorer on every outer edge across full18 and half9 rim modes', () => {
    const allCoords = getCoordsWithinRadius(INFINITE_PLAYMAT_RADIUS);
    const forkCard = makeCard(1, ['fork', 'fork', 'fork', 'fork', 'fork', 'fork']);
    const cardsById: Record<number, CardDef> = { 1: forkCard };
    const board: Record<CoordKey, PlacedCard> = {};
    for (const coord of allCoords) {
      board[coordKey(coord)] = { cardId: 1, coord, rotation: 0, underStack: [] };
    }

    const expectedCounts: readonly [PlaymatRimMode, number][] = [
      ['full18-loops', 18],
      ['half9-loops', 9],
    ];

    for (const [mode, expectedLoopCount] of expectedCounts) {
      expect(getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, mode).loops).toHaveLength(
        expectedLoopCount,
      );
      for (const coord of allCoords) {
        if (hexDistance({ q: 0, r: 0 }, coord) !== INFINITE_PLAYMAT_RADIUS) continue;
        for (const edge of ALL_EDGES) {
          const out = neighborCoord(coord, edge);
          if (hexDistance({ q: 0, r: 0 }, out) <= INFINITE_PLAYMAT_RADIUS) continue;
          const tsExit = getPlaymatRimExit(coord, edge, INFINITE_PLAYMAT_RADIUS, mode);
          const wasmStep = stepExplorer(
            board,
            cardsById,
            { pos: { cardKey: coordKey(coord), worldEdge: edge, portal: 'outer' }, facing: 'out' },
            INFINITE_PLAYMAT_RADIUS,
            mode,
          );
          if (tsExit === null) {
            expect(wasmStep.kind).toBe('void');
          } else {
            expect(wasmStep.kind).toBe('move');
            if (wasmStep.kind === 'move') {
              expect(wasmStep.enteredCardKey).toBe(coordKey(tsExit.targetCoord));
              expect(wasmStep.next.pos.worldEdge).toBe(tsExit.targetEdge);
              expect(wasmStep.next.facing).toBe('in');
            }
          }
        }
      }
    }
  });
});
