// import

import { db } from './client';
import { gameTile, gameCard, rolePower, mazeChip, cardSpin, cardColor, layout, layoutCard } from './schema';
import { seedCardColors } from './seedCardColors';
import { seedCardSpins } from './seedCardSpins';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedMazeChips } from './seedMazeChips';
import { seedMazeLayouts } from './seedMazeLayouts';
import { seedRolePowers } from './seedRolePowers';
// fns

// run

await seed();

async function seed() {
  const colors = await seedCardColors(db, cardColor);
  const gameTiles = await seedGameTiles(db, gameTile);
  await seedCardSpins(db, cardSpin);
  await seedRolePowers(db, rolePower, colors);
  await seedGameCards(db, gameCard, gameTiles);
  await seedMazeChips(db, mazeChip, colors);
  await seedMazeLayouts(db, layout, layoutCard);
}
