// import

import { db, gameTileTable, gameCardTable, rolePowerTable, mazeChipTable, cardSpinTable, cardColorTable, layoutTable, layoutCardTable, roleTable, mazeTable, mazeCardTable } from 'db';
import { seedCardColors } from './seedCardColors';
import { seedCardSpins } from './seedCardSpins';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedLayoutCards } from './seedLayoutCards';
import { seedMazeChips } from './seedMazeChips';
import { seedLayouts } from './seedLayouts';
import { seedRolePowers } from './seedRolePowers';
import { seedRoles } from './seedRoles';
import { seedMazes } from './seedMazes';
import { seedMazeCards } from './seedMazeCards';

// run

await seed();

async function seed() {
  await seedCardSpins(db, cardSpinTable);
  const colors = await seedCardColors(db, cardColorTable);

  const rolePowers = await seedRolePowers(db, rolePowerTable, colors);
  await seedRoles(db, roleTable, rolePowers);

  const gameTiles = await seedGameTiles(db, gameTileTable);
  await seedGameCards(db, gameCardTable, gameTiles);

  const layout = await seedLayouts(db, layoutTable);
  const layoutCards = await seedLayoutCards(db, layoutCardTable, layout);

  const maze = await seedMazes(db, mazeTable, layout);
  const mazeChips = await seedMazeChips(db, mazeChipTable, colors);
  const mazeCards = await seedMazeCards(db, mazeCardTable, maze, layoutCards, mazeChips);
}
