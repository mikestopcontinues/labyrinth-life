// import

import { db, type DbClient } from 'db';
import { readPackData } from 'model/readPackData';
import { drawGameCard } from './drawGameCard';
import { drawCardOpts } from './drawBaseCard';
import { writeSvg } from './svg';
import { drawMazeCard } from './drawMazeCard';
import fs from 'node:fs/promises';

// fns

// export

await draw(db, 1);

export async function draw(
  db: DbClient,
  packId: number,
): Promise<void> {
  const packData = await readPackData(packId, db);

  if (await fs.stat('./.out').catch(() => false)) {
    await fs.rmdir('./.out', { recursive: true });
  }

  let i = 1;
  for (const cardData of packData.packCardData()) {
    const id = `${i++}`.padStart(3, '0');
    const powers = cardData.gamePowers
      .map(p => p.name).sort().join('-');

    const gameCard = drawGameCard(drawCardOpts, cardData);
    await writeSvg(`./.out/game/${id}-${powers}.svg`, gameCard);

    const mazeCard = drawMazeCard(drawCardOpts, cardData);
    await writeSvg(`./.out/maze/${id}-${powers}.svg`, mazeCard);
  }
}

export {};
