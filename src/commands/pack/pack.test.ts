// import

import { describe, test, expect } from 'vitest';
import { createMazeCardGrid, createMazeTileGrid, MazeWalker } from 'maze/mazeGrid';
import { createMazeCards } from './createMazeCards';
import { createMazeTiles, createMazePaths } from './createMazeTiles';
import { createPackCards } from './createPackCards';
import { pack } from './pack';
import { seed } from 'commands/seed/seed';
import { createTestDb } from 'db/testDb.mock';
import { createFullSeedData } from 'model/packFixture.mock';
import { createChipLoopRegistry } from 'maze/chipLoopRegistry';
import { HEX_EDGES, HEX_JOINTS, PACK_CARDS, joints, jointToDirs } from 'db';
import { seedRandom } from 'utils/random';
import { computePowerValueDelta, type CardDef, type TileLoop } from '@labyrinth-life/engine';
import { indexBy } from 'utils/rambo';

// test

describe('createMazeCards()', () => {
  test('assigns 120 unique chip loops consistent across all shared card joints', () => {
    const { layout, layoutCards, mazeChips } = createFullSeedData();
    const maze = { id: 1, layout_id: layout.id, canon: true };
    const cardGrid = createMazeCardGrid(maze, layoutCards);
    const results = createMazeCards(cardGrid, mazeChips, seedRandom('maze-cards-seed'));

    expect(results).toHaveLength(PACK_CARDS);

    // Every card has 6 distinct chips and its loop is globally unique up to rotation
    const registry = createChipLoopRegistry(mazeChips);
    for (const { hex, insert } of results) {
      expect(insert.maze_id).toBe(maze.id);
      expect(insert.layout_card_id).toBe(hex.layoutCard.id);

      const loop = joints.map((j) => hex.getChipAt(j)!);
      expect(loop).toHaveLength(HEX_JOINTS);
      expect(new Set(loop.map((c) => c.id)).size).toBe(HEX_JOINTS);

      // Unique up to rotation
      const typedLoop = loop as [
        (typeof loop)[0],
        (typeof loop)[1],
        (typeof loop)[2],
        (typeof loop)[3],
        (typeof loop)[4],
        (typeof loop)[5],
      ];
      expect(registry.has(typedLoop)).toBe(false);
      registry.add(typedLoop);

      // Neighbors sharing a joint agree on the chip at that joint
      for (const joint of joints) {
        const chip = hex.getChipAt(joint)!;
        for (const [dir, neighborJoint] of jointToDirs(joint)) {
          const neighbor = cardGrid.neighborOf(hex, dir, { allowOutside: false });
          if (neighbor) {
            expect(neighbor.getChipAt(neighborJoint)?.id).toBe(chip.id);
          }
        }
      }
    }
  });

  test('throws when impossible to satisfy constraints (too few chips)', () => {
    const { layout, layoutCards, mazeChips } = createFullSeedData();
    const maze = { id: 1, layout_id: layout.id, canon: true };
    const smallGrid = createMazeCardGrid(maze, layoutCards.slice(0, 2));
    expect(() => createMazeCards(smallGrid, mazeChips.slice(0, 4), seedRandom('fail'))).toThrow(
      'No matching loop found!',
    );
  });
});

describe('createMazeTiles() and createMazePaths()', () => {
  test('maps tile and path models into database inserts', () => {
    const { layout, layoutCards, layoutTiles } = createFullSeedData();
    const maze = { id: 1, layout_id: layout.id, canon: true };
    const cardGrid = createMazeCardGrid(maze, layoutCards.slice(0, 2));
    cardGrid.toArray().forEach((hex, i) => {
      hex.id = i + 1;
    });

    const tileGrid = createMazeTileGrid(cardGrid, layoutTiles);
    const walker = new MazeWalker(tileGrid, seedRandom('maze-tiles-seed'));
    walker.make();

    const tileInserts = createMazeTiles(tileGrid);
    expect(tileInserts).toHaveLength(2 * 354);
    tileInserts.forEach(({ hex, insert }, i) => {
      hex.id = i + 1;
      expect(insert.maze_card_id).toBe(hex.card.id);
      expect(insert.layout_tile_id).toBe(hex.layoutTile.id);
      expect(insert.qrs_q + insert.qrs_r + insert.qrs_s).toBe(0);
    });

    const pathInserts = createMazePaths(tileGrid);
    expect(pathInserts.length).toBeGreaterThan(0);
    for (const { path, insert } of pathInserts) {
      expect(insert.tile_1_id).toBe(path.tile1.id);
      expect(insert.tile_2_id).toBe(path.tile2?.id);
    }
  });
});

describe('createPackCards()', () => {
  test('creates 120 pack cards with balanced spins and valid references', () => {
    const data = createFullSeedData();
    const mazeCards = data.layoutCards.map((lc, i) => ({
      id: i + 1,
      maze_id: 1,
      layout_card_id: lc.id,
      chip_nw_nn_id: 1,
      chip_nn_ne_id: 2,
      chip_ne_se_id: 3,
      chip_se_ss_id: 4,
      chip_ss_sw_id: 5,
      chip_sw_nw_id: 6,
      logo_spin: (i % 6) as 0 | 1 | 2 | 3 | 4 | 5,
    }));
    const packRow = { id: 7, name: 'Test Pack', canon: false, seed: null };

    const inserts = createPackCards(
      packRow,
      data.cardSpins,
      data.gameRoles,
      data.gamePowers,
      data.gameTiles,
      data.gameCards,
      mazeCards,
      seedRandom('pack-cards-seed'),
    );

    expect(inserts).toHaveLength(PACK_CARDS);
    expect(new Set(inserts.map((c) => c.game_role_id)).size).toBe(PACK_CARDS);
    expect(new Set(inserts.map((c) => c.maze_card_id)).size).toBe(PACK_CARDS);

    // Every spin appears exactly 120 / 6 = 20 times in each spin slot
    for (const spinField of [
      'maze_card_spin_id',
      'game_card_spin_id',
      'game_role_spin_id',
    ] as const) {
      const counts = new Map<number, number>();
      for (const c of inserts) {
        counts.set(c[spinField], (counts.get(c[spinField]) ?? 0) + 1);
      }
      expect(counts.size).toBe(HEX_EDGES);
      for (const count of counts.values()) {
        expect(count).toBe(PACK_CARDS / HEX_EDGES);
      }
    }

    // Check actual power balance across cards via canonical Rust valuation
    const tilesById = indexBy(data.gameTiles, 'id');
    const cardById = indexBy(data.gameCards, 'id');
    const roleById = indexBy(data.gameRoles, 'id');
    const powerById = indexBy(data.gamePowers, 'id');
    const deckCards: CardDef[] = inserts.map((c, idx) => {
      const gc = cardById[c.game_card_id]!;
      const role = roleById[c.game_role_id]!;
      const tiles: TileLoop = [
        tilesById[gc.tile_nn_id]!.name,
        tilesById[gc.tile_ne_id]!.name,
        tilesById[gc.tile_se_id]!.name,
        tilesById[gc.tile_ss_id]!.name,
        tilesById[gc.tile_sw_id]!.name,
        tilesById[gc.tile_nw_id]!.name,
      ];
      return {
        id: idx + 1,
        roleName: role.name,
        powers: [powerById[role.power_1_id]!.name, powerById[role.power_2_id]!.name],
        tiles,
        roleSpin: 0,
      };
    });
    expect(computePowerValueDelta(deckCards)).toBeLessThanOrEqual(1);
  });
});

describe('pack() integration', () => {
  test('generates a complete maze and pack in SQLite', async () => {
    const db = await createTestDb();
    await seed(db);

    const created = await pack(db, 'Canonical Pack', true, undefined, 'full-pack-seed');
    expect(created.name).toBe('Canonical Pack');
    expect(created.canon).toBe(true);
    expect(created.seed).toBe('full-pack-seed');

    // Calling pack() again with the same seed returns the stored pack without duplicating rows
    const recalled = await pack(db, 'Canonical Pack', true, undefined, 'full-pack-seed');
    expect(recalled.id).toBe(created.id);

    const [mazes, mazeCards, packCards, mazeTiles, mazePaths] = await Promise.all([
      db.query.mazeTable.findMany(),
      db.query.mazeCardTable.findMany(),
      db.query.packCardTable.findMany(),
      db.query.mazeTileTable.findMany(),
      db.query.mazePathTable.findMany(),
    ]);

    expect(mazes).toHaveLength(1);
    expect(mazeCards).toHaveLength(PACK_CARDS);
    expect(packCards).toHaveLength(PACK_CARDS);
    expect(mazeTiles).toHaveLength(PACK_CARDS * 354);
    // Spanning tree of N vertices has N-1 internal edges + 1 entry + 1 exit = N+1 paths
    expect(mazePaths).toHaveLength(PACK_CARDS * 354 + 1);
  }, 30_000);
});
