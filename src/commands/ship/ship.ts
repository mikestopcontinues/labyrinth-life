// import

import assert from 'node:assert';
import path from 'node:path';
import { PACK_CARDS } from 'db';
import sharp from 'sharp';
import { buildTgcUrl, createTgcClient } from './tgcClient';

// vars

const DEFAULT_BASE_URL = 'https://www.thegamecrafter.com/api';
const DEFAULT_CONCURRENCY = 4;

// types

export type ShipConfig = {
  username: string;
  sessionId: string;
  deckId: string;
  baseUrl?: string;
  buildDir?: string;
  folderName?: string;
  cardCount?: number;
  concurrency?: number;
};

export type ShipDeps = {
  fetch?: typeof globalThis.fetch;
  rasterize?: (file: string) => Promise<Buffer>;
  log?: Pick<Console, 'info' | 'log'>;
};

export type ShipOpts = Partial<ShipConfig> & {
  deps?: ShipDeps;
};

// fns

const defaultRasterize = async (file: string): Promise<Buffer> => {
  return await sharp(file, {
    limitInputPixels: false,
  })
    .resize(1200, 1050)
    .png({
      compressionLevel: 9,
      quality: 100,
      effort: 10,
    })
    .toBuffer();
};

const runWithConcurrency = async <T>(
  items: readonly T[],
  concurrency: number,
  worker: (item: T) => Promise<void>,
): Promise<void> => {
  let nextIdx = 0;
  const workerCount = Math.min(Math.max(1, concurrency), items.length);

  const runWorker = async (): Promise<void> => {
    if (nextIdx >= items.length) return;
    const item = items[nextIdx++]!;
    await worker(item);
    await runWorker();
  };

  await Promise.all(Array.from({ length: workerCount }, () => runWorker()));
};

export const resolveShipConfig = (
  opts: ShipOpts = {},
  env: Record<string, string | undefined> = process.env,
): Required<ShipConfig> => {
  const username = opts.username ?? env['TGC_USERNAME'];
  const sessionId = opts.sessionId ?? env['TGC_SESSION_ID'];
  const deckId = opts.deckId ?? env['TGC_DECK_ID'];

  assert(username, 'TGC_USERNAME is required');
  assert(sessionId, 'TGC_SESSION_ID is required');
  assert(deckId, 'TGC_DECK_ID is required');

  return {
    username,
    sessionId,
    deckId,
    baseUrl: opts.baseUrl ?? DEFAULT_BASE_URL,
    buildDir: opts.buildDir ?? './build',
    folderName: opts.folderName ?? 'labyrinth-life-cards',
    cardCount: opts.cardCount ?? PACK_CARDS,
    concurrency: opts.concurrency ?? DEFAULT_CONCURRENCY,
  };
};

// export

export { buildTgcUrl };

export async function ship(opts: ShipOpts = {}): Promise<void> {
  const config = resolveShipConfig(opts);
  const rasterize = opts.deps?.rasterize ?? defaultRasterize;
  const log = opts.deps?.log ?? console;

  const client = createTgcClient({
    baseUrl: config.baseUrl,
    sessionId: config.sessionId,
    username: config.username,
    fetch: opts.deps?.fetch,
  });

  log.info(`Starting ship process for deck ${config.deckId}`);

  const cards = await client.getDeckCards(config.deckId);
  if (cards.length) {
    log.info(`Deleting ${cards.length} cards`);
    await runWithConcurrency(cards, config.concurrency, (card) => client.deleteCard(card.id));
  }

  const folder = await client.upsertFolder(config.folderName);
  const files = await client.getFolderFiles(folder.id);
  if (files.length) {
    log.info(`Deleting ${files.length} card files`);
    await runWithConcurrency(files, config.concurrency, (file) => client.deleteFile(file.id));
  }

  const cardIndices = Array.from({ length: config.cardCount }, (_, idx) => idx + 1);

  await runWithConcurrency(cardIndices, config.concurrency, async (cardNum) => {
    const id = String(cardNum).padStart(3, '0');
    log.info(`Creating card ${id}`);

    const gameFilePath = `${config.buildDir}/game/game-${id}.svg`;
    const mazeFilePath = `${config.buildDir}/maze/maze-${id}.svg`;

    const [gamePng, mazePng] = await Promise.all([
      rasterize(gameFilePath),
      rasterize(mazeFilePath),
    ]);

    const [gameFile, mazeFile] = await Promise.all([
      client.uploadFile(path.basename(gameFilePath), gamePng, folder.id),
      client.uploadFile(path.basename(mazeFilePath), mazePng, folder.id),
    ]);

    await Promise.all([
      client.createCard(id, gameFile.id, mazeFile.id, config.deckId),
      cardNum === 1 ? client.updateDeckBack(config.deckId, mazeFile.id) : undefined,
    ]);
  });

  log.log('fin.');
}
