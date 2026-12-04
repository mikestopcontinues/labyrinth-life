// import

import assert from 'node:assert';
import { CANONICAL_THEME, type ResolvedTheme } from '@labyrinth-life/engine';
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

// export

export async function seed(db: DbClient, theme: ResolvedTheme = CANONICAL_THEME): Promise<void> {
  const [, colors, gameTiles, layouts] = await db.batch([
    db.insert(table.cardSpin).values(createCardSpins()).returning(),
    db.insert(table.cardColor).values(createCardColors(theme)).returning(),
    db.insert(table.gameTile).values(createGameTiles()).returning(),
    db.insert(table.layout).values(createLayouts()).returning(),
    db.insert(table.layoutTile).values(createLayoutTiles()).returning(),
  ]);

  const [layout] = layouts;
  assert(layout, 'Must seed at least one layout');

  const [gamePowers] = await db.batch([
    db.insert(table.gamePower).values(createGamePowers(colors, theme)).returning(),
    db.insert(table.gameCard).values(createGameCards(gameTiles)).returning(),
    db.insert(table.mazeChip).values(createMazeChips(colors)).returning(),
    db.insert(table.layoutCard).values(createLayoutCards(layout)).returning(),
  ]);

  await db.insert(table.gameRole).values(createGameRoles(gamePowers, theme)).returning().all();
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
