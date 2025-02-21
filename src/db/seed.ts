// import

import { db } from './client';
import { gameTileTable, gameCardTable, rolePowerTable, mazeChipTable, cardSpinTable, cardColorTable, layoutTable, layoutCard, roleTable } from './schema';
import { seedCardColors } from './seedCardColors';
import { seedCardSpins } from './seedCardSpins';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedLayoutCards } from './seedLayoutCards';
import { seedMazeChips } from './seedMazeChips';
import { seedLayouts } from './seedLayouts';
import { seedRolePowers } from './seedRolePowers';
import { seedRoles } from './seedRoles';

// run

await seed();

async function seed() {
  await seedCardSpins(db, cardSpinTable);
  const colors = await seedCardColors(db, cardColorTable);

  const rolePowers = await seedRolePowers(db, rolePowerTable, colors);
  await seedRoles(db, roleTable, rolePowers);

  const gameTiles = await seedGameTiles(db, gameTileTable);
  await seedGameCards(db, gameCardTable, gameTiles);

  await seedMazeChips(db, mazeChipTable, colors);
  const honeycomb = await seedLayouts(db, layoutTable);
  await seedLayoutCards(db, layoutCard, honeycomb);
}
