import { STATIC_CARD_GEOMETRY } from './generated/cardGeometry';
import type { CardNLayoutMetrics, TileType } from './generated/types';

export { STATIC_CARD_GEOMETRY };

export const CARD_DEFAULT_OUTER_RADIUS = 90_090;
export const CARD_DEFAULT_INNER_RADIUS = 84_084;
export const CARD_OUTER_R = STATIC_CARD_GEOMETRY.standard.outerRadius;
export const CARD_INNER_R = STATIC_CARD_GEOMETRY.standard.innerRadius;

/** Precomputed canonical `Card_N` metrics at standard interactive `outerRadius = 100`. */
export const STANDARD_CARD_LAYOUT: CardNLayoutMetrics = STATIC_CARD_GEOMETRY.standard;

/** Precomputed canonical `Card_N` metrics at exact print scale (`90,090 / 84,084`). */
export const PRINT_CARD_LAYOUT: CardNLayoutMetrics = STATIC_CARD_GEOMETRY.print;

export const INNER_HEX_PATH = STANDARD_CARD_LAYOUT.innerMaskPath;
export const OUTER_HEX_PATH = STANDARD_CARD_LAYOUT.trimOuterPath;

/**
 * Resolves precomputed micro-rounded corridor fill paths across all 6 sectors from
 * `cardGeometry.json` (zero runtime trigonometry or Bézier sampling).
 */
export function getStaticCardCorridorPaths(tiles: readonly TileType[]): readonly string[] {
  const out: string[] = [];
  const table = STATIC_CARD_GEOMETRY.standardSectorCorridors;
  for (let edgeIdx = 0; edgeIdx < 6; edgeIdx++) {
    const tile = tiles[edgeIdx];
    if (!tile || tile === 'wall') continue;
    const sector = table[tile]?.[edgeIdx];
    if (sector) {
      for (const path of sector) {
        out.push(path);
      }
    }
  }
  return out;
}
