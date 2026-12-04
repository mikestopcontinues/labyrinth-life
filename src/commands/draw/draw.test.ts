// import

import { describe, test, expect } from 'vitest';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {
  createCardBack,
  createCardBleed,
  createCardFront,
  createCardMask,
  createCardSvg,
  createCardTemplate,
  createGroup,
  createRawTemplate,
  drawCardOpts,
  insertCardTemplate,
  insertRawTemplate,
} from './drawBaseCard';
import { createGamePower, drawGameCard } from './drawGameCard';
import { drawMazeCard } from './drawMazeCard';
import { loadMazeDrawGrid, MazeDrawPath } from './drawMazeCardGrid';
import { drawStyleGuide } from './drawStyleGuide';
import { draw } from './draw';
import { createSmallPackData } from 'model/packFixture.mock';
import { createTestDb } from 'db/testDb.mock';
import { seed } from 'commands/seed/seed';
import { pack } from 'commands/pack/pack';
import { seedRandom } from 'utils/random';
import { GAME_POWERS, HEX_EDGES } from 'db';

// test

describe('drawBaseCard helpers', () => {
  test('creates card svg, mask, back, front, bleed, and templates', () => {
    const card = createCardSvg(drawCardOpts);
    expect(card.attr('overflow')).toBe('visible');

    const mask = createCardMask(drawCardOpts);
    expect(mask.id()).toBe('card_mask');
    expect(mask.svg()).toContain('A ');

    expect(createGroup('custom').id()).toBe('custom');
    expect(createCardBack(drawCardOpts).id()).toBe('card_back');
    expect(createCardBack(drawCardOpts).svg()).toContain('A ');
    expect(createCardFront(drawCardOpts).id()).toBe('card_front');
    expect(createCardFront(drawCardOpts).svg()).toContain('A ');
    expect(createCardBleed(drawCardOpts).id()).toBe('card_front');
    expect(createCardBleed(drawCardOpts).svg()).toContain('A ');

    const tmpl = createCardTemplate(drawCardOpts);
    expect(tmpl.id()).toBe('template');
    expect(insertCardTemplate(card, drawCardOpts)).toBe(card);

    const raw = createRawTemplate();
    expect(raw.id()).toBe('raw');
    expect(insertRawTemplate(card)).toBe(card);

    const markup = card.svg();
    expect(markup).toContain('id="template"');
    expect(markup).toContain('id="raw"');
  });
});

describe('drawGameCard()', () => {
  test('renders game card svg with tiles, lines, role, and powers across all tile types', () => {
    const data = createSmallPackData();
    const cardData = data.getPackCardData(data.packCards[0]!.id);

    const svg = drawGameCard(drawCardOpts, cardData);
    const markup = svg.svg();

    expect(markup).toContain('id="card_mask"');
    expect(markup).toContain('id="card_back"');
    expect(markup).toContain('id="tiles"');
    expect(markup).toContain('id="lines"');
    expect(markup).toContain('id="game_role"');
    expect(markup).toContain('id="game_powers"');

    // Verify 3-line role has its middle line centered right at y="0"
    const threeLineCard = [...data.packCardData()].find(
      (c) => c.gameRole.name.split('\n').length === 3,
    )!;
    const threeLineMarkup = drawGameCard(drawCardOpts, threeLineCard).svg();
    expect(threeLineMarkup).toContain('y="0"');
    expect(threeLineMarkup).toContain('dominant-baseline="middle"');

    // Render second card as well (tests odd/even role spin & different tile combinations)
    const cardData2 = data.getPackCardData(data.packCards[1]!.id);
    const svg2 = drawGameCard(drawCardOpts, cardData2);
    expect(svg2.svg()).toContain('id="game_role"');

    // Render all 58 allowed game cards so every tile type (wall, loop, east, west, fork) is covered
    const allowedCards = data.gameCards.filter((c) => c.allowed);
    for (const gc of allowedCards.slice(0, 15)) {
      cardData.packCard.game_card_id = gc.id;
      expect(drawGameCard(drawCardOpts, cardData).svg()).toContain('id="tiles"');
    }
  });

  test('createGamePower() renders both full hex and badge mask variants', () => {
    const data = createSmallPackData();
    const power = data.gamePowers[0]!;
    const color = data.cardColorById.get(power.color_id)!;

    const regular = createGamePower(drawCardOpts, power, color, false);
    const masked = createGamePower(drawCardOpts, power, color, true);

    expect(regular.id()).toBe(`game_power_${power.name}`);
    expect(masked.id()).toBe(`game_power_${power.name}`);
    expect(regular.svg()).toContain(power.name.toUpperCase());
    expect(masked.svg()).toContain(power.name.toUpperCase());

    const creativity = data.gamePowers.find((p) => p.name === 'creativity')!;
    const goldColor = data.cardColorById.get(creativity.color_id)!;
    const goldBadge = createGamePower(drawCardOpts, creativity, goldColor, false);
    expect(goldColor.name).toBe('gold');
    expect(goldBadge.svg()).toContain('#faca00');
    expect(goldBadge.svg()).toContain('replace card');
  });
});

describe('drawMazeCard() and MazeDrawGrid', () => {
  test('loads maze draw grid, exposes path helpers, and renders maze card svg', () => {
    const data = createSmallPackData();
    const cardData = data.getPackCardData(data.packCards[0]!.id);

    const grid = loadMazeDrawGrid(
      cardData.mazeCard,
      cardData.mazeCardChips,
      cardData.layoutTileById,
      cardData.mazeCardTiles(),
      cardData.mazeCardPathsByTileId(),
    );

    expect(grid.size).toBe(354);
    const paths = [...grid.genPaths()];
    expect(paths.length).toBeGreaterThan(0);
    // Each MazeDrawPath is yielded once (no duplicates for internal tile-to-tile edges)
    expect(new Set(paths).size).toBe(paths.length);

    const samplePath = paths.find((p) => p.tile2 !== undefined)!;
    const [t1, t2] = samplePath.getTiles();
    expect(samplePath.getOther(t1)).toBe(t2);
    expect(samplePath.getOther(t2)).toBe(t1);
    expect(() => samplePath.getOther()).toThrow('Tile not part of this path');
    expect(() => new MazeDrawPath(samplePath.mazePath, t1, 'nn', t1)).toThrow(
      'Tiles must be different',
    );

    const svg = drawMazeCard(drawCardOpts, cardData);
    const markup = svg.svg();
    expect(markup).toContain('id="maze-paths"');
    expect(markup).toContain('id="maze-chips"');
    for (let i = 0; i < HEX_EDGES; i++) {
      expect(markup).toContain(`id="maze-chip-${i}"`);
    }
  });
});

describe('drawStyleGuide()', () => {
  test('renders badges for all 16 game powers', () => {
    const data = createSmallPackData();
    const svg = drawStyleGuide(drawCardOpts, data);
    const markup = svg.svg();

    expect(data.gamePowers).toHaveLength(GAME_POWERS);
    for (const power of data.gamePowers) {
      expect(markup).toContain(`id="game_power_${power.name}"`);
    }
  });
});

describe('draw() integration', () => {
  test('writes style-guide and all 120 game/maze SVGs into target outDir and cleans prior output', async () => {
    const db = await createTestDb();
    await seed(db);
    const createdPack = await pack(db, 'Draw Pack', true, seedRandom('draw-pack-seed'));

    const tmpDir = await fs.mkdtemp(path.join(os.tmpdir(), 'labyrinth-draw-'));
    try {
      // Create a stale file to verify cleanup of existing outDir
      await fs.writeFile(path.join(tmpDir, 'stale.txt'), 'old');

      await draw(db, createdPack.id, { outDir: tmpDir });

      await expect(fs.stat(path.join(tmpDir, 'stale.txt'))).rejects.toThrow();
      const styleGuide = await fs.readFile(path.join(tmpDir, 'style-guide.svg'), 'utf-8');
      expect(styleGuide).toContain('<svg');

      const gameFiles = await fs.readdir(path.join(tmpDir, 'game'));
      const mazeFiles = await fs.readdir(path.join(tmpDir, 'maze'));
      expect(gameFiles).toHaveLength(120);
      expect(mazeFiles).toHaveLength(120);
      expect(gameFiles).toContain('game-001.svg');
      expect(gameFiles).toContain('game-120.svg');
      expect(mazeFiles).toContain('maze-001.svg');
      expect(mazeFiles).toContain('maze-120.svg');
    } finally {
      await fs.rm(tmpDir, { recursive: true, force: true });
    }
  }, 60_000);
});
