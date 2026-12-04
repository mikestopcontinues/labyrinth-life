// import

import { describe, test, expect } from 'vitest';
import { PackData } from './packData';
import { PackCardData } from './packCardData';
import { readPackData } from './readPackData';
import { createSmallPackDataOpts } from './packFixture.mock';
import { createTestDb } from 'db/testDb.mock';
import { seed } from 'commands/seed/seed';
import { pack } from 'commands/pack/pack';
import { GAME_LOOPS, GAME_POWERS, GAME_TILES, HEX_EDGES, MAZE_CHIPS, PACK_CARDS, table } from 'db';
import { eq } from 'drizzle-orm';
import { seedRandom } from 'utils/random';

// test

describe('PackData and PackCardData', () => {
  test('indexes entities by id, deduplicates mazePaths, and iterates pack cards', () => {
    const opts = createSmallPackDataOpts();
    const duplicatedOpts = {
      ...opts,
      mazePaths: [...opts.mazePaths, opts.mazePaths[0]!],
    };

    const data = new PackData(duplicatedOpts);
    expect(data.mazePaths).toHaveLength(opts.mazePaths.length);
    expect(data.packCardById.size).toBe(opts.packCards.length);
    expect(data.gameCardById.size).toBe(opts.gameCards.length);
    expect(data.gameTileById.size).toBe(opts.gameTiles.length);
    expect(data.gameRoleById.size).toBe(opts.gameRoles.length);
    expect(data.gamePowerById.size).toBe(opts.gamePowers.length);
    expect(data.layoutCardById.size).toBe(opts.layoutCards.length);
    expect(data.layoutTileById.size).toBe(opts.layoutTiles.length);
    expect(data.mazeCardById.size).toBe(opts.mazeCards.length);
    expect(data.mazeTileById.size).toBe(opts.mazeTiles.length);
    expect(data.mazeChipById.size).toBe(opts.mazeChips.length);
    expect(data.cardColorById.size).toBe(opts.cardColors.length);
    expect(data.cardSpinById.size).toBe(opts.cardSpins.length);

    const cards = [...data.packCardData()];
    expect(cards).toHaveLength(opts.packCards.length);
    expect(cards[0]).toBeInstanceOf(PackCardData);
  });

  test('PackCardData resolves all relations and memoizes tile/path queries', () => {
    const opts = createSmallPackDataOpts();
    const data = new PackData(opts);
    const card = data.getPackCardData(opts.packCards[0]!.id);

    expect(card.pack).toEqual(opts.pack);
    expect(card.packCard).toEqual(opts.packCards[0]);
    expect(card.gameCard.id).toBe(card.packCard.game_card_id);
    expect(card.gameCardSpin.id).toBe(card.packCard.game_card_spin_id);
    expect(card.gameRole.id).toBe(card.packCard.game_role_id);
    expect(card.gameRoleSpin.id).toBe(card.packCard.game_role_spin_id);

    const [p1, p2] = card.gamePowers;
    expect(p1.id).toBe(card.gameRole.power_1_id);
    expect(p1.color.id).toBe(p1.color_id);
    expect(p2.id).toBe(card.gameRole.power_2_id);
    expect(p2.color.id).toBe(p2.color_id);

    expect(card.gameTiles).toHaveLength(HEX_EDGES);
    expect(card.maze).toEqual(opts.maze);
    expect(card.mazeCard.id).toBe(card.packCard.maze_card_id);
    expect(card.layoutCard.id).toBe(card.mazeCard.layout_card_id);
    expect(card.layoutTileById).toBe(data.layoutTileById);
    expect(card.mazeCardSpin.id).toBe(card.packCard.maze_card_spin_id);
    expect(card.mazeCardChips).toHaveLength(HEX_EDGES);
    expect(card.cardColorById).toBe(data.cardColorById);

    const tiles = card.mazeCardTiles();
    expect(tiles).toHaveLength(354);
    expect(card.mazeCardTiles()).toBe(tiles);

    const paths = card.mazeCardPaths();
    expect(paths.length).toBeGreaterThan(0);
    expect(card.mazeCardPaths()).toBe(paths);

    const pathsByTile = card.mazeCardPathsByTileId();
    expect(pathsByTile.size).toBeGreaterThan(0);
    expect(card.mazeCardPathsByTileId()).toBe(pathsByTile);
  });

  test('PackCardData throws for unknown packCardId', () => {
    const data = new PackData(createSmallPackDataOpts());
    expect(() => data.getPackCardData(999_999)).toThrow('Pack card 999999 not found');
  });
});

describe('readPackData()', () => {
  test('throws when pack is not found', async () => {
    const db = await createTestDb();
    await expect(readPackData(1, db)).rejects.toThrow('Pack 1 not found');
  });

  test('throws when pack has wrong number of pack cards', async () => {
    const db = await createTestDb();
    await seed(db);
    const [inserted] = await db
      .insert(table.pack)
      .values({ name: 'Empty', canon: false })
      .returning()
      .all();
    await expect(readPackData(inserted!.id, db)).rejects.toThrow(`should have ${PACK_CARDS} cards`);
  });

  test('loads a full 120-card pack from SQLite including chunked mazePaths', async () => {
    const db = await createTestDb();
    await seed(db);
    const createdPack = await pack(db, 'Integration Pack', true, seedRandom('read-pack-test'));

    const packData = await readPackData(createdPack.id, db);
    expect(packData.pack.id).toBe(createdPack.id);
    expect(packData.packCards).toHaveLength(PACK_CARDS);
    expect(packData.gameCards).toHaveLength(GAME_LOOPS);
    expect(packData.gameRoles).toHaveLength(PACK_CARDS);
    expect(packData.gamePowers).toHaveLength(GAME_POWERS);
    expect(packData.gameTiles).toHaveLength(GAME_TILES);
    expect(packData.mazeCards).toHaveLength(PACK_CARDS);
    expect(packData.mazeChips).toHaveLength(MAZE_CHIPS);
    expect(packData.layoutCards).toHaveLength(PACK_CARDS);
    expect(packData.cardColors).toHaveLength(GAME_POWERS);
    expect(packData.cardSpins).toHaveLength(HEX_EDGES);
    expect(packData.mazeTiles).toHaveLength(PACK_CARDS * 354);
    expect(packData.mazePaths.length).toBeGreaterThan(PACK_CARDS * 354 - 1);

    // Spot-check card resolution
    const firstCard = packData.getPackCardData(packData.packCards[0]!.id);
    expect(firstCard.mazeCardTiles()).toHaveLength(354);
    expect(firstCard.mazeCardPathsByTileId().size).toBeGreaterThan(0);

    // Verify validation error when game cards count is short (e.g. reassigning one packCard)
    const firstPackCard = packData.packCards[0]!;
    const differentGameCardId = packData.packCards.find(
      (c) => c.game_card_id !== firstPackCard.game_card_id,
    )!.game_card_id;
    await db
      .update(table.packCard)
      .set({ game_card_id: differentGameCardId })
      .where(eq(table.packCard.game_card_id, firstPackCard.game_card_id));
    await expect(readPackData(createdPack.id, db)).rejects.toThrow(
      `should have ${GAME_LOOPS} game cards`,
    );
  }, 30_000);
});
