// import

import { type DbClient } from 'db';
import { readPackData } from 'model/readPackData';
import { drawGameCard } from './drawGameCard';
import { drawCardOpts, type DrawCardOpts } from './drawBaseCard';
import { writeSvg } from './svg';
import { drawMazeCard } from './drawMazeCard';
import fs from 'node:fs/promises';
import { drawStyleGuide } from './drawStyleGuide';

// types

export type DrawOpts = {
  outDir?: string;
  cardOpts?: DrawCardOpts;
};

// vars

const defaultOutDir = './build';

// export

export async function draw(
  db: DbClient,
  packId: number,
  opts: DrawOpts = {},
): Promise<void> {
  const { outDir = defaultOutDir, cardOpts = drawCardOpts } = opts;
  const packData = await readPackData(packId, db);

  if (await fs.stat(outDir).catch(() => false)) {
    await fs.rm(outDir, { recursive: true });
  }

  const guide = drawStyleGuide(cardOpts, packData);
  await writeSvg(`${outDir}/style-guide.svg`, guide);

  let i = 1;
  for (const cardData of packData.packCardData()) {
    const id = `${i++}`.padStart(3, '0');
    const filename = `${id}`;

    const gameCard = drawGameCard(cardOpts, cardData);
    await writeSvg(`${outDir}/game/game-${filename}.svg`, gameCard);

    const mazeCard = drawMazeCard(cardOpts, cardData);
    await writeSvg(`${outDir}/maze/maze-${filename}.svg`, mazeCard);
  }
}
