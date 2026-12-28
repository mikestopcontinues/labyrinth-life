import { THEME_CATALOG } from './generated/themeCatalog';
import type { PowerThemeMeta, TileType } from './generated/types';

export { THEME_CATALOG };

export const CANONICAL_CORRIDOR_COLOR = THEME_CATALOG.corridorFillOklch;
export const CANONICAL_CORRIDOR_HEX = THEME_CATALOG.corridorFillHex;
export const CANONICAL_INK_COLOR = THEME_CATALOG.inkColor;

export const CANONICAL_SEAT_COLORS: readonly string[] = THEME_CATALOG.seatColors;
export const HUE_PAIRED_ORDER: readonly string[] = THEME_CATALOG.huePairedOrder;
export const EIGHT_SHOWCASE_PAIRS: readonly (readonly [string, string])[] =
  THEME_CATALOG.showcasePairs;

const buildPowerMetaMap = (): Readonly<Record<string, PowerThemeMeta>> => {
  const record: Record<string, PowerThemeMeta> = {};
  Object.setPrototypeOf(record, null);
  for (const meta of THEME_CATALOG.powers) {
    record[meta.id] = meta;
  }
  return record;
};

export const CANONICAL_POWER_META: Readonly<Record<string, PowerThemeMeta>> = buildPowerMetaMap();

/** Prototype-safe lookup for a power's canonical OKLCH theme and icon metadata. */
export function getPowerThemeMeta(power: string): PowerThemeMeta | undefined {
  const key = power.toLowerCase();
  return Object.hasOwn(CANONICAL_POWER_META, key) ? CANONICAL_POWER_META[key] : undefined;
}

const CORRIDOR_PATTERNS: readonly (readonly TileType[])[] = [
  ['fork', 'loop', 'west', 'east', 'wall', 'fork'],
  ['west', 'fork', 'east', 'loop', 'fork', 'wall'],
  ['east', 'wall', 'fork', 'west', 'fork', 'loop'],
  ['loop', 'east', 'wall', 'fork', 'west', 'fork'],
  ['fork', 'west', 'fork', 'wall', 'east', 'loop'],
  ['wall', 'loop', 'fork', 'east', 'fork', 'west'],
];

/** Deterministic plausible corridor pattern for a role ID or study key. */
export function corridorsForKey(key: string): readonly TileType[] {
  let h = 0;
  for (let i = 0; i < key.length; i++) {
    h = (h * 31 + key.charCodeAt(i)) | 0;
  }
  const idx = Math.abs(h) % CORRIDOR_PATTERNS.length;
  return CORRIDOR_PATTERNS[idx]!;
}
