// import

import { db, type DbClient } from 'db';
import { readPackData } from 'model/readPackData';
import { drawGameCard } from './drawGameCard';
import { drawCardOpts } from './drawBaseCard';
import { writeSvg } from './svg';

// fns

// export

await draw(db, 1);

export async function draw(
  db: DbClient,
  packId: number,
): Promise<void> {
  const packData = await readPackData(packId, db);

  for (const cardData of packData.packCardData()) {
    const id = cardData.gamePowers
      .map(p => p.name)
      .sort().join('-');

    const gameCard = drawGameCard(drawCardOpts, cardData);
    await writeSvg(`./.out/game-${id}.svg`, gameCard, {
      optimize: false,
      format: true,
    });
  }
}

export {};
