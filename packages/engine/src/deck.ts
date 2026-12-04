import chroma from 'chroma-js';
import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import type { CardDef, PowerMeta, PowerName } from './types';

export type DeckGenerationConfig = {
  /** Max allowed spread between highest- and lowest-valued power across all 120 cards (canonical: 1). */
  readonly maxDelta: number;
  /** Maximum restart attempts if a pass finishes above maxDelta (canonical: 10). */
  readonly maxTries: number;
  /** Valuation weight for each internal span segment (`path_se`, `path_sw`). Default: 1. */
  readonly spanValue: number;
  /** Valuation weight for an outer exit segment (`path_nn`). Default: 1.5. */
  readonly exitValue: number;
};

export const DEFAULT_DECK_CONFIG: DeckGenerationConfig = {
  maxDelta: 1,
  maxTries: 10,
  spanValue: 1,
  exitValue: 1.5,
};

export type GeneratedDeck = {
  readonly seed: string;
  readonly config: DeckGenerationConfig;
  readonly cards: readonly CardDef[];
  /** Observed `max(powerValue) - min(powerValue)` across all 16 powers. */
  readonly powerValueDelta: number;
  /** Whether the deck was recalled from a persistent store or freshly generated. */
  readonly source: 'generated' | 'store';
};

export type DeckStore = {
  readonly findBySeed: (seed: string, config: DeckGenerationConfig) => GeneratedDeck | null;
  readonly save: (deck: GeneratedDeck) => void;
};

export type AsyncDeckStore = {
  readonly findBySeed: (
    seed: string,
    config: DeckGenerationConfig,
  ) => Promise<GeneratedDeck | null>;
  readonly save: (deck: GeneratedDeck) => Promise<void>;
};

export type DeckGenerator = {
  readonly getOrCreateDeck: (seed: string, config?: Partial<DeckGenerationConfig>) => GeneratedDeck;
};

export const resolveDeckConfig = (
  overrides?: Partial<DeckGenerationConfig>,
): DeckGenerationConfig => ({
  maxDelta: overrides?.maxDelta ?? DEFAULT_DECK_CONFIG.maxDelta,
  maxTries: overrides?.maxTries ?? DEFAULT_DECK_CONFIG.maxTries,
  spanValue: overrides?.spanValue ?? DEFAULT_DECK_CONFIG.spanValue,
  exitValue: overrides?.exitValue ?? DEFAULT_DECK_CONFIG.exitValue,
});

type RawPowerDef = {
  readonly name: PowerName;
  readonly blurb: string;
  readonly description: string;
  readonly colorName: string;
  readonly oklch: readonly [number, number, number];
};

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

/**
 * Generates a full value-balanced 120-card Labyrinth Life deck via the canonical Rust WASM core.
 */
export const generateCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
): GeneratedDeck => {
  const resolved = resolveDeckConfig(config);
  const raw = ensureWasmReady().wasm_generate_canonical_deck(seed, JSON.stringify(resolved));
  return parseWasmJson<GeneratedDeck>(raw);
};

export const createCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
): readonly CardDef[] => generateCanonicalDeck(seed, config).cards;

export const computePowerValueTotals = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): Readonly<Record<PowerName, number>> => {
  const raw = ensureWasmReady().wasm_compute_power_value_totals(
    JSON.stringify(cards),
    JSON.stringify(config),
  );
  return parseWasmJson<Record<PowerName, number>>(raw);
};

export const computePowerValueDelta = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): number =>
  ensureWasmReady().wasm_compute_power_value_delta(JSON.stringify(cards), JSON.stringify(config));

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
