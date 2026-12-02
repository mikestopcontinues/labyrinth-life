// import

import type {
  CardColorSelect,
  CardSpinSelect,
  GameCardSelect,
  GamePowerSelect,
  GameRoleSelect,
  GameTileSelect,
  LayoutCardSelect,
  LayoutSelect,
  LayoutTileSelect,
  MazeCardSelect,
  MazeChipSelect,
  MazePathSelect,
  MazeSelect,
  MazeTileSelect,
  PackCardSelect,
  PackSelect,
} from 'db';
import { PackCardData } from './packCardData';
import { uniqueItemsBy } from 'utils/rambo';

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
  layoutTiles: LayoutTileSelect[];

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

  readonly layoutTiles: LayoutTileSelect[];
  readonly layoutTileById = new Map<number, LayoutTileSelect>();

  readonly maze: MazeSelect;
  readonly mazeCards: MazeCardSelect[];
  readonly mazeCardById = new Map<number, MazeCardSelect>();
  readonly mazeTiles: MazeTileSelect[];
  readonly mazeTileById = new Map<number, MazeTileSelect>();
  readonly mazeTilesByCardId = new Map<number, MazeTileSelect[]>();
  readonly mazePaths: MazePathSelect[];
  readonly mazePathById = new Map<number, MazePathSelect>();
  readonly mazePathsByTileId = new Map<number, Set<MazePathSelect>>();
  readonly mazeChips: MazeChipSelect[];
  readonly mazeChipById = new Map<number, MazeChipSelect>();

  readonly cardColors: CardColorSelect[];
  readonly cardColorById = new Map<number, CardColorSelect>();
  readonly cardSpins: CardSpinSelect[];
  readonly cardSpinById = new Map<number, CardSpinSelect>();

  constructor(opts: PackDataOpts) {
    this.pack = opts.pack;

    this.packCards = opts.packCards;
    for (const card of this.packCards) {
      this.packCardById.set(card.id, card);
    }

    this.gameCards = opts.gameCards;
    for (const card of this.gameCards) {
      this.gameCardById.set(card.id, card);
    }

    this.gameRoles = opts.gameRoles;
    for (const role of this.gameRoles) {
      this.gameRoleById.set(role.id, role);
    }

    this.gamePowers = opts.gamePowers;
    for (const power of this.gamePowers) {
      this.gamePowerById.set(power.id, power);
    }

    this.gameTiles = opts.gameTiles;
    for (const tile of this.gameTiles) {
      this.gameTileById.set(tile.id, tile);
    }

    this.layout = opts.layout;

    this.layoutCards = opts.layoutCards;
    for (const card of this.layoutCards) {
      this.layoutCardById.set(card.id, card);
    }

    this.layoutTiles = opts.layoutTiles;
    for (const tile of this.layoutTiles) {
      this.layoutTileById.set(tile.id, tile);
    }

    this.maze = opts.maze;

    this.mazeCards = opts.mazeCards;
    for (const card of this.mazeCards) {
      this.mazeCardById.set(card.id, card);
    }

    this.mazeChips = opts.mazeChips;
    for (const chip of this.mazeChips) {
      this.mazeChipById.set(chip.id, chip);
    }

    this.mazeTiles = opts.mazeTiles;
    for (const tile of this.mazeTiles) {
      this.mazeTileById.set(tile.id, tile);
      let cardTiles = this.mazeTilesByCardId.get(tile.maze_card_id);
      if (!cardTiles) {
        cardTiles = [];
        this.mazeTilesByCardId.set(tile.maze_card_id, cardTiles);
      }
      cardTiles.push(tile);
    }

    this.mazePaths = uniqueItemsBy(opts.mazePaths, (p) => p.id);
    for (const path of this.mazePaths) {
      this.mazePathById.set(path.id, path);
      this.indexMazePathTile(path.tile_1_id, path);
      if (path.tile_2_id !== null) {
        this.indexMazePathTile(path.tile_2_id, path);
      }
    }

    this.cardColors = opts.cardColors;
    for (const color of this.cardColors) {
      this.cardColorById.set(color.id, color);
    }

    this.cardSpins = opts.cardSpins;
    for (const spin of this.cardSpins) {
      this.cardSpinById.set(spin.id, spin);
    }
  }

  private indexMazePathTile(tileId: number, path: MazePathSelect): void {
    let paths = this.mazePathsByTileId.get(tileId);
    if (!paths) {
      paths = new Set();
      this.mazePathsByTileId.set(tileId, paths);
    }
    paths.add(path);
  }

  getPackCardData(packCardId: number): PackCardData {
    return new PackCardData(packCardId, this);
  }

  *packCardData(): Generator<PackCardData> {
    for (const packCard of this.packCards) {
      yield this.getPackCardData(packCard.id);
    }
  }
}
