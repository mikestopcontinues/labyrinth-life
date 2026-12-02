// import

import * as v from 'valibot';

// types

type Stringable = string | number | boolean;
export type QueryParams = Record<string, Stringable | Stringable[]>;

// schemas

const TgcPageSchema = v.object({
  total_pages: v.number(),
  items_per_page: v.pipe(
    v.string(),
    v.transform((val) => Number.parseInt(val, 10)),
  ),
  previous_page_number: v.number(),
  page_number: v.pipe(
    v.string(),
    v.transform((val) => Number.parseInt(val, 10)),
  ),
  next_page_number: v.number(),
  total_items: v.number(),
});

const wrapResultSchema = <S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  schema: S,
) => {
  return v.object({
    result: schema,
  });
};

const wrapPageSchema = <S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  schema: S,
) => {
  return wrapResultSchema(
    v.object({
      items: v.array(schema),
      paging: TgcPageSchema,
    }),
  );
};

export const CardSchema = v.looseObject({
  id: v.string(),
});
export type CardOutput = v.InferOutput<typeof CardSchema>;

export const DeckSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
  card_count: v.number(),
});
export type DeckOutput = v.InferOutput<typeof DeckSchema>;

export const FolderSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
});
export type FolderOutput = v.InferOutput<typeof FolderSchema>;

export const FileSchema = v.looseObject({
  id: v.string(),
  name: v.string(),
});
export type FileOutput = v.InferOutput<typeof FileSchema>;

export type TgcClientConfig = {
  baseUrl: string;
  sessionId: string;
  username: string;
  fetch?: typeof globalThis.fetch;
};

export type TgcClient = {
  getDeckCards: (deckId: string) => Promise<CardOutput[]>;
  deleteCard: (cardId: string) => Promise<void>;
  upsertFolder: (name: string) => Promise<FolderOutput>;
  getFolderFiles: (folderId: string) => Promise<FileOutput[]>;
  deleteFile: (fileId: string) => Promise<void>;
  uploadFile: (filename: string, png: Buffer, folderId: string) => Promise<FileOutput>;
  createCard: (name: string, faceId: string, backId: string, deckId: string) => Promise<CardOutput>;
  updateDeckBack: (deckId: string, backId: string) => Promise<DeckOutput>;
};

// fns

export const buildTgcUrl = (
  baseUrl: string,
  sessionId: string,
  path: string,
  params: QueryParams = {},
): URL => {
  const url = new URL(`${baseUrl}${path}`);
  url.searchParams.set('session_id', sessionId);

  for (const [key, value] of Object.entries(params)) {
    if (Array.isArray(value)) {
      for (const item of value) {
        url.searchParams.append(key, item.toString());
      }
    } else {
      url.searchParams.set(key, value.toString());
    }
  }

  return url;
};

const checkResponse = async (res: Response): Promise<void> => {
  if (res.ok) return;

  const errorText = res.statusText || `Error ${res.status}`;
  throw new Error([`TGC API request failed: ${errorText}`, await res.text()].join('\n'));
};

const parseResponse = async <S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  schema: S,
  res: Response,
): Promise<v.InferOutput<S>> => {
  await checkResponse(res);
  const body: unknown = await res.json();
  return v.parse(wrapResultSchema(schema), body).result;
};

const fetchAllPages = async <S extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  fetchFn: typeof globalThis.fetch,
  url: URL,
  schema: S,
  pageSize = 100,
): Promise<Array<v.InferOutput<S>>> => {
  const pageSchema = wrapPageSchema(schema);
  const results: Array<v.InferOutput<S>> = [];

  const fetchPage = async (page: number): Promise<void> => {
    const pageUrl = new URL(url.toString());
    pageUrl.searchParams.set('_items_per_page', String(pageSize));
    pageUrl.searchParams.set('_page_number', String(page));

    const res = await fetchFn(pageUrl);
    await checkResponse(res);
    const body: unknown = await res.json();
    const parsed = v.parse(pageSchema, body).result;
    results.push(...parsed.items);

    if (parsed.items.length >= pageSize) {
      await fetchPage(page + 1);
    }
  };

  await fetchPage(1);
  return results;
};

// export

export const createTgcClient = (config: TgcClientConfig): TgcClient => {
  const fetchFn = config.fetch ?? globalThis.fetch;

  const tgcUrl = (path: string, params: QueryParams = {}): URL => {
    return buildTgcUrl(config.baseUrl, config.sessionId, path, params);
  };

  return {
    getDeckCards: (deckId: string) => {
      return fetchAllPages(fetchFn, tgcUrl(`/deck/${deckId}/cards`), CardSchema);
    },

    deleteCard: async (cardId: string) => {
      const res = await fetchFn(tgcUrl(`/card/${cardId}`), { method: 'DELETE' });
      await checkResponse(res);
    },

    upsertFolder: async (name: string) => {
      const url = tgcUrl('/folder', { name, username: config.username });
      const created = await fetchFn(url, { method: 'POST' });

      if (created.ok) {
        return await parseResponse(FolderSchema, created);
      }

      const existing = await fetchFn(url);
      return await parseResponse(FolderSchema, existing);
    },

    getFolderFiles: (folderId: string) => {
      return fetchAllPages(fetchFn, tgcUrl(`/folder/${folderId}/files`), FileSchema);
    },

    deleteFile: async (fileId: string) => {
      const res = await fetchFn(tgcUrl(`/file/${fileId}`), { method: 'DELETE' });
      await checkResponse(res);
    },

    uploadFile: async (filename: string, png: Buffer, folderId: string) => {
      const formData = new FormData();
      formData.append('name', filename);
      formData.append('folder_id', folderId);
      formData.append('file', new File([new Uint8Array(png)], filename));

      const res = await fetchFn(tgcUrl('/file'), {
        method: 'POST',
        body: formData,
      });

      return await parseResponse(FileSchema, res);
    },

    createCard: async (name: string, faceId: string, backId: string, deckId: string) => {
      const url = tgcUrl('/card', {
        name,
        face_id: faceId,
        back_id: backId,
        deck_id: deckId,
        back_from: 'Card',
        has_proofed_face: 1,
        has_proofed_back: 1,
      });

      const res = await fetchFn(url, { method: 'POST' });
      return await parseResponse(CardSchema, res);
    },

    updateDeckBack: async (deckId: string, backId: string) => {
      const url = tgcUrl(`/deck/${deckId}`, {
        back_id: backId,
        has_proofed_back: 1,
      });

      const res = await fetchFn(url, { method: 'PUT' });
      return await parseResponse(DeckSchema, res);
    },
  };
};
