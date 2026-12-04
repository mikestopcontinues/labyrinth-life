import { ensureWasmReady } from '#wasm-runtime';
import { CANONICAL_THEME, oklchToHex, type ResolvedTheme, type RoleCandidate } from './theme';
import { POWER_NAMES, type CardDef, type PowerMeta, type PowerName, type PowerSpec } from './types';
import { parseWasmJson } from './wasmJson';

export type DeckGenerationConfig = {
  /** Max allowed spread between highest- and lowest-valued power across all cards (canonical: 1). */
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

export type DeckSpec = {
  readonly seed: string;
  /** Arbitrary power IDs to build pairs for (e.g., all 16 canonical powers or a 12-power subset). */
  readonly powers: readonly string[];
  /** Candidate roles containing >= 1 role for every unordered pair of `powers`. */
  readonly rolePool: readonly RoleCandidate[];
  readonly config?: Partial<DeckGenerationConfig>;
};

export type GeneratedDeck = {
  readonly seed: string;
  /** Deterministic content hash of `(powers, config, rolePool)` for cache isolation. */
  readonly specHash: string;
  readonly powers: readonly string[];
  readonly config: DeckGenerationConfig;
  readonly cards: readonly CardDef[];
  /** Observed `max(powerValue) - min(powerValue)` across all powers in the deck. */
  readonly powerValueDelta: number;
  /** Whether the deck was recalled from a persistent store or freshly generated. */
  readonly source: 'generated' | 'store';
};

export type DeckStore = {
  readonly findBySeed: (
    seed: string,
    config: DeckGenerationConfig,
    specHash?: string,
  ) => GeneratedDeck | null;
  readonly save: (deck: GeneratedDeck) => void;
};

export type AsyncDeckStore = {
  readonly findBySeed: (
    seed: string,
    config: DeckGenerationConfig,
    specHash?: string,
  ) => Promise<GeneratedDeck | null>;
  readonly save: (deck: GeneratedDeck) => Promise<void>;
};

export type DeckGenerator = {
  readonly getOrCreateDeck: (
    seed: string,
    config?: Partial<DeckGenerationConfig>,
    options?: { readonly powers?: readonly string[]; readonly theme?: ResolvedTheme },
  ) => GeneratedDeck;
};

export const resolveDeckConfig = (
  overrides?: Partial<DeckGenerationConfig>,
): DeckGenerationConfig => ({
  maxDelta: overrides?.maxDelta ?? DEFAULT_DECK_CONFIG.maxDelta,
  maxTries: overrides?.maxTries ?? DEFAULT_DECK_CONFIG.maxTries,
  spanValue: overrides?.spanValue ?? DEFAULT_DECK_CONFIG.spanValue,
  exitValue: overrides?.exitValue ?? DEFAULT_DECK_CONFIG.exitValue,
});

// Canonical rule copy (`blurb`, `description`) lives in `labyrinth-rules` (Rust).
let cachedPowerSpecs: Readonly<Record<PowerName, PowerSpec>> | null = null;

export const getPowerSpecs = (): Readonly<Record<PowerName, PowerSpec>> => {
  if (!cachedPowerSpecs) {
    const list = parseWasmJson<PowerSpec[]>(ensureWasmReady().wasm_get_power_specs());
    const map: Partial<Record<PowerName, PowerSpec>> = {};
    for (const spec of list) {
      map[spec.id] = spec;
    }
    cachedPowerSpecs = {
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
  }
  return cachedPowerSpecs;
};

const makePowerMetaEntry = (name: PowerName, theme: ResolvedTheme): PowerMeta => {
  const color = theme.style.colors[name];
  if (!color) {
    throw new Error(`Theme "${theme.id}" is missing style.colors entry for power "${name}".`);
  }
  const hex = oklchToHex(color.oklch);
  const override = theme.content.powerOverrides[name];
  return {
    name,
    colorName: color.name,
    oklch: color.oklch,
    hex,
    tone: color.tone,
    get blurb(): string {
      return override?.blurb ?? getPowerSpecs()[name].blurb;
    },
    get description(): string {
      return override?.description ?? getPowerSpecs()[name].description;
    },
  };
};

/**
 * Builds a complete `PowerMeta` map combining `labyrinth-rules` canonical rule copy
 * with a `ResolvedTheme`'s OKLCH colors and optional copy overrides.
 */
export const getPowerMetaMap = (
  theme: ResolvedTheme = CANONICAL_THEME,
): Readonly<Record<PowerName, PowerMeta>> => ({
  deviance: makePowerMetaEntry('deviance', theme),
  charm: makePowerMetaEntry('charm', theme),
  philosophy: makePowerMetaEntry('philosophy', theme),
  brawn: makePowerMetaEntry('brawn', theme),
  logic: makePowerMetaEntry('logic', theme),
  creativity: makePowerMetaEntry('creativity', theme),
  wit: makePowerMetaEntry('wit', theme),
  greed: makePowerMetaEntry('greed', theme),
  luck: makePowerMetaEntry('luck', theme),
  gusto: makePowerMetaEntry('gusto', theme),
  'know-how': makePowerMetaEntry('know-how', theme),
  command: makePowerMetaEntry('command', theme),
  stealth: makePowerMetaEntry('stealth', theme),
  faith: makePowerMetaEntry('faith', theme),
  curiosity: makePowerMetaEntry('curiosity', theme),
  lust: makePowerMetaEntry('lust', theme),
});

export const POWER_META: Readonly<Record<PowerName, PowerMeta>> = getPowerMetaMap(CANONICAL_THEME);

export const POWER_META_LIST: readonly PowerMeta[] = POWER_NAMES.map((name) => POWER_META[name]);

export const PLAYER_COLORS: readonly string[] = CANONICAL_THEME.style.playerColors;

const buildWireSpec = (spec: DeckSpec) => ({
  seed: spec.seed,
  powers: [...spec.powers],
  rolePool: spec.rolePool,
  config: resolveDeckConfig(spec.config),
});

/**
 * Computes a deterministic 64-bit hex hash of `(powers, config, rolePool)` for deck caching.
 */
export const computeDeckSpecHash = (spec: Omit<DeckSpec, 'seed'>): string =>
  ensureWasmReady().wasm_compute_spec_hash(JSON.stringify(buildWireSpec({ ...spec, seed: '' })));

/**
 * Generates a value-balanced deck via `labyrinth-deck` (Rust WASM) for any power set & role pool.
 */
export const generateDeck = (spec: DeckSpec): GeneratedDeck => {
  const raw = ensureWasmReady().wasm_generate_deck(JSON.stringify(buildWireSpec(spec)));
  return parseWasmJson<GeneratedDeck>(raw);
};

/**
 * Builds the canonical `DeckSpec` from `data/roles/base.json` + a `ResolvedTheme` (default Canonical).
 */
export const createCanonicalDeckSpec = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
  options?: {
    readonly powers?: readonly string[];
    readonly theme?: ResolvedTheme;
  },
): DeckSpec => {
  const theme = options?.theme ?? CANONICAL_THEME;
  return {
    seed,
    powers: options?.powers ?? POWER_NAMES,
    rolePool: theme.content.rolePool,
    config: resolveDeckConfig(config),
  };
};

/**
 * Generates a value-balanced canonical Labyrinth Life deck via `labyrinth-deck` (Rust WASM).
 */
export const generateCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
  options?: {
    readonly powers?: readonly string[];
    readonly theme?: ResolvedTheme;
  },
): GeneratedDeck => generateDeck(createCanonicalDeckSpec(seed, config, options));

export const createCanonicalDeck = (
  seed: string,
  config?: Partial<DeckGenerationConfig>,
  options?: {
    readonly powers?: readonly string[];
    readonly theme?: ResolvedTheme;
  },
): readonly CardDef[] => generateCanonicalDeck(seed, config, options).cards;

export const computePowerValueTotals = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): Readonly<Record<string, number>> => {
  const raw = ensureWasmReady().wasm_compute_power_value_totals(
    JSON.stringify(cards),
    JSON.stringify(config),
  );
  return parseWasmJson<Record<string, number>>(raw);
};

export const computePowerValueDelta = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): number =>
  ensureWasmReady().wasm_compute_power_value_delta(JSON.stringify(cards), JSON.stringify(config));

export const createDeckGenerator = (store?: DeckStore): DeckGenerator => ({
  getOrCreateDeck(
    seed: string,
    configOverrides?: Partial<DeckGenerationConfig>,
    options?: { readonly powers?: readonly string[]; readonly theme?: ResolvedTheme },
  ): GeneratedDeck {
    const config = resolveDeckConfig(configOverrides);
    const spec = createCanonicalDeckSpec(seed, config, options);
    const specHash = computeDeckSpecHash(spec);
    if (store) {
      const existing = store.findBySeed(seed, config, specHash);
      if (existing) {
        return { ...existing, source: 'store' };
      }
    }
    const created = generateDeck(spec);
    store?.save(created);
    return created;
  },
});
