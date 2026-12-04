// import

import {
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
} from 'commands/seed/seed';
import { createMazeCardGrid, createMazeTileGrid, MazeWalker } from 'maze/mazeGrid';
import { createMazeCards } from 'commands/pack/createMazeCards';
import { createMazePaths, createMazeTiles } from 'commands/pack/createMazeTiles';
import { createPackCards } from 'commands/pack/createPackCards';
import { PackData, type PackDataOpts } from './packData';
import { seedRandom } from 'utils/random';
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

// fns

export const createSmallPackDataOpts = (seed = 'fixture-seed'): PackDataOpts => {
  const rng = seedRandom(seed);

  const cardSpins: CardSpinSelect[] = createCardSpins().map((s, i) => ({ ...s, id: i + 1 }));
  const cardColors: CardColorSelect[] = createCardColors().map((c, i) => ({ ...c, id: i + 1 }));
  const gamePowers: GamePowerSelect[] = createGamePowers(cardColors).map((p, i) => ({
    ...p,
    id: i + 1,
  }));
  const gameRoles: GameRoleSelect[] = createGameRoles(gamePowers).map((r, i) => ({
    ...r,
    canon: true,
    id: i + 1,
  }));
  const gameTiles: GameTileSelect[] = createGameTiles().map((t, i) => ({ ...t, id: i + 1 }));
  const gameCards: GameCardSelect[] = createGameCards(gameTiles).map((c, i) => ({
    ...c,
    id: i + 1,
  }));
  const mazeChips: MazeChipSelect[] = createMazeChips(cardColors).map((c, i) => ({
    ...c,
    id: i + 1,
  }));
  const layout: LayoutSelect = { ...createLayouts()[0]!, canon: true, id: 1 };
  const layoutTiles: LayoutTileSelect[] = createLayoutTiles().map((t, i) => ({ ...t, id: i + 1 }));

  const layoutCards: LayoutCardSelect[] = [
    {
      id: 1,
      layout_id: layout.id,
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
      id: 2,
      layout_id: layout.id,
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
  ];

  const maze: MazeSelect = { id: 1, layout_id: layout.id, canon: true };
  const cardGrid = createMazeCardGrid(maze, layoutCards);

  const mazeCardInserts = createMazeCards(cardGrid, mazeChips, rng);
  const mazeCards: MazeCardSelect[] = mazeCardInserts.map(({ hex, insert }, i) => {
    const id = i + 1;
    hex.id = id;
    return { ...insert, logo_spin: hex.logoSpin, id };
  });

  const tileGrid = createMazeTileGrid(cardGrid, layoutTiles);
  const walker = new MazeWalker(tileGrid, rng);
  walker.make();

  const mazeTiles: MazeTileSelect[] = createMazeTiles(tileGrid).map(({ hex, insert }, i) => {
    const id = i + 1;
    hex.id = id;
    return { ...insert, id };
  });
  const mazePaths: MazePathSelect[] = createMazePaths(tileGrid).map(({ path, insert }, i) => {
    const id = i + 1;
    path.id = id;
    return { id, tile_1_id: insert.tile_1_id, tile_2_id: insert.tile_2_id ?? null };
  });

  const pack: PackSelect = { id: 1, name: 'Small Fixture Pack', canon: true, seed: null };
  const packCards: PackCardSelect[] = mazeCards.map((mc, i) => ({
    id: i + 1,
    pack_id: pack.id,
    game_role_id: gameRoles[i]!.id,
    game_card_id: gameCards.filter((c) => c.allowed)[i]!.id,
    maze_card_id: mc.id,
    game_role_spin_id: cardSpins[i % cardSpins.length]!.id,
    game_card_spin_id: cardSpins[(i + 1) % cardSpins.length]!.id,
    maze_card_spin_id: cardSpins[(i + 2) % cardSpins.length]!.id,
  }));

  return {
    pack,
    packCards,
    gameCards,
    gameTiles,
    gameRoles,
    gamePowers,
    layout,
    layoutCards,
    layoutTiles,
    maze,
    mazeCards,
    mazeTiles,
    mazePaths,
    mazeChips,
    cardColors,
    cardSpins,
  };
};

export const createSmallPackData = (seed = 'fixture-seed'): PackData => {
  return new PackData(createSmallPackDataOpts(seed));
};

export const createFullSeedData = () => {
  const cardSpins: CardSpinSelect[] = createCardSpins().map((s, i) => ({ ...s, id: i + 1 }));
  const cardColors: CardColorSelect[] = createCardColors().map((c, i) => ({ ...c, id: i + 1 }));
  const gamePowers: GamePowerSelect[] = createGamePowers(cardColors).map((p, i) => ({
    ...p,
    id: i + 1,
  }));
  const gameRoles: GameRoleSelect[] = createGameRoles(gamePowers).map((r, i) => ({
    ...r,
    canon: true,
    id: i + 1,
  }));
  const gameTiles: GameTileSelect[] = createGameTiles().map((t, i) => ({ ...t, id: i + 1 }));
  const gameCards: GameCardSelect[] = createGameCards(gameTiles).map((c, i) => ({
    ...c,
    id: i + 1,
  }));
  const mazeChips: MazeChipSelect[] = createMazeChips(cardColors).map((c, i) => ({
    ...c,
    id: i + 1,
  }));
  const layout: LayoutSelect = { ...createLayouts()[0]!, canon: true, id: 1 };
  const layoutCards: LayoutCardSelect[] = createLayoutCards(layout).map((c, i) => ({
    edge_nn: null,
    edge_ne: null,
    edge_se: null,
    edge_ss: null,
    edge_sw: null,
    edge_nw: null,
    ...c,
    id: i + 1,
  }));
  const layoutTiles: LayoutTileSelect[] = createLayoutTiles().map((t, i) => ({ ...t, id: i + 1 }));

  return {
    cardSpins,
    cardColors,
    gamePowers,
    gameRoles,
    gameTiles,
    gameCards,
    mazeChips,
    layout,
    layoutCards,
    layoutTiles,
    createPackCards,
  };
};
