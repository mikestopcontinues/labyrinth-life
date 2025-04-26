// import

import { db, gameTileTable, gameCardTable, gamePowerTable, mazeChipTable, cardSpinTable, cardColorTable, layoutTable, layoutCardTable, gameRoleTable, mazeTable, mazeCardTable, layoutTileTable, mazeTileTable, mazePathTable, packTable, packCardTable } from 'db';
import { seedCardColors } from './seedCardColors';
import { seedCardSpins } from './seedCardSpins';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedLayoutCards } from './seedLayoutCards';
import { seedMazeChips } from './seedMazeChips';
import { seedLayouts } from './seedLayouts';
import { seedGamePowers } from './seedGamePowers';
import { seedGameRoles } from './seedGameRoles';
import { seedMazes } from './seedMazes';
import { seedMazeCards } from './seedMazeCards';
import { seedLayoutTiles } from './seedLayoutTiles';
import { seedMazeTiles } from './seedMazeTiles';
import { createMazeCardGrid, createMazeTileGrid } from 'maze/mazeGrid';
import { seedPacks } from './seedPacks';
import { seedPackCards } from './seedPackCards';

// run

await seed();

async function seed() {
  const spins = await seedCardSpins(db, cardSpinTable);
  const colors = await seedCardColors(db, cardColorTable);

  const gamePowers = await seedGamePowers(db, gamePowerTable, colors);
  const gameRoles = await seedGameRoles(db, gameRoleTable, gamePowers);

  const gameTiles = await seedGameTiles(db, gameTileTable);
  const gameCards = await seedGameCards(db, gameCardTable, gameTiles);

  const layout = await seedLayouts(db, layoutTable);
  const layoutCards = await seedLayoutCards(db, layoutCardTable, layout);
  const layoutTiles = await seedLayoutTiles(db, layoutTileTable);

  const maze = await seedMazes(db, mazeTable, layout);
  const mazeChips = await seedMazeChips(db, mazeChipTable, colors);
  const mazeCardGrid = createMazeCardGrid(maze, layoutCards);
  const mazeTileGrid = createMazeTileGrid(mazeCardGrid, layoutTiles);
  const mazeCards = await seedMazeCards(db, mazeCardTable, mazeCardGrid, mazeChips);
  await seedMazeTiles(db, mazeTileTable, mazePathTable, mazeTileGrid);

  const pack = await seedPacks(db, packTable);
  await seedPackCards(db, packCardTable, pack, gameCards, mazeCards, gameRoles, spins, gameTiles, gamePowers);
}
