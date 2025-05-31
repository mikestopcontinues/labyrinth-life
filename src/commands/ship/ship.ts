// import

import { db, type DbClient } from 'db';
import * as v from 'valibot';
import sharp from 'sharp';
import assert from 'assert';

// vars

const baseUrl = `https://www.thegamecrafter.com/api`;

const username = process.env.TGC_USERNAME!;
const sessionId = process.env.TGC_SESSION_ID!;
const deckId = process.env.TGC_DECK_ID!;

assert(username, 'TGC_USERNAME is required');
assert(sessionId, 'TGC_SESSION_ID is required');
assert(deckId, 'TGC_DECK_ID is required');

// types

type Stringable = string | number | boolean;
type Params = Record<string, Stringable | Stringable[]>;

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

const delay = async (ms: number): Promise<void> => {
  return new Promise(resolve => setTimeout(resolve, ms));
};

const tgcUrl = (path: string, params: Params = {}): URL => {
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

const getDeck = async (deckId: string): Promise<DeckOutput> => {
  const url = tgcUrl(`/deck/${deckId}`, {
    _include_related_objects: 'cards',
  });
  const res = await fetch(url);
  await tgcCheckError(res);

  return tgcParse(DeckSchema, res);
};

const getDeckCards = async (deckId: string): Promise<CardOutput[]> => {
  const url = tgcUrl(`/deck/${deckId}/cards`, { _items_per_page: 100 });
  const results: CardOutput[] = [];

  for (let page = 1; ; page++) {
    url.searchParams.set('_page_number', page.toString());

    const res = await fetch(url);
    const cards = await tgcParsePages(CardSchema, res);
    results.push(...cards.items);

    if (cards.items.length < 100) break;
  }

  return results;
};

const deleteCard = async (cardId: string): Promise<void> => {
  const url = tgcUrl(`/card/${cardId}`);
  const res = await fetch(url, { method: 'DELETE' });
  await tgcCheckError(res);
};

const upsertFolder = async (folder: string): Promise<FolderOutput> => {
  const url = tgcUrl(`/folder`, { name: folder, username });
  const res = await fetch(url, { method: 'POST' });

  try {
    return await tgcParse(FolderSchema, res);
  } catch {
    // ok
  }

  const queryUrl = tgcUrl(`/folder`, { name: folder, username });
  const query = await fetch(queryUrl);
  return tgcParse(FolderSchema, query);
};

const getFolderFiles = async (folderId: string): Promise<FolderOutput[]> => {
  const url = tgcUrl(`/folder/${folderId}/files`, { _items_per_page: 100 });
  const results: FolderOutput[] = [];

  for (let page = 1; ; page++) {
    url.searchParams.set('_page_number', page.toString());

    const res = await fetch(url);
    const files = await tgcParsePages(FolderSchema, res);
    results.push(...files.items);

    if (files.items.length < 100) break;
  }

  return results;
};

const deleteFile = async (fileId: string): Promise<void> => {
  const url = tgcUrl(`/file/${fileId}`);
  const res = await fetch(url, { method: 'DELETE' });
  await tgcCheckError(res);
};

const uploadFile = async (
  file: string,
  folderId: string
): Promise<FileOutput> => {
  const filename = file.split('/').pop()!;
  const png = await sharp(file, {
    limitInputPixels: false,
  })
    .resize(1200, 1050)
    .png({
      compressionLevel: 9,
      quality: 100,
      effort: 10,
    })
    .toBuffer();

  const formData = new FormData();
  formData.append('name', filename);
  formData.append('folder_id', folderId);
  formData.append('file', new File([png], filename));

  const res = await fetch(tgcUrl(`/file`), {
    method: 'POST',
    body: formData,
  });

  if (!res.ok) {
    console.log(res.status, await res.text());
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

  const res = await fetch(url, { method: 'POST' });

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

  const res = await fetch(url, { method: 'PUT' });
  return tgcParse(DeckSchema, res);
};

// export

await ship(db);

export async function ship(db: DbClient) {
  console.info(`Starting ship process for deck ${deckId}`);

  const cards = await getDeckCards(deckId);

  if (cards.length) {
    console.info(`Deleting ${cards.length} cards`);

    for (const card of cards) {
      await deleteCard(card.id);
    }
  }

  const folder = await upsertFolder('labyrinth-life-cards');
  const files = await getFolderFiles(folder.id);

  if (files.length) {
    console.info(`Deleting ${files.length} card files`);

    for (const file of files) {
      await deleteFile(file.id);
    }
  }

  for (let i = 1; i <= 120; i++) {
    const id = i.toString().padStart(3, '0');
    console.info(`Creating card ${id}`);

    const [gameFile, mazeFile] = await Promise.all([
      uploadFile(`./build/game/game-${id}.svg`, folder.id),
      uploadFile(`./build/maze/maze-${id}.svg`, folder.id),
    ]);
    await Promise.all([
      createCard(id, gameFile.id, mazeFile.id, deckId),
      i === 1 && updateDeckBack(deckId, mazeFile.id),
    ]);
  }

  console.log('fin.');
}
