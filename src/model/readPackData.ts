// import

import {
  GAME_LOOPS,
  GAME_POWERS,
  GAME_TILES,
  HEX_EDGES,
  MAZE_CHIPS,
  PACK_CARDS,
  mazePathTable,
  mazeTileTable,
  type DbClient,
} from 'db';
import { eq, inArray } from 'drizzle-orm';
import { PackData } from 'model/packData';

// run

export async function readPackData(packId: number, db: DbClient): Promise<PackData> {
  const [pack, packCards, gamePowers, gameTiles, mazeChips, layoutTiles, cardSpins] =
    await Promise.all([
      db.query.packTable.findFirst({
        where: (t, ops) => ops.eq(t.id, packId),
      }),
      db.query.packCardTable.findMany({
        where: (t, ops) => ops.eq(t.pack_id, packId),
      }),
      db.query.gamePowerTable.findMany(),
      db.query.gameTileTable.findMany(),
      db.query.mazeChipTable.findMany(),
      db.query.layoutTileTable.findMany(),
      db.query.cardSpinTable.findMany(),
    ]);

  if (!pack) throw new Error(`Pack ${packId} not found`);
  if (packCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} cards`);
  }
  if (gamePowers.length !== GAME_POWERS) {
    throw new Error(`Pack ${packId} should have ${GAME_POWERS} game powers`);
  }
  if (gameTiles.length !== GAME_TILES) {
    throw new Error(`Pack ${packId} should have ${GAME_TILES} game tiles`);
  }
  if (mazeChips.length !== MAZE_CHIPS) {
    throw new Error(`Pack ${packId} should have ${MAZE_CHIPS} maze chips`);
  }
  if (cardSpins.length !== HEX_EDGES) {
    throw new Error(`Pack ${packId} should have ${HEX_EDGES} card spins`);
  }

  const gameCardIds = packCards.map((card) => card.game_card_id);
  const gameRoleIds = packCards.map((card) => card.game_role_id);
  const mazeCardIds = packCards.map((card) => card.maze_card_id);
  const cardColorIds = gamePowers.map((power) => power.color_id);

  const [gameCards, gameRoles, mazeCards, mazeTiles, cardColors] = await Promise.all([
    db.query.gameCardTable.findMany({
      where: (t, ops) => ops.inArray(t.id, gameCardIds),
    }),
    db.query.gameRoleTable.findMany({
      where: (t, ops) => ops.inArray(t.id, gameRoleIds),
    }),
    db.query.mazeCardTable.findMany({
      where: (t, ops) => ops.inArray(t.id, mazeCardIds),
    }),
    db.query.mazeTileTable.findMany({
      where: (t, ops) => ops.inArray(t.maze_card_id, mazeCardIds),
    }),
    db.query.cardColorTable.findMany({
      where: (t, ops) => ops.inArray(t.id, cardColorIds),
    }),
  ]);

  if (gameCards.length !== GAME_LOOPS) {
    throw new Error(`Pack ${packId} should have ${GAME_LOOPS} game cards`);
  }
  if (gameRoles.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} game roles`);
  }
  const mazeId = mazeCards[0]?.maze_id;
  if (!mazeId) throw new Error(`Maze ID not found`);
  if (mazeCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} maze cards`);
  }
  if (cardColors.length !== GAME_POWERS) {
    throw new Error(`Pack ${packId} should have ${GAME_POWERS} card colors`);
  }

  const layoutCardIds = mazeCards.map((card) => card.layout_card_id);

  const [maze, layoutCards, mazePaths] = await Promise.all([
    db.query.mazeTable.findFirst({
      where: (t, ops) => ops.eq(t.id, mazeId),
    }),
    db.query.layoutCardTable.findMany({
      where: (t, ops) => ops.inArray(t.id, layoutCardIds),
    }),
    db
      .select({
        id: mazePathTable.id,
        tile_1_id: mazePathTable.tile_1_id,
        tile_2_id: mazePathTable.tile_2_id,
      })
      .from(mazePathTable)
      .innerJoin(mazeTileTable, eq(mazePathTable.tile_1_id, mazeTileTable.id))
      .where(inArray(mazeTileTable.maze_card_id, mazeCardIds)),
  ]);

  if (!maze) throw new Error(`Maze ${mazeId} not found`);
  const layoutId = layoutCards[0]?.layout_id;
  if (!layoutId) throw new Error(`Layout ID not found`);
  if (layoutCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} layout cards`);
  }

  const layout = await db.query.layoutTable.findFirst({
    where: (t, ops) => ops.eq(t.id, layoutId),
  });
  if (!layout) throw new Error(`Layout ${layoutId} not found`);

  return new PackData({
    pack,
    packCards,

    gameCards,
    gameRoles,
    gamePowers,
    gameTiles,

    layout,
    layoutCards,
    layoutTiles,

    maze,
    mazeCards,
    mazeChips,
    mazeTiles,
    mazePaths,

    cardColors,
    cardSpins,
  });
}
