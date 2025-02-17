// import

import { db } from './client';
import { gameTile, gameCard, rolePower, mazeChip } from './schema';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedMazeChips } from './seedMazeChips';
import { seedRolePowers } from './seedRolePowers';
// fns

// run

await seed();

async function seed() {
  await seedRolePowers(db, rolePower);
  const gameTiles = await seedGameTiles(db, gameTile);
  await seedGameCards(db, gameCard, gameTiles);
  await seedMazeChips(db, mazeChip);
}
