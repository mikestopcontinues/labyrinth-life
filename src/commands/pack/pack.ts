// import

import assert from 'node:assert';
import {
  mazeTable,
  packTable,
  packCardTable,
  type DbClient,
  type MazeSelect,
  type PackSelect,
} from 'db';
import { seedMazeCards, createMazeCards } from './createMazeCards';
import { seedMazeTiles, createMazePaths, createMazeTiles } from './createMazeTiles';
import { createMazeCardGrid, createMazeTileGrid } from 'maze/mazeGrid';
import { createPackCards } from './createPackCards';
import { seedRandom, unseeded, type Random } from 'utils/random';

// fns

export const createMazeInstance = async (
  db: DbClient,
  canon = false,
  rng: Random = unseeded,
): Promise<MazeSelect> => {
  const layout = await db.query.layoutTable.findFirst();
  assert(layout, 'Layout not found');

  const [layoutCards, layoutTiles, mazeChips] = await Promise.all([
    db.query.layoutCardTable.findMany({
      where: (fields, { eq }) => eq(fields.layout_id, layout.id),
    }),
    db.query.layoutTileTable.findMany(),
    db.query.mazeChipTable.findMany(),
  ]);

  const [maze] = await db
    .insert(mazeTable)
    .values({ layout_id: layout.id, canon })
    .returning()
    .all();
  assert(maze, 'Maze not created');

  const mazeCardGrid = createMazeCardGrid(maze, layoutCards);
  await seedMazeCards(db, mazeCardGrid, mazeChips, rng);
  const mazeTileGrid = createMazeTileGrid(mazeCardGrid, layoutTiles);
  await seedMazeTiles(db, mazeTileGrid, rng);

  return maze;
};

export const createPackInstance = async (
  db: DbClient,
  maze: MazeSelect,
  name: string,
  canon = false,
  rng: Random = unseeded,
  seed?: string,
): Promise<PackSelect> => {
  const deps = await Promise.all([
    db.query.cardSpinTable.findMany(),
    db.query.gameRoleTable.findMany(),
    db.query.gamePowerTable.findMany(),
    db.query.gameTileTable.findMany(),
    db.query.gameCardTable.findMany(),
    db.query.mazeCardTable.findMany({
      where: (fields, { eq }) => eq(fields.maze_id, maze.id),
    }),
  ]);

  const [createdPack] = await db
    .insert(packTable)
    .values({ name, canon, seed: seed ?? null })
    .returning()
    .all();
  assert(createdPack, 'Pack not created');

  await db
    .insert(packCardTable)
    .values(createPackCards(createdPack, ...deps, rng))
    .returning()
    .all();

  return createdPack;
};

// export

export async function pack(
  db: DbClient,
  name: string,
  canon = false,
  rng?: Random,
  seed?: string,
): Promise<PackSelect> {
  if (seed) {
    const existing = await db.query.packTable.findFirst({
      where: (fields, { eq }) => eq(fields.seed, seed),
    });
    if (existing) {
      return existing;
    }
  }

  const effectiveRng = rng ?? (seed ? seedRandom(seed) : unseeded);
  const maze = await createMazeInstance(db, canon, effectiveRng);
  return await createPackInstance(db, maze, name, canon, effectiveRng, seed);
}

export {
  createMazeCardGrid,
  createMazeCards,
  createMazePaths,
  createMazeTileGrid,
  createMazeTiles,
  createPackCards,
};
