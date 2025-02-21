// import

import { db } from './client';
import { gameTile, gameCard, rolePower, mazeChip, cardSpin, cardColor, layout, layoutCard, role } from './schema';
import { seedCardColors } from './seedCardColors';
import { seedCardSpins } from './seedCardSpins';
import { seedGameCards } from './seedGameCards';
import { seedGameTiles } from './seedGameTiles';
import { seedMazeChips } from './seedMazeChips';
import { seedMazeLayouts } from './seedMazeLayouts';
import { seedRolePowers } from './seedRolePowers';
import { seedRoles } from './seedRoles';
// fns

// run

await seed();

async function seed() {
  await seedCardSpins(db, cardSpin);
  const colors = await seedCardColors(db, cardColor);

  const rolePowers = await seedRolePowers(db, rolePower, colors);
  await seedRoles(db, role, rolePowers);

  const gameTiles = await seedGameTiles(db, gameTile);
  await seedGameCards(db, gameCard, gameTiles);

  await seedMazeChips(db, mazeChip, colors);
  await seedMazeLayouts(db, layout, layoutCard);
}
