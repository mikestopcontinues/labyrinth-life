import { describe, expect, test } from 'vitest';
import {
  buildCardCorridorSvgData,
  CARD_DEFAULT_INNER_RADIUS,
  CARD_DEFAULT_OUTER_RADIUS,
  CARD_INNER_R,
  CARD_OUTER_R,
  computeCardNLayoutMetrics,
  getCachedCardCorridors,
  STANDARD_CARD_LAYOUT,
} from './cardGeometry';
import {
  CANONICAL_POWER_META,
  CANONICAL_SEAT_COLORS,
  corridorsForKey,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from './cardTheme';

describe('@labyrinth-life/ui cardGeometry and cardTheme', () => {
  test('preserves exact canonical print proportions (84,084 / 90,090)', () => {
    expect(CARD_INNER_R / CARD_OUTER_R).toBeCloseTo(
      CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS,
      10,
    );
    expect(STANDARD_CARD_LAYOUT.outerRadius).toBe(CARD_OUTER_R);
    expect(STANDARD_CARD_LAYOUT.innerRadius).toBeCloseTo(CARD_INNER_R, 10);
    expect(STANDARD_CARD_LAYOUT.cornerVertices).toHaveLength(6);
    expect(STANDARD_CARD_LAYOUT.powerShoulderGussetPaths).toHaveLength(4);
    expect(STANDARD_CARD_LAYOUT.powerShoulderInsideGussetPaths).toHaveLength(2);
  });

  test('computes both micro-rounded (scale=1) and sharp mitered (scale=0) corridors across all tile types', () => {
    const tiles = ['wall', 'fork', 'loop', 'west', 'east', 'fork'] as const;

    const rounded = buildCardCorridorSvgData(tiles, CARD_INNER_R, 1);
    expect(rounded.sectorPaths).toHaveLength(6);
    expect(rounded.sectorPaths[0]).toHaveLength(0);
    expect(rounded.sectorPaths[1]).toHaveLength(3);
    expect(rounded.sectorPaths[2]).toHaveLength(2);
    expect(rounded.allWhiteLines).toHaveLength(0);

    const sharp = buildCardCorridorSvgData(tiles, CARD_INNER_R, 0);
    expect(sharp.sectorPaths).toHaveLength(6);
    expect(sharp.paths.length).toBeGreaterThan(0);
    expect(sharp.spokeLines).toHaveLength(6);
    expect(sharp.allWhiteLines.length).toBeGreaterThan(6);

    const sharpMetrics = computeCardNLayoutMetrics({
      outerRadius: CARD_OUTER_R,
      innerRadius: CARD_INNER_R,
      microRoundScale: 0,
    });
    expect(sharpMetrics.roleHexCornerRadius).toBe(0);
    expect(sharpMetrics.powerShoulderGussetPaths).toHaveLength(0);
  });

  test('caches corridor SVG paths cleanly by tile signature and scale', () => {
    const tiles = corridorsForKey('test-card-key');
    const a = getCachedCardCorridors(tiles, CARD_INNER_R, 1);
    const b = getCachedCardCorridors(tiles, CARD_INNER_R, 1);
    expect(a).toBe(b);
  });

  test('provides all 16 canonical powers with non-empty icon paths and 6 player seat colors', () => {
    expect(HUE_PAIRED_ORDER).toHaveLength(16);
    expect(EIGHT_SHOWCASE_PAIRS).toHaveLength(8);
    expect(CANONICAL_SEAT_COLORS).toHaveLength(6);

    for (const power of HUE_PAIRED_ORDER) {
      const meta = CANONICAL_POWER_META[power];
      expect(meta).toBeDefined();
      expect(meta?.hex).toMatch(/^#[0-9a-f]{6}$/i);
      expect(meta?.iconPath.length).toBeGreaterThan(20);
    }
  });
});
