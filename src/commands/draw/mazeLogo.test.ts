// import

import { describe, expect, test } from 'vitest';
import { createSmallPackData } from 'model/packFixture.mock';
import { drawCardOpts } from './drawBaseCard';
import { drawMazeCard } from './drawMazeCard';
import { createSvg } from './svg';
import {
  chipToMazeHex,
  createMazeLogo,
  doesSegmentIntersectLogoCutout,
  getMissingMazeChips,
  isPointInLogoCutout,
  MAZE_LOGO_CUTOUT_HALF_H,
} from './mazeLogo';

// test

describe('mazeLogo cutout and wordmark', () => {
  test('drops lattice nodes inside or on the 24u × 5.1962u cutout boundary and keeps ±3.464u row', () => {
    // Centre & vertices lie inside/on boundary (tolerance 1e-6u)
    expect(isPointInLogoCutout([0, 0], 0)).toBe(true);
    expect(isPointInLogoCutout([-12, 0], 0)).toBe(true);
    expect(isPointInLogoCutout([12, 0], 0)).toBe(true);
    expect(isPointInLogoCutout([10.5, MAZE_LOGO_CUTOUT_HALF_H], 0)).toBe(true);
    expect(isPointInLogoCutout([-10.5, -MAZE_LOGO_CUTOUT_HALF_H], 0)).toBe(true);

    // ±2.598u row sits exactly on top/bottom edge -> dropped; ±3.464u row survives
    expect(isPointInLogoCutout([0, 2.59807621135], 0)).toBe(true);
    expect(isPointInLogoCutout([0, 3.46410161514], 0)).toBe(false);
    expect(isPointInLogoCutout([12.5, 0], 0)).toBe(false);

    // 60° rotation turns the cutout cleanly about the card centre
    const rotTip: [number, number] = [6, 6 * Math.sqrt(3)];
    expect(isPointInLogoCutout(rotTip, 60)).toBe(true);
    expect(isPointInLogoCutout(rotTip, 0)).toBe(false);
  });

  test('detects edges that touch or cross the cutout', () => {
    // Segment strictly outside
    expect(doesSegmentIntersectLogoCutout([0, 3.4641], [1, 3.4641], 0)).toBe(false);
    // Segment entering from surviving row to dropped ±2.598u edge row
    expect(doesSegmentIntersectLogoCutout([0, 3.4641], [0.5, 2.5980762], 0)).toBe(true);
    // Segment whose endpoints are outside but crosses straight across the cutout
    expect(doesSegmentIntersectLogoCutout([0, -4], [0, 4], 0)).toBe(true);
  });

  test('selects the two missing chips ordered by id ascending and renders exact OKLCH 0.75 tones', () => {
    const data = createSmallPackData();
    const cardData = data.getPackCardData(data.packCards[0]!.id);
    const [low, high] = getMissingMazeChips(data.mazeChips, cardData.mazeCardChips);

    expect(low.id).toBeLessThan(high.id);
    const presentIds = new Set(cardData.mazeCardChips.map((c) => c.id));
    expect(presentIds.has(low.id)).toBe(false);
    expect(presentIds.has(high.id)).toBe(false);

    const lowHex = chipToMazeHex(data.cardColorById.get(low.color_id)!);
    const highHex = chipToMazeHex(data.cardColorById.get(high.color_id)!);
    createSvg();
    const logo = createMazeLogo(
      drawCardOpts,
      data.mazeChips,
      cardData.mazeCardChips,
      data.cardColorById,
      120,
    );
    const markup = logo.svg();

    expect(markup).toContain('id="maze-logo"');
    expect(markup).toContain('id="wordmark"');
    expect(markup).toContain('rotate(120)');
    expect(markup).toContain(`id="dot-labyrinth"`);
    expect(markup).toContain(`id="dot-life"`);
    expect(markup).toContain(lowHex);
    expect(markup).toContain(highHex);

    // Also confirm all 8 canonical chip tones match the spec exactly
    const expectedHexById: Record<number, string> = {
      1: '#ea938e',
      2: '#eb9847',
      3: '#d7a700',
      4: '#77c561',
      5: '#00c7d6',
      6: '#8ab0e6',
      7: '#c09ddc',
      8: '#e38ebf',
    };
    for (const chip of data.mazeChips) {
      const hex = chipToMazeHex(data.cardColorById.get(chip.color_id)!);
      expect(hex).toBe(expectedHexById[chip.id]);
    }
  });

  test('drawMazeCard renders cutout maze paths + rotated logo with missing-chip dots', () => {
    const data = createSmallPackData();
    const cardData = data.getPackCardData(data.packCards[0]!.id);
    const markup = drawMazeCard(drawCardOpts, cardData).svg();

    expect(markup).toContain('id="maze-paths"');
    expect(markup).toContain('id="maze-chips"');
    expect(markup).toContain('id="maze-logo"');
    expect(markup).toContain('id="dot-labyrinth"');
    expect(markup).toContain('id="dot-life"');
  });
});
