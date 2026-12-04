import { describe, expect, test } from 'vitest';
import { ALLOWED_TILE_LOOPS, createCanonicalDeck, generateCanonicalDeck } from './deck';
import { computePowerValueDelta } from './deckPairing';
import {
  flipFacing,
  getAllBoardTiles,
  getCandidatePlacementCoords,
  getCardTiles,
  getSectorPortals,
  getStealthShortcuts,
  getTileVisualAnchor,
  hasAnyPathConnectionAt,
  isBoardConnectivityValid,
  isValidTilePos,
  stepExplorer,
  tilePosEqual,
} from './graph';
import {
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
import type { CardDef, CoordKey, PlacedCard } from './types';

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

describe('hex geometry and deck generation', () => {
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

  test('canonical deck has 120 unique cards covering 58 allowed tile loops with maxDelta <= 1', () => {
    expect(ALLOWED_TILE_LOOPS).toHaveLength(58);
    const generated = generateCanonicalDeck('deck-test-seed');
    const deck = createCanonicalDeck('deck-test-seed');
    expect(deck).toEqual(generated.cards);
    expect(deck).toHaveLength(120);
    expect(new Set(deck.map((c) => c.id)).size).toBe(120);
    expect(generated.powerValueDelta).toBeLessThanOrEqual(1);
    expect(computePowerValueDelta(deck)).toBe(generated.powerValueDelta);
    for (const card of deck) {
      expect(card.tiles.every((t) => t === 'wall')).toBe(false);
      expect(card.tiles.every((t) => t === 'loop')).toBe(false);
    }
  });
});

describe('gray tile graph and explorer movement', () => {
  test('enumerates portals, steps across sectors, forks, cards, dead-ends, and voids', () => {
    expect(getSectorPortals('wall')).toEqual([]);
    expect(getSectorPortals('loop')).toEqual(['ccw', 'cw']);
    expect(getSectorPortals('west')).toEqual(['outer', 'ccw']);
    expect(getSectorPortals('east')).toEqual(['outer', 'cw']);
    expect(getSectorPortals('fork')).toEqual(['outer', 'ccw', 'cw']);
    expect(flipFacing('in')).toBe('out');
    expect(flipFacing('out')).toBe('in');

    // Card 1: fork at nn (0), loop at ne (1), west at se (2), wall at ss (3), east at sw (4), loop at nw (5)
    const c1 = makeCard(1, ['fork', 'loop', 'west', 'wall', 'east', 'loop']);
    // Card 2 placed north of Card 1 (0, -1): ss (3) is east -> connects to Card 1 nn!
    const c2 = makeCard(2, ['wall', 'east', 'loop', 'fork', 'west', 'wall']);
    // Card 3 placed southeast of Card 1 (1, 0): nw (5) is wall -> dead-end against Card 1 se!
    const c3 = makeCard(3, ['east', 'loop', 'west', 'wall', 'wall', 'wall']);

    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2, 3: c3 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '0,-1': { cardId: 2, coord: { q: 0, r: -1 }, rotation: 0, underStack: [] },
      '1,0': { cardId: 3, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
    };

    expect(getCardTiles(board['0,0']!, cardsById)).toHaveLength(11);
    expect(getAllBoardTiles(board, cardsById).length).toBeGreaterThan(20);
    expect(
      isValidTilePos(board, cardsById, { cardKey: '0,0', worldEdge: 0, portal: 'outer' }),
    ).toBe(true);
    expect(
      isValidTilePos(board, cardsById, { cardKey: '0,0', worldEdge: 3, portal: 'outer' }),
    ).toBe(false);

    // Stepping out of Card 1 nn -> enters Card 2 ss facing 'in'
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

    // Stepping inward on fork -> 2-way choice (ccw or cw)
    const choice = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 0, portal: 'outer' },
      facing: 'in',
    });
    expect(choice.kind).toBe('choice');
    if (choice.kind === 'choice') {
      expect(choice.options.map((o) => o.branch)).toEqual(['ccw', 'cw']);
    }

    // Stepping across radial cw boundary into loop sector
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

    // Stepping across se (2) outer into Card 3 nw (wall) -> dead-end
    const deadEnd = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 2, portal: 'outer' },
      facing: 'out',
    });
    expect(deadEnd.kind).toBe('dead-end');

    // Stepping across sw (4) outer where no card exists -> void
    const voidStep = stepExplorer(board, cardsById, {
      pos: { cardKey: '0,0', worldEdge: 4, portal: 'outer' },
      facing: 'out',
    });
    expect(voidStep.kind).toBe('void');

    // Visual anchor returns finite numbers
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
      // Placed at ss (0, 1): its nn (0) is 'wall', touching Card 1's ss ('wall')!
      '0,1': { cardId: 2, coord: { q: 0, r: 1 }, rotation: 0, underStack: [] },
    };

    // Explorer on Card 1 se ('west', adjacent to ss 'wall' -> crosses into Card 2 nn 'wall' -> reaches Card 2 tiles!)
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

    // Explorer on fork interior portal (ccw) has no adjacent white space
    const forkShortcuts = getStealthShortcuts(board, cardsById, {
      cardKey: '0,0',
      worldEdge: 0,
      portal: 'ccw',
    });
    expect(forkShortcuts).toHaveLength(0);

    // No-revisit option prevents re-entering starting card through cross-card white space
    const noRevisit = getStealthShortcuts(
      board,
      cardsById,
      { cardKey: '0,0', worldEdge: 2, portal: 'outer' },
      { allowRevisitCard: false },
    );
    expect(noRevisit.every((s) => !s.enteredCardKeys.includes('0,0'))).toBe(true);
  });

  test('infinite playmat exposes 37 hexes, 8 bold colors × 3 across 24 rim features, and 2 triangular 3-way corner nexuses', () => {
    expect(getCoordsWithinRadius(INFINITE_PLAYMAT_RADIUS)).toHaveLength(37);
    const { loops, axisPortals } = getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS);
    expect(loops).toHaveLength(18);
    expect(axisPortals).toHaveLength(6);

    // Every one of the 8 bold colors appears exactly 3 times across the 24 rim features
    const colorCounts = new Map<number, number>();
    for (const l of loops) colorCounts.set(l.colorIndex, (colorCounts.get(l.colorIndex) ?? 0) + 1);
    for (const p of axisPortals) {
      colorCounts.set(p.colorIndex, (colorCounts.get(p.colorIndex) ?? 0) + 1);
    }
    expect(colorCounts.size).toBe(8);
    for (let c = 0; c < 8; c++) {
      expect(colorCounts.get(c)).toBe(3);
    }

    // Corner N (0, -3) edge 0 belongs to coral nexus (N ↔ SE ↔ SW)
    const northNexus = getPlaymatRimExit({ q: 0, r: -3 }, 0, 3);
    expect(northNexus?.kind).toBe('nexus-warp');
    if (northNexus?.kind === 'nexus-warp') {
      expect(northNexus.nexusIndex).toBe(0);
      expect(northNexus.targets).toEqual([
        { coord: { q: -3, r: 3 }, edge: 4 }, // CCW: SW
        { coord: { q: 3, r: 0 }, edge: 2 }, // CW: SE
      ]);
    }

    // Rim edge (0, -3) edge 1 (ne) loops into (1, -3) edge 0 (nn)
    const loop = getPlaymatRimExit({ q: 0, r: -3 }, 1, 3);
    expect(loop?.kind).toBe('loop');
    if (loop?.kind === 'loop') {
      expect(loop.targetCoord).toEqual({ q: 1, r: -3 });
      expect(loop.targetEdge).toBe(0);
    }

    // Explorer exiting N corner gets a 2-way fork choice when BOTH SE and SW have open portals
    const c1 = makeCard(1, ['fork', 'fork', 'loop', 'loop', 'loop', 'loop']);
    const c2 = makeCard(2, ['fork', 'loop', 'loop', 'loop', 'loop', 'loop']);
    const cSE = makeCard(3, ['loop', 'loop', 'fork', 'loop', 'loop', 'loop']);
    const cSW = makeCard(4, ['loop', 'loop', 'loop', 'loop', 'fork', 'loop']);
    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2, 3: cSE, 4: cSW };
    const board: Record<CoordKey, PlacedCard> = {
      '0,-3': { cardId: 1, coord: { q: 0, r: -3 }, rotation: 0, underStack: [] },
      '1,-3': { cardId: 2, coord: { q: 1, r: -3 }, rotation: 0, underStack: [] },
      '3,0': { cardId: 3, coord: { q: 3, r: 0 }, rotation: 0, underStack: [] },
      '-3,3': { cardId: 4, coord: { q: -3, r: 3 }, rotation: 0, underStack: [] },
    };

    const nexusChoice = stepExplorer(
      board,
      cardsById,
      { pos: { cardKey: '0,-3', worldEdge: 0, portal: 'outer' }, facing: 'out' },
      3,
    );
    expect(nexusChoice.kind).toBe('choice');
    if (nexusChoice.kind === 'choice') {
      expect(nexusChoice.options.map((o) => o.enteredCardKey)).toEqual(['-3,3', '3,0']);
    }

    // When only one sibling corner has an open portal, moves directly there
    const singleCornerBoard: Record<CoordKey, PlacedCard> = {
      '0,-3': board['0,-3']!,
      '3,0': board['3,0']!,
    };
    const nexusDirect = stepExplorer(
      singleCornerBoard,
      cardsById,
      { pos: { cardKey: '0,-3', worldEdge: 0, portal: 'outer' }, facing: 'out' },
      3,
    );
    expect(nexusDirect.kind).toBe('move');
    if (nexusDirect.kind === 'move') {
      expect(nexusDirect.enteredCardKey).toBe('3,0');
    }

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

  test('connectivity modes and skyscraper placement slots work properly', () => {
    const c1 = makeCard(1, ['east', 'west', 'wall', 'wall', 'wall', 'wall']);
    const c2 = makeCard(2, ['wall', 'wall', 'wall', 'east', 'west', 'wall']);
    const cardsById: Record<number, CardDef> = { 1: c1, 2: c2 };
    const board: Record<CoordKey, PlacedCard> = {
      '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
      '0,-1': { cardId: 2, coord: { q: 0, r: -1 }, rotation: 0, underStack: [] },
    };

    expect(hasAnyPathConnectionAt(board, cardsById, 2, { q: 0, r: -1 }, 0)).toBe(true);
    expect(isBoardConnectivityValid(board, cardsById, ['0,-1'], 'touched-only')).toBe(true);
    expect(isBoardConnectivityValid(board, cardsById, ['0,-1'], 'all-cards')).toBe(true);
    expect(isBoardConnectivityValid(board, cardsById, ['0,-1'], 'single-component')).toBe(true);

    // Fill radius-1 board (7 cards) -> skyscraper mode triggers on uninhabited cards
    const fullBoard: Record<CoordKey, PlacedCard> = {};
    for (const c of getCoordsWithinRadius(1)) {
      fullBoard[coordKey(c)] = { cardId: 1, coord: c, rotation: 0, underStack: [] };
    }
    const { coords, isSkyscraper } = getCandidatePlacementCoords(
      fullBoard,
      new Set<CoordKey>(['0,0']),
      1,
    );
    expect(isSkyscraper).toBe(true);
    expect(coords).toHaveLength(6);
  });
});
