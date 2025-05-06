// import

import { table, type DbClient } from 'db';
import { createCardColors } from './seedCardColors';
import { createCardSpins } from './seedCardSpins';
import { createGameCards } from './seedGameCards';
import { createGameTiles } from './seedGameTiles';
import { createLayoutCards } from './seedLayoutCards';
import { createMazeChips } from './seedMazeChips';
import { createLayouts } from './seedLayouts';
import { createGamePowers } from './seedGamePowers';
import { createGameRoles } from './seedGameRoles';
import { createLayoutTiles } from './seedLayoutTiles';
import assert from 'node:assert';

// export

export async function seed(db: DbClient) {
  const spins = await db.insert(table.cardSpin)
    .values(createCardSpins()).returning().all();
  const colors = await db.insert(table.cardColor)
    .values(createCardColors()).returning().all();

  const gamePowers = await db.insert(table.gamePower)
    .values(createGamePowers(colors)).returning().all();
  const gameRoles = await db.insert(table.gameRole)
    .values(createGameRoles(gamePowers)).returning().all();

  const gameTiles = await db.insert(table.gameTile)
    .values(createGameTiles()).returning().all();
  const gameCards = await db.insert(table.gameCard)
    .values(createGameCards(gameTiles)).returning().all();

  const mazeChips = await db.insert(table.mazeChip)
    .values(createMazeChips(colors)).returning().all();

  const [layout] = await db.insert(table.layout)
    .values(createLayouts()).returning().all();
  assert(layout, 'Must seed at least one layout');

  const layoutCards = await db.insert(table.layoutCard)
    .values(createLayoutCards(layout)).returning().all();
  const layoutTiles = await db.insert(table.layoutTile)
    .values(createLayoutTiles()).returning().all();
}

export {
  createCardColors,
  createCardSpins,
  createGameCards,
  createGameTiles,
  createLayoutCards,
  createMazeChips,
  createLayouts,
  createGamePowers,
  createGameRoles,
  createLayoutTiles,
};
