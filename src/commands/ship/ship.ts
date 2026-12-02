// import

import { PACK_CARDS, type DbClient } from 'db';
import * as v from 'valibot';
import sharp from 'sharp';
import assert from 'assert';

// vars

const defaultBaseUrl = `https://www.thegamecrafter.com/api`;

// types

type Stringable = string | number | boolean;
type Params = Record<string, Stringable | Stringable[]>;

export type ShipConfig = {
  username: string;
  sessionId: string;
  deckId: string;
  baseUrl?: string;
  buildDir?: string;
  folderName?: string;
  cardCount?: number;
};

export type ShipDeps = {
  fetch?: typeof globalThis.fetch;
  rasterize?: (file: string) => Promise<Buffer>;
  log?: Pick<Console, 'info' | 'log'>;
};

export type ShipOpts = Partial<ShipConfig> & {
  deps?: ShipDeps;
};

type TgcRes<T> = {
  result: T;
};
type TgcPageRes<T> = {
  items: T[];
  paging: TgcPageOutput;
};

// models

const TgcPageSchema = v.object({
  total_pages: v.number(),
  items_per_page: v.pipe(v.string(), v.transform(v => parseInt(v))),
  previous_page_number: v.number(),
  page_number: v.pipe(v.string(), v.transform(v => parseInt(v))),
  next_page_number: v.number(),
  total_items: v.number(),
});
type TgcPageOutput = v.InferOutput<typeof TgcPageSchema>;

const getTgcPageResSchema = <
  S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>,
>(schema: S) => {
  return v.object({
    items: v.array(schema),
    paging: TgcPageSchema,
  });
};

const CardSchema = v.looseObject({
  id: v.string(),
});
type CardOutput = v.InferOutput<typeof CardSchema>;

const DeckSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
  card_count: v.number(),
});
type DeckOutput = v.InferOutput<typeof DeckSchema>;

const FolderSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
});
type FolderOutput = v.InferOutput<typeof FolderSchema>;

const FileSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
});
type FileOutput = v.InferOutput<typeof FileSchema>;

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

export const resolveShipConfig = (opts: ShipOpts = {}): Required<ShipConfig> => {
  const username = opts.username ?? process.env.TGC_USERNAME!;
  const sessionId = opts.sessionId ?? process.env.TGC_SESSION_ID!;
  const deckId = opts.deckId ?? process.env.TGC_DECK_ID!;

  assert(username, 'TGC_USERNAME is required');
  assert(sessionId, 'TGC_SESSION_ID is required');
  assert(deckId, 'TGC_DECK_ID is required');

  return {
    username,
    sessionId,
    deckId,
    baseUrl: opts.baseUrl ?? defaultBaseUrl,
    buildDir: opts.buildDir ?? './build',
    folderName: opts.folderName ?? 'labyrinth-life-cards',
    cardCount: opts.cardCount ?? PACK_CARDS,
  };
};

export const buildTgcUrl = (
  baseUrl: string,
  sessionId: string,
  path: string,
  params: Params = {},
): URL => {
  const url = new URL(`${baseUrl}${path}`);
  url.searchParams.set('session_id', sessionId);

  for (const [key, value] of Object.entries(params)) {
    if (Array.isArray(value)) {
      value.forEach(v => url.searchParams.append(key, v.toString()));
    } else {
      url.searchParams.set(key, value.toString());
    }
  }

  return url;
};

const tgcCheckError = async (res: Response): Promise<void> => {
  if (res.ok) return;

  const errorText = res.statusText || `Error ${res.status}`;
  throw new Error([
    `TGC API request failed: ${errorText}`,
    await res.text(),
  ].join('\n'));
};

const tgcParse = async <
  S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>,
  T extends v.InferOutput<S>,
>(schema: S, res: Response): Promise<T> => {
  await tgcCheckError(res);

  const json = (await res.json() as TgcRes<T>).result;
  return v.parse(schema, json) as Promise<T>;
};

const tgcParsePages = async <
  S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>,
  T extends v.InferOutput<S>,
>(schema: S, res: Response): Promise<TgcPageRes<T>> => {
  await tgcCheckError(res);

  const json = (await res.json() as { result: unknown }).result as TgcPageRes<T>;
  return v.parse(getTgcPageResSchema(schema), json) as TgcPageRes<T>;
};

// export

export async function ship(
  db: DbClient,
  opts: ShipOpts = {},
) {
  const config = resolveShipConfig(opts);
  const fetchFn = opts.deps?.fetch ?? globalThis.fetch;
  const rasterize = opts.deps?.rasterize ?? defaultRasterize;
  const log = opts.deps?.log ?? console;

  const tgcUrl = (path: string, params: Params = {}): URL => {
    return buildTgcUrl(config.baseUrl, config.sessionId, path, params);
  };

  const getDeckCards = async (deckId: string): Promise<CardOutput[]> => {
    const url = tgcUrl(`/deck/${deckId}/cards`, { _items_per_page: 100 });
    const results: CardOutput[] = [];

    for (let page = 1; ; page++) {
      url.searchParams.set('_page_number', page.toString());

      const res = await fetchFn(url);
      const cards = await tgcParsePages(CardSchema, res);
      results.push(...cards.items);

      if (cards.items.length < 100) break;
    }

    return results;
  };

  const deleteCard = async (cardId: string): Promise<void> => {
    const url = tgcUrl(`/card/${cardId}`);
    const res = await fetchFn(url, { method: 'DELETE' });
    await tgcCheckError(res);
  };

  const upsertFolder = async (folder: string): Promise<FolderOutput> => {
    const url = tgcUrl(`/folder`, { name: folder, username: config.username });
    const res = await fetchFn(url, { method: 'POST' });

    try {
      return await tgcParse(FolderSchema, res);
    } catch {
      // ok
    }

    const queryUrl = tgcUrl(`/folder`, { name: folder, username: config.username });
    const query = await fetchFn(queryUrl);
    return tgcParse(FolderSchema, query);
  };

  const getFolderFiles = async (folderId: string): Promise<FolderOutput[]> => {
    const url = tgcUrl(`/folder/${folderId}/files`, { _items_per_page: 100 });
    const results: FolderOutput[] = [];

    for (let page = 1; ; page++) {
      url.searchParams.set('_page_number', page.toString());

      const res = await fetchFn(url);
      const files = await tgcParsePages(FolderSchema, res);
      results.push(...files.items);

      if (files.items.length < 100) break;
    }

    return results;
  };

  const deleteFile = async (fileId: string): Promise<void> => {
    const url = tgcUrl(`/file/${fileId}`);
    const res = await fetchFn(url, { method: 'DELETE' });
    await tgcCheckError(res);
  };

  const uploadFile = async (
    file: string,
    folderId: string
  ): Promise<FileOutput> => {
    const filename = file.split('/').pop()!;
    const png = await rasterize(file);

    const formData = new FormData();
    formData.append('name', filename);
    formData.append('folder_id', folderId);
    formData.append('file', new File([png], filename));

    const res = await fetchFn(tgcUrl(`/file`), {
      method: 'POST',
      body: formData,
    });

    if (!res.ok) {
      log.log(res.status, await res.text());
    }

    return tgcParse(FileSchema, res);
  };

  const createCard = async (
    name: string,
    faceId: string,
    backId: string,
    deckId: string,
  ): Promise<CardOutput> => {
    const url = tgcUrl(`/card`, {
      name,
      face_id: faceId,
      back_id: backId,
      deck_id: deckId,

      back_from: 'Card',
      has_proofed_face: 1,
      has_proofed_back: 1,
    });

    const res = await fetchFn(url, { method: 'POST' });

    return tgcParse(CardSchema, res);
  };

  const updateDeckBack = async (
    deckId: string,
    backId: string,
  ): Promise<DeckOutput> => {
    const url = tgcUrl(`/deck/${deckId}`, {
      back_id: backId,
      has_proofed_back: 1,
    });

    const res = await fetchFn(url, { method: 'PUT' });
    return tgcParse(DeckSchema, res);
  };

  log.info(`Starting ship process for deck ${config.deckId}`);

  const cards = await getDeckCards(config.deckId);

  if (cards.length) {
    log.info(`Deleting ${cards.length} cards`);

    for (const card of cards) {
      await deleteCard(card.id);
    }
  }

  const folder = await upsertFolder(config.folderName);
  const files = await getFolderFiles(folder.id);

  if (files.length) {
    log.info(`Deleting ${files.length} card files`);

    for (const file of files) {
      await deleteFile(file.id);
    }
  }

  for (let i = 1; i <= config.cardCount; i++) {
    const id = i.toString().padStart(3, '0');
    log.info(`Creating card ${id}`);

    const [gameFile, mazeFile] = await Promise.all([
      uploadFile(`${config.buildDir}/game/game-${id}.svg`, folder.id),
      uploadFile(`${config.buildDir}/maze/maze-${id}.svg`, folder.id),
    ]);
    await Promise.all([
      createCard(id, gameFile.id, mazeFile.id, config.deckId),
      i === 1 && updateDeckBack(config.deckId, mazeFile.id),
    ]);
  }

  log.log('fin.');
}
