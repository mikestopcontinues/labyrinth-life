// import

import { describe, test, expect, vi } from 'vitest';
import { buildTgcUrl, resolveShipConfig, ship } from './ship';
import type { DbClient } from 'db';

// helpers

const jsonResponse = (body: unknown, status = 200, statusText = 'OK'): Response => {
  return new Response(JSON.stringify(body), {
    status,
    statusText,
    headers: { 'content-type': 'application/json' },
  });
};

const pageResponse = <T>(items: T[], pageNumber = 1, totalPages = 1): Response => {
  return jsonResponse({
    result: {
      items,
      paging: {
        total_pages: totalPages,
        items_per_page: '100',
        previous_page_number: Math.max(0, pageNumber - 1),
        page_number: String(pageNumber),
        next_page_number: pageNumber < totalPages ? pageNumber + 1 : 0,
        total_items: items.length,
      },
    },
  });
};

const noopLog = {
  info: vi.fn(),
  log: vi.fn(),
};

const dummyDb = {} as DbClient;

// test

describe('resolveShipConfig()', () => {
  test('returns explicit config with defaults', () => {
    const config = resolveShipConfig({
      username: 'mike',
      sessionId: 'sess-1',
      deckId: 'deck-1',
    });

    expect(config).toEqual({
      username: 'mike',
      sessionId: 'sess-1',
      deckId: 'deck-1',
      baseUrl: 'https://www.thegamecrafter.com/api',
      buildDir: './build',
      folderName: 'labyrinth-life-cards',
      cardCount: 120,
    });
  });

  test('throws when required credentials are missing', () => {
    const prevUser = process.env.TGC_USERNAME;
    const prevSess = process.env.TGC_SESSION_ID;
    const prevDeck = process.env.TGC_DECK_ID;
    delete process.env.TGC_USERNAME;
    delete process.env.TGC_SESSION_ID;
    delete process.env.TGC_DECK_ID;

    try {
      expect(() => resolveShipConfig({})).toThrow('TGC_USERNAME is required');
      expect(() => resolveShipConfig({ username: 'mike' })).toThrow('TGC_SESSION_ID is required');
      expect(() => resolveShipConfig({ username: 'mike', sessionId: 's' })).toThrow('TGC_DECK_ID is required');
    } finally {
      if (prevUser !== undefined) process.env.TGC_USERNAME = prevUser;
      if (prevSess !== undefined) process.env.TGC_SESSION_ID = prevSess;
      if (prevDeck !== undefined) process.env.TGC_DECK_ID = prevDeck;
    }
  });
});

describe('buildTgcUrl()', () => {
  test('attaches session_id, scalar params, and array params', () => {
    const url = buildTgcUrl('https://example.test/api', 'sess-1', '/card', {
      name: '001',
      has_proofed_face: 1,
      tags: ['a', 'b'],
    });

    expect(url.origin + url.pathname).toBe('https://example.test/api/card');
    expect(url.searchParams.get('session_id')).toBe('sess-1');
    expect(url.searchParams.get('name')).toBe('001');
    expect(url.searchParams.get('has_proofed_face')).toBe('1');
    expect(url.searchParams.getAll('tags')).toEqual(['a', 'b']);
  });
});

describe('ship()', () => {
  test('clears existing cards & files across pages, upserts folder with fallback, uploads files, creates cards, and sets deck back', async () => {
    const calls: Array<{ method: string; url: string }> = [];
    let uploadedSeq = 1;
    let createdCardSeq = 1;

    const mockFetch = vi.fn(async (input: string | URL | Request, init?: RequestInit) => {
      const urlStr = input instanceof URL ? input.toString() : typeof input === 'string' ? input : input.url;
      const url = new URL(urlStr);
      const method = init?.method ?? 'GET';
      calls.push({ method, url: url.pathname + url.search });

      // Paginated deck cards: page 1 has 100 items, page 2 has 1 item
      if (method === 'GET' && url.pathname === '/api/deck/deck-1/cards') {
        const page = Number(url.searchParams.get('_page_number'));
        if (page === 1) {
          return pageResponse(
            Array.from({ length: 100 }, (_, i) => ({ id: `old-card-${i + 1}` })),
            1,
            2,
          );
        }
        return pageResponse([{ id: 'old-card-101' }], 2, 2);
      }

      if (method === 'DELETE' && url.pathname.startsWith('/api/card/')) {
        return jsonResponse({ result: { ok: true } });
      }

      // Folder POST fails (already exists), GET fallback returns folder
      if (method === 'POST' && url.pathname === '/api/folder') {
        return jsonResponse({ error: 'already exists' }, 409, 'Conflict');
      }
      if (method === 'GET' && url.pathname === '/api/folder') {
        return jsonResponse({ result: { id: 'folder-1', name: 'test-cards' } });
      }

      if (method === 'GET' && url.pathname === '/api/folder/folder-1/files') {
        return pageResponse([{ id: 'old-file-1', name: 'old.svg' }]);
      }

      if (method === 'DELETE' && url.pathname === '/api/file/old-file-1') {
        return jsonResponse({ result: { ok: true } });
      }

      if (method === 'POST' && url.pathname === '/api/file') {
        const form = init?.body as FormData;
        const nameEntry = form.get('name');
        const name = typeof nameEntry === 'string' ? nameEntry : 'file';
        return jsonResponse({ result: { id: `file-${uploadedSeq++}`, name } });
      }

      if (method === 'POST' && url.pathname === '/api/card') {
        return jsonResponse({ result: { id: `card-${createdCardSeq++}` } });
      }

      if (method === 'PUT' && url.pathname === '/api/deck/deck-1') {
        return jsonResponse({ result: { id: 'deck-1', name: 'Labyrinth Life', card_count: 2 } });
      }

      return Promise.reject(new Error(`Unexpected request: ${method} ${urlStr}`));
    });

    const mockRasterize = vi.fn((file: string) => Promise.resolve(Buffer.from(`png:${file}`)));

    await ship(dummyDb, {
      username: 'mike',
      sessionId: 'sess-1',
      deckId: 'deck-1',
      baseUrl: 'https://example.test/api',
      buildDir: './tmp-build',
      folderName: 'test-cards',
      cardCount: 2,
      deps: {
        fetch: mockFetch as unknown as typeof globalThis.fetch,
        rasterize: mockRasterize,
        log: noopLog,
      },
    });

    // 101 old cards deleted
    expect(calls.filter(c => c.method === 'DELETE' && c.url.startsWith('/api/card/'))).toHaveLength(101);
    // 1 old file deleted
    expect(calls.filter(c => c.method === 'DELETE' && c.url.startsWith('/api/file/'))).toHaveLength(1);
    // 2 cards * 2 sides = 4 files uploaded
    expect(mockRasterize).toHaveBeenCalledTimes(4);
    expect(mockRasterize).toHaveBeenCalledWith('./tmp-build/game/game-001.svg');
    expect(mockRasterize).toHaveBeenCalledWith('./tmp-build/maze/maze-002.svg');
    // 2 cards created
    expect(calls.filter(c => c.method === 'POST' && c.url.startsWith('/api/card?'))).toHaveLength(2);
    // Deck back updated once (on card 1)
    expect(calls.filter(c => c.method === 'PUT' && c.url.startsWith('/api/deck/deck-1?'))).toHaveLength(1);
  });

  test('propagates HTTP errors with status and body details', async () => {
    const mockFetch = vi.fn(() => Promise.resolve(new Response('invalid session', { status: 401, statusText: 'Unauthorized' })));

    await expect(
      ship(dummyDb, {
        username: 'mike',
        sessionId: 'bad',
        deckId: 'deck-1',
        cardCount: 1,
        deps: {
          fetch: mockFetch as unknown as typeof globalThis.fetch,
          rasterize: () => Promise.resolve(Buffer.from('')),
          log: noopLog,
        },
      }),
    ).rejects.toThrow('TGC API request failed: Unauthorized\ninvalid session');
  });
});
