// import

import { db, type DbClient } from 'db';
import { readPackData } from 'model/readPackData';
import { drawGameCard } from './drawGameCard';
import { drawCardOpts } from './drawBaseCard';
import { writeSvg } from './svg';
import { drawMazeCard } from './drawMazeCard';
import fs from 'node:fs/promises';
import { drawStyleGuide } from './drawStyleGuide';

// vars

const outDir = './build';

// export

await draw(db, 1);

export async function draw(
  db: DbClient,
  packId: number,
): Promise<void> {
  const packData = await readPackData(packId, db);

  if (await fs.stat(outDir).catch(() => false)) {
    await fs.rm(outDir, { recursive: true });
  }

  const guide = drawStyleGuide(drawCardOpts, packData);
  await writeSvg(`${outDir}/style-guide.svg`, guide);

  let i = 1;
  for (const cardData of packData.packCardData()) {
    const id = `${i++}`.padStart(3, '0');
    const filename = `${id}`;

    const gameCard = drawGameCard(drawCardOpts, cardData);
    await writeSvg(`${outDir}/game/game-${filename}.svg`, gameCard);

    const mazeCard = drawMazeCard(drawCardOpts, cardData);
    await writeSvg(`${outDir}/maze/maze-${filename}.svg`, mazeCard);
  }
}

export {};
