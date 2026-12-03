// import

import { describe, test, expect } from 'vitest';
import stripAnsi from 'strip-ansi';
import {
  GAME_LOOPS,
  GAME_POWERS,
  GAME_TILES,
  HEX_EDGES,
  MAZE_CHIPS,
  PACK_CARDS,
  type CardColorSelect,
  type GamePowerSelect,
  type GameTileSelect,
} from 'db';
import { createTestDb } from 'db/testDb.mock';
import {
  seed,
  createCardColors,
  createCardSpins,
  createGameCards,
  createGamePowers,
  createGameRoles,
  createGameTiles,
  createLayoutCards,
  createLayouts,
  createLayoutTiles,
  createMazeChips,
} from './seed';
import { printGameTileLoop } from './seedGameCards';
import { printGamePower } from './seedGamePowers';
import { printMazeChip } from './seedMazeChips';

// test

describe('seed data creators', () => {
  test('createCardSpins() creates 6 unique edge spins 0..5', () => {
    const spins = createCardSpins();
    expect(spins).toHaveLength(HEX_EDGES);
    expect(spins.map((s) => s.spin)).toEqual([0, 1, 2, 3, 4, 5]);
    expect(new Set(spins.map((s) => s.name)).size).toBe(HEX_EDGES);
  });

  test('createCardColors() creates 16 distinct per-power OKLCH colors', () => {
    const colors = createCardColors();
    expect(colors).toHaveLength(GAME_POWERS);
    expect(colors[5]).toEqual({ name: 'gold', oklch_l: 0.856, oklch_c: 0.175, oklch_h: 91 });
    expect(colors[8]).toEqual({ name: 'mint', oklch_l: 0.908, oklch_c: 0.0546, oklch_h: 139 });
    expect(new Set(colors.map((c) => c.name)).size).toBe(GAME_POWERS);
  });

  test('createGameTiles() creates the 5 canonical tile types', () => {
    const tiles = createGameTiles();
    expect(tiles).toHaveLength(GAME_TILES);
    expect(tiles.map((t) => t.name)).toEqual(['wall', 'loop', 'east', 'west', 'fork']);
  });

  test('createGameCards() produces 60 unique rotational loops with 58 allowed', () => {
    const tiles: GameTileSelect[] = createGameTiles().map((t, i) => ({ ...t, id: i + 1 }));
    const cards = createGameCards(tiles);
    expect(cards).toHaveLength(60);
    expect(cards.filter((c) => c.allowed)).toHaveLength(GAME_LOOPS);
    expect(cards.filter((c) => !c.allowed)).toHaveLength(2);
  });

  test('printGameTileLoop() formats single and repeated loop strings', () => {
    const tiles: GameTileSelect[] = createGameTiles().map((t, i) => ({ ...t, id: i + 1 }));
    const loop = [tiles[0]!, tiles[1]!, tiles[2]!, tiles[3]!, tiles[4]!, tiles[0]!] as [
      GameTileSelect,
      GameTileSelect,
      GameTileSelect,
      GameTileSelect,
      GameTileSelect,
      GameTileSelect,
    ];
    const single = printGameTileLoop(loop);
    expect(single).toBe('   ━━━ ┗━━┛ ━┻━   ');
    expect(stripAnsi(printGameTileLoop(loop, true))).toBe(single.repeat(3));
  });

  test('createGamePowers() and printGamePower() assign all 16 powers to colors', () => {
    const colors: CardColorSelect[] = createCardColors().map((c, i) => ({ ...c, id: i + 1 }));
    const powers = createGamePowers(colors);
    expect(powers).toHaveLength(GAME_POWERS);
    expect(powers.map((p) => p.color_id)).toEqual(colors.map((c) => c.id));
    expect(powers[5]?.name).toBe('creativity');
    expect(powers[8]?.name).toBe('luck');

    const power: GamePowerSelect = { ...powers[0]!, id: 1 };
    const printed = stripAnsi(printGamePower(power, colors[0]!));
    expect(printed).toContain(power.name);
    expect(printed).toContain(power.blurb);
  });

  test('createGameRoles() produces 120 unique pairs of the 16 powers', () => {
    const colors: CardColorSelect[] = createCardColors().map((c, i) => ({ ...c, id: i + 1 }));
    const powers: GamePowerSelect[] = createGamePowers(colors).map((p, i) => ({ ...p, id: i + 1 }));
    const roles = createGameRoles(powers);

    expect(roles).toHaveLength(PACK_CARDS);
    const pairKeys = new Set(
      roles.map((r) => [r.power_1_id, r.power_2_id].toSorted((a, b) => a - b).join('-')),
    );
    expect(pairKeys.size).toBe(PACK_CARDS);
  });

  test('createLayouts() and createLayoutCards() build 120-card honeycomb with 6 entries and 6 exits', () => {
    const layouts = createLayouts();
    expect(layouts).toEqual([{ name: 'honeycomb', canon: true }]);

    const cards = createLayoutCards({ id: 1, name: 'honeycomb', canon: true });
    expect(cards).toHaveLength(PACK_CARDS);

    // center (0,0,0) and 6 outer corners (-6,0,6 permutations) are removed
    expect(cards.some((c) => c.qrs_q === 0 && c.qrs_r === 0 && c.qrs_s === 0)).toBe(false);

    const entryCount = cards.filter((c) =>
      [c.edge_nn, c.edge_ne, c.edge_se, c.edge_ss, c.edge_sw, c.edge_nw].includes('entry'),
    ).length;
    const exitCount = cards.filter((c) =>
      [c.edge_nn, c.edge_ne, c.edge_se, c.edge_ss, c.edge_sw, c.edge_nw].includes('exit'),
    ).length;
    expect(entryCount).toBe(6);
    expect(exitCount).toBe(6);
  });

  test('createLayoutTiles() builds 384 full tiles per card', () => {
    const tiles = createLayoutTiles();
    expect(tiles).toHaveLength(384);
    expect(tiles.every((t) => t.design === 'full')).toBe(true);
    expect(tiles.every((t) => t.qrs_q + t.qrs_r + t.qrs_s === 0)).toBe(true);
  });

  test('createMazeChips() and printMazeChip() create 8 distinct shape/style chips', () => {
    const colors: CardColorSelect[] = createCardColors().map((c, i) => ({ ...c, id: i + 1 }));
    const chips = createMazeChips(colors);
    expect(chips).toHaveLength(MAZE_CHIPS);
    expect(new Set(chips.map((c) => `${c.shape}:${c.style}`)).size).toBe(MAZE_CHIPS);

    for (const chip of chips) {
      const color = colors.find((c) => c.id === chip.color_id)!;
      const printed = stripAnsi(printMazeChip(chip, color));
      expect(printed).toContain(chip.shape);
      expect(printed).toContain(chip.style);
    }

    // Wraps safely when fewer than 16 colors are provided
    const wrapped = createMazeChips(colors.slice(0, 4));
    expect(wrapped).toHaveLength(MAZE_CHIPS);
    expect(wrapped.every((c) => c.color_id >= 1 && c.color_id <= 4)).toBe(true);
  });
});

describe('seed()', () => {
  test('seeds all canonical tables into an empty SQLite database', async () => {
    const db = await createTestDb();
    await seed(db);

    const [
      spins,
      colors,
      gamePowers,
      gameRoles,
      gameTiles,
      gameCards,
      mazeChips,
      layouts,
      layoutCards,
      layoutTiles,
    ] = await Promise.all([
      db.query.cardSpinTable.findMany(),
      db.query.cardColorTable.findMany(),
      db.query.gamePowerTable.findMany(),
      db.query.gameRoleTable.findMany(),
      db.query.gameTileTable.findMany(),
      db.query.gameCardTable.findMany(),
      db.query.mazeChipTable.findMany(),
      db.query.layoutTable.findMany(),
      db.query.layoutCardTable.findMany(),
      db.query.layoutTileTable.findMany(),
    ]);

    expect(spins).toHaveLength(HEX_EDGES);
    expect(colors).toHaveLength(GAME_POWERS);
    expect(gamePowers).toHaveLength(GAME_POWERS);
    expect(gameRoles).toHaveLength(PACK_CARDS);
    expect(gameTiles).toHaveLength(GAME_TILES);
    expect(gameCards).toHaveLength(60);
    expect(mazeChips).toHaveLength(MAZE_CHIPS);
    expect(layouts).toHaveLength(1);
    expect(layoutCards).toHaveLength(PACK_CARDS);
    expect(layoutTiles).toHaveLength(384);
  });
});
