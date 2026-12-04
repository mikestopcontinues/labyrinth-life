// import

import { describe, test, expect } from 'vitest';
import {
  createMazeCardGrid,
  createMazeTileGrid,
  MazePath,
  MazeWalker,
  type MazeTileHex,
} from './mazeGrid';
import type { LayoutCardSelect, LayoutTileSelect, MazeSelect } from 'db';
import type { Chip } from './chipLoopRegistry';
import { createLayoutTileGrid } from 'commands/seed/seedLayoutTiles';
import { seedRandom } from 'utils/random';

// vars

const maze: MazeSelect = {
  id: 0,
  layout_id: 0,
  canon: true,
};

const layoutCards: LayoutCardSelect[] = [
  {
    id: 0,
    layout_id: 0,
    qrs_q: -1,
    qrs_r: 1,
    qrs_s: 0,
    edge_nn: 'entry',
    edge_ne: null,
    edge_se: null,
    edge_ss: null,
    edge_sw: null,
    edge_nw: null,
  },
  {
    id: 1,
    layout_id: 0,
    qrs_q: 0,
    qrs_r: 1,
    qrs_s: -1,
    edge_nn: 'exit',
    edge_ne: null,
    edge_se: null,
    edge_ss: null,
    edge_sw: null,
    edge_nw: null,
  },
  {
    id: 1,
    layout_id: 0,
    qrs_q: 1,
    qrs_r: 0,
    qrs_s: -1,
    edge_nn: 'exit',
    edge_ne: null,
    edge_se: null,
    edge_ss: null,
    edge_sw: null,
    edge_nw: null,
  },
];

const chips = [
  { id: 0, color_id: 0, shape: 'circle', style: 'solid' },
  { id: 1, color_id: 1, shape: 'circle', style: 'outline' },
  { id: 2, color_id: 2, shape: 'square', style: 'solid' },
  { id: 3, color_id: 3, shape: 'square', style: 'outline' },
  { id: 4, color_id: 4, shape: 'triangle', style: 'solid' },
  { id: 5, color_id: 5, shape: 'triangle', style: 'outline' },
  { id: 6, color_id: 6, shape: 'hexagon', style: 'solid' },
  { id: 7, color_id: 7, shape: 'hexagon', style: 'outline' },
] satisfies Chip[];

const layoutTiles: LayoutTileSelect[] = createLayoutTileGrid()
  .toArray()
  .map((hex, id) => {
    return {
      id,
      design: 'full',
      qrs_q: hex.q,
      qrs_r: hex.r,
      qrs_s: hex.s,
    };
  });

// test

describe('new MazeCardGrid()', () => {
  test('manages chips correctly', () => {
    const mazeGrid = createMazeCardGrid(maze, layoutCards);

    mazeGrid
      .toArray()
      .slice(0, 2)
      .forEach((hex) => {
        hex.joints.set('nw_nn', chips[0]!);
        hex.joints.set('ne_se', chips[1]!);
        expect(hex.getChipAt('nw_nn')).toEqual(chips[0]);
        expect(hex.getChipAt('ne_se')).toEqual(chips[1]);
        expect(hex.getChipAt('ss_sw')).toBeUndefined();
        expect(hex.getChipLoop()).toEqual([
          chips[0],
          undefined,
          chips[1],
          undefined,
          undefined,
          undefined,
        ]);
      });

    const hex0 = mazeGrid.getHex({ q: -1, r: 1, s: 0 })!;
    const hex1 = mazeGrid.getHex({ q: 0, r: 1, s: -1 })!;
    hex0.setChipLoop([chips[0]!, chips[1]!, chips[2]!, chips[3]!, chips[4]!, chips[5]!], 3);
    expect(hex0.getChipAt('nw_nn')).toEqual(chips[3]);
    expect(hex0.getChipAt('ne_se')).toEqual(chips[5]);
    expect(hex0.getChipLoop()).toEqual([
      chips[3],
      chips[4],
      chips[5],
      chips[0],
      chips[1],
      chips[2],
    ]);

    expect(hex1.getChipLoop()).toEqual([
      chips[0],
      undefined,
      chips[1],
      undefined,
      undefined,
      chips[0],
    ]);

    expect([...hex0.genNeighbors()]).toContain(hex1);

    hex0.resetChipLoop();
    expect(hex0.getChipAt('nw_nn')).toEqual(chips[0]);

    mazeGrid.resetChips();

    mazeGrid.forEach((hex) => {
      expect(hex.getChipAt('nw_nn')).toBeUndefined();
      expect(hex.getChipAt('ne_se')).toBeUndefined();
      expect(hex.getChipAt('ss_sw')).toBeUndefined();
      expect(hex.getChipLoop()).toEqual([
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
      ]);
    });
  });

  test('finds entry tiles', () => {
    const mazeGrid = createMazeCardGrid(maze, layoutCards);
    createMazeTileGrid(mazeGrid, layoutTiles);

    mazeGrid.forEach((hex) => {
      // 384 lattice tiles minus 30 cutout tiles = 354 surviving tiles per card
      expect(hex.tiles.size).toBe(354);
      const entryHex = hex.layoutCard.edge_nn === 'entry';
      expect(hex.getEntryTiles()).lengthOf(entryHex ? 8 : 0);
      expect(hex.getExitTiles()).lengthOf(entryHex ? 0 : 8);
    });
  });
});

describe('new MazeTileGrid()', () => {
  test('basic test', () => {
    const cardGrid = createMazeCardGrid(maze, layoutCards);
    const tileGrid = createMazeTileGrid(cardGrid, layoutTiles);

    expect(tileGrid.getPaths(undefined)).lengthOf(1534);
    expect(tileGrid.getPaths('path')).lengthOf(0);
    expect(tileGrid.getPaths('wall')).lengthOf(0);
    expect(tileGrid.getEntryTiles()).lengthOf(8);
    expect(tileGrid.getExitTiles()).lengthOf(16);

    tileGrid.forEach((tile) => {
      tile.paths.forEach((path) => {
        expect(path.getTiles()).contains(tile);

        if (path === tile.entryPath || path === tile.exitPath) {
          expect(path.tile2).toBeUndefined();
        } else {
          expect(path.tile2).toBeDefined();
        }
      });
    });
  });
});

describe('new MazePath()', () => {
  test('basic test', () => {
    const cardGrid = createMazeCardGrid(maze, layoutCards);
    const tileGrid = createMazeTileGrid(cardGrid, layoutTiles);

    const path = tileGrid.getPaths(undefined).find((candidate) => candidate.tile2 !== undefined)!;
    const [tile1, tile2] = path.getTiles();
    expect(path.getOther(tile1)).toEqual(tile2);
    expect(path.getOther(tile2)).toEqual(tile1);
    expect(() => path.getOther()).toThrowError();

    expect(() => new MazePath(tile1, 'nn', tile1)).toThrowError();
  });
});

describe('new MazeWalker()', () => {
  test('basic test', () => {
    const cardGrid = createMazeCardGrid(maze, layoutCards);
    const tileGrid = createMazeTileGrid(cardGrid, layoutTiles);
    const walker = new MazeWalker(tileGrid, seedRandom('maze-walker-basic-test'));

    expect(tileGrid.getPaths(undefined)).lengthOf(1534);
    expect(tileGrid.getPaths('path')).lengthOf(0);
    expect(tileGrid.getPaths('wall')).lengthOf(0);

    let prevEntry: MazeTileHex | undefined;
    let prevExit: MazeTileHex | undefined;

    for (let i = 0; i < 3; i++) {
      walker.make();

      const paths = tileGrid.getPaths('path');
      expect(tileGrid.getPaths(undefined)).lengthOf(0);
      // 3 * 354 = 1062 tiles -> spanning tree has 1062 - 1 internal + 1 entry + 1 exit = 1063 paths
      expect(paths.length).toBe(1063);
      expect(tileGrid.getPaths('wall')).lengthOf(1534 - 1063);

      const entries = paths.filter((p) => p.type === 'entry');
      const exits = paths.filter((p) => p.type === 'exit');
      expect(entries).lengthOf(1);
      expect(exits).lengthOf(1);

      // BFS from entry tile must reach 100% of surviving tiles (single connected component around cutouts)
      const visited = new Set<MazeTileHex>([entries[0]!.tile1]);
      const queue: MazeTileHex[] = [entries[0]!.tile1];
      while (queue.length > 0) {
        const curr = queue.shift()!;
        for (const p of curr.paths.values()) {
          if (p.status !== 'path') continue;
          const other = p.getOther(curr);
          if (other && !visited.has(other)) {
            visited.add(other);
            queue.push(other);
          }
        }
      }
      expect(visited.size).toBe(tileGrid.size);

      const entry = entries[0]!;
      const exit = exits[0]!;
      expect(entry.tile1 !== prevEntry || exit.tile1 !== prevExit).toBe(true);

      prevEntry = entry?.tile1;
      prevExit = exit?.tile1;
      walker.resetMaze();
    }
  });
});
