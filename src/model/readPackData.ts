// import

import { GAME_LOOPS, GAME_POWERS, GAME_TILES, HEX_EDGES, MAZE_CHIPS, PACK_CARDS, table, type DbClient, type MazePathSelect } from 'db';
import { inArray, sql } from 'drizzle-orm';
import { PackData } from 'model/packData';

// run

export async function readPackData(
  packId: number,
  db: DbClient,
): Promise<PackData> {
  const pack = await db.query.packTable.findFirst({
    where: (packs, { eq }) => eq(packs.id, packId),
  });
  if (!pack) throw new Error(`Pack ${packId} not found`);

  const packCards = await db.query.packCardTable.findMany({
    where: (packCards, { eq }) => eq(packCards.pack_id, packId),
  });
  const gameCardIds = packCards.map(card => card.game_card_id);
  const gameRoleIds = packCards.map(card => card.game_role_id);
  const mazeCardIds = packCards.map(card => card.maze_card_id);
  if (packCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} cards`);
  }

  const gameCards = await db.query.gameCardTable.findMany({
    where: (gameCards, { inArray }) => inArray(gameCards.id, gameCardIds),
  });
  if (gameCards.length !== GAME_LOOPS) {
    throw new Error(`Pack ${packId} should have ${GAME_LOOPS} game cards`);
  }

  const gameRoles = await db.query.gameRoleTable.findMany({
    where: (gameRoles, { inArray }) => inArray(gameRoles.id, gameRoleIds),
  });
  if (gameRoles.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} game roles`);
  }

  const gamePowers = await db.query.gamePowerTable.findMany();
  const cardColorIds = gamePowers.map(power => power.color_id);
  if (gamePowers.length !== GAME_POWERS) {
    throw new Error(`Pack ${packId} should have ${GAME_POWERS} game powers`);
  }

  const gameTiles = await db.query.gameTileTable.findMany();
  if (gameTiles.length !== GAME_TILES) {
    throw new Error(`Pack ${packId} should have ${GAME_TILES} game tiles`);
  }

  const mazeCards = await db.query.mazeCardTable.findMany({
    where: (mazeCards, { inArray }) => inArray(mazeCards.id, mazeCardIds),
  });
  const mazeId = mazeCards[0]?.maze_id;
  if (!mazeId) throw new Error(`Maze ID not found`);
  const layoutCardIds = mazeCards.map(card => card.layout_card_id);
  if (mazeCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} maze cards`);
  }

  const maze = await db.query.mazeTable.findFirst({
    where: (mazes, { eq }) => eq(mazes.id, mazeId),
  });
  if (!maze) throw new Error(`Maze ${mazeId} not found`);

  const mazeChips = await db.query.mazeChipTable.findMany();
  if (mazeChips.length !== MAZE_CHIPS) {
    throw new Error(`Pack ${packId} should have ${MAZE_CHIPS} maze chips`);
  }

  const mazeTiles = await db.query.mazeTileTable.findMany({
    where: (mazeTiles, { inArray }) => inArray(mazeTiles.maze_card_id, mazeCardIds),
  });
  const mazeTileIds = mazeTiles.map(tile => tile.id);

  const layoutCards = await db.query.layoutCardTable.findMany({
    where: (layoutCards, { inArray }) => inArray(layoutCards.id, layoutCardIds),
  });
  const layoutId = layoutCards[0]?.layout_id;
  if (!layoutId) throw new Error(`Layout ID not found`);
  if (layoutCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} layout cards`);
  }

  const layout = await db.query.layoutTable.findFirst({
    where: (layouts, { eq }) => eq(layouts.id, layoutId),
  });
  if (!layout) throw new Error(`Layout ${layoutId} not found`);

  const layoutTiles = await db.query.layoutTileTable.findMany();

  const cardColors = await db.query.cardColorTable.findMany({
    where: (cardColors, { inArray }) => inArray(cardColors.id, cardColorIds),
  });
  if (cardColors.length !== GAME_POWERS) {
    throw new Error(`Pack ${packId} should have ${GAME_POWERS} card colors`);
  }

  const cardSpins = await db.query.cardSpinTable.findMany();
  if (cardSpins.length !== HEX_EDGES) {
    throw new Error(`Pack ${packId} should have ${HEX_EDGES} card spins`);
  }

  const mazePaths: MazePathSelect[] = [];

  for (let i = 0; i < mazeTiles.length; i += 1000) {
    const mazeTileIdsChunk = mazeTileIds.slice(i, i + 1000);
    const mazePathsChunk = await db.query.mazePathTable.findMany({
      where: (mazePaths, { inArray, or, and, isNotNull }) => or(
        inArray(mazePaths.tile_1_id, mazeTileIdsChunk),
        and(
          isNotNull(mazePaths.tile_2_id),
          inArray(mazePaths.tile_2_id, mazeTileIdsChunk)
        )
      ),
    });

    mazePaths.push(...mazePathsChunk);
  }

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
