// import

import fs from 'node:fs/promises';
import type { DbClient } from 'db';
import { readPackData } from 'model/readPackData';
import { drawGameCard } from './drawGameCard';
import { drawCardOpts, type DrawCardOpts } from './drawBaseCard';
import { stringifySvg } from './svg';
import { drawMazeCard } from './drawMazeCard';
import { drawStyleGuide } from './drawStyleGuide';

// types

export type DrawOpts = {
  outDir?: string;
  cardOpts?: DrawCardOpts;
};

// vars

const defaultOutDir = './build';

// export

export async function draw(db: DbClient, packId: number, opts: DrawOpts = {}): Promise<void> {
  const { outDir = defaultOutDir, cardOpts = drawCardOpts } = opts;
  const packData = await readPackData(packId, db);

  await fs.rm(outDir, { recursive: true, force: true });
  await Promise.all([
    fs.mkdir(`${outDir}/game`, { recursive: true }),
    fs.mkdir(`${outDir}/maze`, { recursive: true }),
  ]);

  const writes: Array<Promise<void>> = [];

  const guide = drawStyleGuide(cardOpts, packData);
  writes.push(
    stringifySvg(guide).then((markup) => fs.writeFile(`${outDir}/style-guide.svg`, markup)),
  );

  let i = 1;
  for (const cardData of packData.packCardData()) {
    const filename = String(i++).padStart(3, '0');
    const gameCard = drawGameCard(cardOpts, cardData);
    const mazeCard = drawMazeCard(cardOpts, cardData);

    writes.push(
      stringifySvg(gameCard).then((markup) =>
        fs.writeFile(`${outDir}/game/game-${filename}.svg`, markup),
      ),
      stringifySvg(mazeCard).then((markup) =>
        fs.writeFile(`${outDir}/maze/maze-${filename}.svg`, markup),
      ),
    );
  }

  await Promise.all(writes);
}
