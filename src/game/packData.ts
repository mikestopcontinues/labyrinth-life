// import

import { db, GAME_POWERS, GAME_TILES, HEX_EDGES, MAZE_CHIPS, PACK_CARDS, type CardColorSelect, type CardSpinSelect, type DbClient, type GameCardSelect, type GamePowerSelect, type GameRoleSelect, type GameTileSelect, type LayoutCardSelect, type LayoutSelect, type MazeCardSelect, type MazeChipSelect, type MazePathSelect, type MazeSelect, type MazeTileSelect, type PackCardSelect, type PackSelect } from 'db';
import { PackCardData } from './packCardData';

// types

export type PackDataOpts = {
  pack: PackSelect;
  packCards: PackCardSelect[];

  gameCards: GameCardSelect[];
  gameTiles: GameTileSelect[];
  gameRoles: GameRoleSelect[];
  gamePowers: GamePowerSelect[];

  layout: LayoutSelect;
  layoutCards: LayoutCardSelect[];

  maze: MazeSelect;
  mazeCards: MazeCardSelect[];
  mazeTiles: MazeTileSelect[];
  mazePaths: MazePathSelect[];
  mazeChips: MazeChipSelect[];

  cardColors: CardColorSelect[];
  cardSpins: CardSpinSelect[];
};

export class PackData implements PackDataOpts {
  readonly pack: PackSelect;
  readonly packCards: PackCardSelect[];
  readonly packCardById = new Map<number, PackCardSelect>();

  readonly gameCards: GameCardSelect[];
  readonly gameCardById = new Map<number, GameCardSelect>();
  readonly gameTiles: GameTileSelect[];
  readonly gameTileById = new Map<number, GameTileSelect>();
  readonly gameRoles: GameRoleSelect[];
  readonly gameRoleById = new Map<number, GameRoleSelect>();
  readonly gamePowers: GamePowerSelect[];
  readonly gamePowerById = new Map<number, GamePowerSelect>();

  readonly layout: LayoutSelect;
  readonly layoutCards: LayoutCardSelect[];
  readonly layoutCardById = new Map<number, LayoutCardSelect>();

  readonly maze: MazeSelect;
  readonly mazeCards: MazeCardSelect[];
  readonly mazeCardById = new Map<number, MazeCardSelect>();
  readonly mazeTiles: MazeTileSelect[];
  readonly mazeTileById = new Map<number, MazeTileSelect>();
  readonly mazePaths: MazePathSelect[];
  readonly mazePathById = new Map<number, MazePathSelect>();
  readonly mazeChips: MazeChipSelect[];
  readonly mazeChipById = new Map<number, MazeChipSelect>();

  readonly cardColors: CardColorSelect[];
  readonly cardColorById = new Map<number, CardColorSelect>();
  readonly cardSpins: CardSpinSelect[];
  readonly cardSpinById = new Map<number, CardSpinSelect>();

  constructor(opts: PackDataOpts) {
    this.pack = opts.pack;

    this.packCards = opts.packCards;
    this.packCards.forEach((card) => {
      this.packCardById.set(card.id, card);
    });

    this.gameCards = opts.gameCards;
    this.gameCards.forEach((card) => {
      this.gameCardById.set(card.id, card);
    });

    this.gameRoles = opts.gameRoles;
    this.gameRoles.forEach((role) => {
      this.gameRoleById.set(role.id, role);
    });

    this.gamePowers = opts.gamePowers;
    this.gamePowers.forEach((power) => {
      this.gamePowerById.set(power.id, power);
    });

    this.gameTiles = opts.gameTiles;
    this.gameTiles.forEach((tile) => {
      this.gameTileById.set(tile.id, tile);
    });

    this.layout = opts.layout;

    this.layoutCards = opts.layoutCards;
    this.layoutCards.forEach((card) => {
      this.layoutCardById.set(card.id, card);
    });

    this.maze = opts.maze;

    this.mazeCards = opts.mazeCards;
    this.mazeCards.forEach((card) => {
      this.mazeCardById.set(card.id, card);
    });

    this.mazeChips = opts.mazeChips;
    this.mazeChips.forEach((chip) => {
      this.mazeChipById.set(chip.id, chip);
    });

    this.mazeTiles = opts.mazeTiles;
    this.mazeTiles.forEach((tile) => {
      this.mazeTileById.set(tile.id, tile);
    });

    this.mazePaths = opts.mazePaths;
    this.mazePaths.forEach((path) => {
      this.mazePathById.set(path.id, path);
    });

    this.cardColors = opts.cardColors;
    this.cardColors.forEach((color) => {
      this.cardColorById.set(color.id, color);
    });

    this.cardSpins = opts.cardSpins;
    this.cardSpins.forEach((spin) => {
      this.cardSpinById.set(spin.id, spin);
    });
  }

  getPackCardData(packCardId: number): PackCardData {
    return new PackCardData(packCardId, this);
  }
}

// export

export const getPackData = async (packId: number, db: DbClient): Promise<PackData> => {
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
  if (gameCards.length !== PACK_CARDS) {
    throw new Error(`Pack ${packId} should have ${PACK_CARDS} game cards`);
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

  const mazePaths = await db.query.mazePathTable.findMany({
    where: (mazePaths, { inArray, or, and, isNotNull }) => or(
      inArray(mazePaths.tile_1_id, mazeTileIds),
      and(
        isNotNull(mazePaths.tile_2_id),
        inArray(mazePaths.tile_2_id, mazeTileIds)
      ),
    ),
  });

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

  return new PackData({
    pack,
    packCards,

    gameCards,
    gameRoles,
    gamePowers,
    gameTiles,

    layout,
    layoutCards,

    maze,
    mazeCards,
    mazeChips,
    mazeTiles,
    mazePaths,

    cardColors,
    cardSpins,
  });
};
