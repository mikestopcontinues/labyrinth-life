// import

import { type CardColorSelect, type CardSpinSelect, type GameCardSelect, type GamePowerSelect, type GameRoleSelect, type GameTileSelect, type LayoutCardSelect, type LayoutSelect, type LayoutTileSelect, type MazeCardSelect, type MazeChipSelect, type MazePathSelect, type MazeSelect, type MazeTileSelect, type PackCardSelect, type PackSelect } from 'db';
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

    this.layoutTiles = opts.layoutTiles;
    this.layoutTiles.forEach((tile) => {
      this.layoutTileById.set(tile.id, tile);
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

    this.mazePaths = uniqueItemsBy(opts.mazePaths, p => p.id);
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

  * packCardData(): Generator<PackCardData> {
    for (const packCard of this.packCards) {
      yield this.getPackCardData(packCard.id);
    }
  }
}
