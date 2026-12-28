import http from 'node:http';
import type { AddressInfo } from 'node:net';
import { describe, expect, test } from 'vitest';
import { createDeckApiRequestListener } from './devHandler';

describe('playtest devHandler Node request listener', () => {
  test('serves /api/health and generates + caches /api/decks/:seed over real Node HTTP', async () => {
    const listener = createDeckApiRequestListener(':memory:');
    const server = http.createServer((req, res) => {
      void listener(req, res);
    });

    await new Promise<void>((resolve) => {
      server.listen(0, '127.0.0.1', resolve);
    });

    try {
      const addr = server.address() as AddressInfo;
      const baseUrl = `http://127.0.0.1:${addr.port}`;

      const healthRes = await fetch(`${baseUrl}/api/health`);
      expect(healthRes.status).toBe(200);
      await expect(healthRes.json()).resolves.toMatchObject({ ok: true });

      const firstDeckRes = await fetch(`${baseUrl}/api/decks/dev-handler-seed`);
      expect(firstDeckRes.status).toBe(200);
      const firstDeck = (await firstDeckRes.json()) as {
        seed: string;
        source: string;
        cards: unknown[];
      };
      expect(firstDeck.seed).toBe('dev-handler-seed');
      expect(firstDeck.source).toBe('generated');
      expect(firstDeck.cards).toHaveLength(120);

      const secondDeckRes = await fetch(`${baseUrl}/api/decks/dev-handler-seed`);
      expect(secondDeckRes.status).toBe(200);
      const secondDeck = (await secondDeckRes.json()) as { source: string };
      expect(secondDeck.source).toBe('store');
    } finally {
      await new Promise<void>((resolve, reject) => {
        server.close((err) => (err ? reject(err) : resolve()));
      });
    }
  });
});
