import chroma from 'chroma-js';
import {
  buildBalancedCanonicalDeck,
  resolveDeckConfig,
  type DeckGenerationConfig,
  type DeckGenerator,
  type DeckStore,
  type GeneratedDeck,
} from './deckPairing';
import type { CardDef, PowerMeta, PowerName, TileLoop, TileType } from './types';

type RawPowerDef = {
  readonly name: PowerName;
  readonly blurb: string;
  readonly description: string;
  readonly colorName: string;
  readonly oklch: readonly [number, number, number];
};

// Matches src/commands/seed/seedCardColors.ts + src/commands/seed/seedGamePowers.ts
const RAW_POWERS: readonly RawPowerDef[] = [
  {
    name: 'deviance',
    blurb: 'swap cards',
    description:
      'Swap the position of two uninhabited maze cards (and optionally rotate one or both of them).',
    colorName: 'blush',
    oklch: [0.892, 0.068, 345],
  },
  {
    name: 'charm',
    blurb: 'reorient other',
    description: "Reorient target player's explorer.",
    colorName: 'coral',
    oklch: [0.812, 0.106, 23],
  },
  {
    name: 'philosophy',
    blurb: 'choose goal',
    description: 'Discard your current goal, select a new goal from your hand, then draw a card.',
    colorName: 'peach',
    oklch: [0.903, 0.05, 23],
  },
  {
    name: 'brawn',
    blurb: 'move card',
    description: 'Move (and optionally rotate) one uninhabited maze card.',
    colorName: 'orange',
    oklch: [0.807, 0.1378, 62],
  },
  {
    name: 'logic',
    blurb: 'rotate card',
    description: 'Rotate one uninhabited maze card.',
    colorName: 'apricot',
    oklch: [0.883, 0.0651, 62],
  },
  {
    name: 'creativity',
    blurb: 'replace card',
    description: 'Exchange one card in your hand with one uninhabited maze card.',
    colorName: 'gold',
    oklch: [0.856, 0.175, 91],
  },
  {
    name: 'wit',
    blurb: 'use maze power',
    description: 'Use either of the powers of the maze card your explorer inhabits.',
    colorName: 'yellow',
    oklch: [0.945, 0.07, 97.2],
  },
  {
    name: 'greed',
    blurb: 'play again',
    description: 'Finish your turn by drawing a card, then draw another card and play a card.',
    colorName: 'green',
    oklch: [0.822, 0.1559, 139],
  },
  {
    name: 'luck',
    blurb: 'replace hand',
    description: 'Discard your hand and draw three new cards.',
    colorName: 'mint',
    oklch: [0.908, 0.0546, 139],
  },
  {
    name: 'gusto',
    blurb: 'move again',
    description: 'Move your explorer forward 5 tiles.',
    colorName: 'aqua',
    oklch: [0.853, 0.1415, 203.1],
  },
  {
    name: 'know-how',
    blurb: 'remove card',
    description: 'Discard one uninhabited maze card.',
    colorName: 'ice',
    oklch: [0.899, 0.0617, 203.1],
  },
  {
    name: 'command',
    blurb: 'move other',
    description: "Move target player's explorer forward 5 tiles.",
    colorName: 'blue',
    oklch: [0.824, 0.0886, 257],
  },
  {
    name: 'stealth',
    blurb: 'take shortcut',
    description:
      'Take a shortcut through any length unmarked space adjacent to your tile. Score as normal, stop at first path tile.',
    colorName: 'periwinkle',
    oklch: [0.898, 0.0501, 257],
  },
  {
    name: 'faith',
    blurb: 'use goal power',
    description: "Use either of your goal card's powers.",
    colorName: 'orchid',
    oklch: [0.853, 0.0958, 309],
  },
  {
    name: 'curiosity',
    blurb: 'reorient self',
    description: 'Reorient your explorer.',
    colorName: 'lavender',
    oklch: [0.912, 0.0559, 309],
  },
  {
    name: 'lust',
    blurb: 'use hand power',
    description: 'Use any power from a card in your hand.',
    colorName: 'rose',
    oklch: [0.83, 0.119, 345],
  },
];

export const POWER_META_LIST: readonly PowerMeta[] = RAW_POWERS.map((p) => ({
  ...p,
  hex: chroma.oklch(p.oklch[0], p.oklch[1], p.oklch[2]).hex(),
}));

const buildPowerMetaMap = (list: readonly PowerMeta[]): Readonly<Record<PowerName, PowerMeta>> => {
  const map: Partial<Record<PowerName, PowerMeta>> = {};
  for (const p of list) {
    map[p.name] = p;
  }
  return {
    deviance: map.deviance!,
    charm: map.charm!,
    philosophy: map.philosophy!,
    brawn: map.brawn!,
    logic: map.logic!,
    creativity: map.creativity!,
    wit: map.wit!,
    greed: map.greed!,
    luck: map.luck!,
    gusto: map.gusto!,
    'know-how': map['know-how']!,
    command: map.command!,
    stealth: map.stealth!,
    faith: map.faith!,
    curiosity: map.curiosity!,
    lust: map.lust!,
  };
};

export const POWER_META: Readonly<Record<PowerName, PowerMeta>> =
  buildPowerMetaMap(POWER_META_LIST);

export const PLAYER_COLORS: readonly string[] = [
  '#e05347', // Crimson
  '#2d7dd2', // Cobalt
  '#2ca564', // Emerald
  '#d98b1e', // Amber
  '#8c4dd6', // Violet
  '#0f9aa8', // Teal
];

/** Deterministic mulberry32 PRNG step (returns [nextState, float in [0, 1)]). */
export const hashSeed = (seed: string): number => {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
};

export const nextRng = (state: number): readonly [number, number] => {
  const next = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(next ^ (next >>> 15), 1 | next);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  const value = ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  return [next >>> 0, value];
};

export const shuffleWithRng = <T>(
  items: readonly T[],
  rngState: number,
): { readonly items: T[]; readonly rngState: number } => {
  const copy = [...items];
  let state = rngState;
  for (let i = copy.length - 1; i > 0; i--) {
    const [nextState, r] = nextRng(state);
    state = nextState;
    const j = Math.floor(r * (i + 1));
    const tmp = copy[i]!;
    copy[i] = copy[j]!;
    copy[j] = tmp;
  }
  return { items: copy, rngState: state };
};

const tileLoopKey = (loop: readonly TileType[]): string => loop.join('-');
const loopEqual = (a: readonly TileType[], b: readonly TileType[]): boolean =>
  tileLoopKey([...a, ...a]).includes(tileLoopKey(b));

const toTileLoop = (items: readonly TileType[]): TileLoop => [
  items[0]!,
  items[1]!,
  items[2]!,
  items[3]!,
  items[4]!,
  items[5]!,
];

/**
 * Generates the exact 58 canonical allowed game card tile loops matching
 * src/commands/seed/seedGameCards.ts.
 */
export const generateAllowedTileLoops = (): readonly TileLoop[] => {
  const validPairs: Record<TileType, readonly TileType[]> = {
    wall: ['wall', 'east'],
    loop: ['loop', 'west', 'fork'],
    east: ['loop', 'west', 'fork'],
    west: ['wall', 'east'],
    fork: ['loop', 'west', 'fork'],
  };
  const freqVal: Record<TileType, number> = {
    wall: 1,
    loop: 10,
    fork: 100,
    east: 1000,
    west: 10000,
  };
  const getFreq = (loop: readonly TileType[]): number =>
    loop.reduce((sum, t) => sum + freqVal[t], 0);

  const stack: TileType[][] = (['wall', 'loop', 'east', 'west', 'fork'] as const).map((t) => [t]);
  const byFreq = new Map<number, TileLoop[]>();

  outer: while (stack.length > 0) {
    const loop = stack.pop()!;
    if (loop.length < 6) {
      const curr = loop[loop.length - 1]!;
      const first = loop[0]!;
      for (const next of validPairs[curr]) {
        if (loop.length === 5 && !validPairs[next].includes(first)) continue;
        stack.push([...loop, next]);
      }
      continue;
    }

    const full = toTileLoop(loop);
    const allWall = full.every((t) => t === 'wall');
    const allLoop = full.every((t) => t === 'loop');
    if (allWall || allLoop) continue;

    const freq = getFreq(full);
    const bucket = byFreq.get(freq) ?? [];
    for (const existing of bucket) {
      if (loopEqual(existing, full)) continue outer;
    }
    bucket.push(full);
    byFreq.set(freq, bucket);
  }

  return Array.from(byFreq.values())
    .flat()
    .toSorted((a, b) => getFreq(a) - getFreq(b));
};

export const ALLOWED_TILE_LOOPS: readonly TileLoop[] = generateAllowedTileLoops();

/**
 * Generates a full value-balanced 120-card Labyrinth Life deck matching the canonical
 * `pairGameCardRoles` algorithm (`maxDelta: 1` by default, `(power, loop)` unique).
 */
export const generateCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
): GeneratedDeck => buildBalancedCanonicalDeck(seed, ALLOWED_TILE_LOOPS, config);

/**
 * Convenience wrapper returning the 120 `CardDef`s for a deterministic value-balanced deck.
 */
export const createCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
): readonly CardDef[] => generateCanonicalDeck(seed, config).cards;

/**
 * Creates a reusable DeckGenerator backed by an optional persistent `DeckStore`.
 * When a seed already exists in `store`, returns the stored deck rather than regenerating.
 */
export const createDeckGenerator = (store?: DeckStore): DeckGenerator => ({
  getOrCreateDeck(seed: string, configOverrides?: Partial<DeckGenerationConfig>): GeneratedDeck {
    const config = resolveDeckConfig(configOverrides);
    if (store) {
      const existing = store.findBySeed(seed, config);
      if (existing) {
        return { ...existing, source: 'store' };
      }
    }
    const created = generateCanonicalDeck(seed, config);
    store?.save(created);
    return created;
  },
});
