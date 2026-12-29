import {
  CANONICAL_POWER_META,
  CANONICAL_SEAT_COLORS,
  isPower,
  THEME_CATALOG,
} from '@lablife/contract';
import { ensureWasmReady } from '#wasm-runtime';
import { getCanonicalTheme, oklchToHex, type ResolvedTheme, type RoleCandidate } from './theme';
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

const buildCanonicalPowerSpecs = (): Readonly<Record<PowerName, PowerSpec>> => {
  const map: Partial<Record<PowerName, PowerSpec>> = {};
  for (const meta of THEME_CATALOG.powers) {
    if (isPower(meta.id)) {
      map[meta.id] = { id: meta.id, blurb: meta.blurb, description: meta.description };
    }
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

// Canonical rule copy (`blurb`, `description`) generated from `lablife-core` into `THEME_CATALOG` (zero WASM required).
const CANONICAL_POWER_SPECS: Readonly<Record<PowerName, PowerSpec>> = buildCanonicalPowerSpecs();

export const getPowerSpecs = (): Readonly<Record<PowerName, PowerSpec>> => CANONICAL_POWER_SPECS;

const makeCanonicalPowerMetaEntry = (name: PowerName): PowerMeta => {
  const meta = CANONICAL_POWER_META[name]!;
  return {
    name,
    colorName: meta.colorName,
    oklch: meta.oklch,
    hex: meta.hex,
    tone: meta.tone,
    blurb: meta.blurb,
    description: meta.description,
  };
};

const makeThemedPowerMetaEntry = (name: PowerName, theme: ResolvedTheme): PowerMeta => {
  const canonical = CANONICAL_POWER_META[name]!;
  const color = theme.style.colors[name];
  const spec = CANONICAL_POWER_SPECS[name];
  const override = theme.content.powerOverrides[name];
  return {
    name,
    colorName: color?.name ?? canonical.colorName,
    oklch: color?.oklch ?? canonical.oklch,
    hex: color ? oklchToHex(color.oklch) : canonical.hex,
    tone: color?.tone ?? canonical.tone,
    blurb: override?.blurb ?? spec.blurb,
    description: override?.description ?? spec.description,
  };
};

const buildPowerMetaRecord = (
  entryFor: (name: PowerName) => PowerMeta,
): Readonly<Record<PowerName, PowerMeta>> => ({
  deviance: entryFor('deviance'),
  charm: entryFor('charm'),
  philosophy: entryFor('philosophy'),
  brawn: entryFor('brawn'),
  logic: entryFor('logic'),
  creativity: entryFor('creativity'),
  wit: entryFor('wit'),
  greed: entryFor('greed'),
  luck: entryFor('luck'),
  gusto: entryFor('gusto'),
  'know-how': entryFor('know-how'),
  command: entryFor('command'),
  stealth: entryFor('stealth'),
  faith: entryFor('faith'),
  curiosity: entryFor('curiosity'),
  lust: entryFor('lust'),
});

export const POWER_META: Readonly<Record<PowerName, PowerMeta>> = buildPowerMetaRecord(
  makeCanonicalPowerMetaEntry,
);

/**
 * Builds a complete `PowerMeta` map combining `@lablife/contract` canonical rule copy
 * with a `ResolvedTheme`'s OKLCH colors and optional copy overrides.
 */
export const getPowerMetaMap = (theme?: ResolvedTheme): Readonly<Record<PowerName, PowerMeta>> => {
  if (!theme) return POWER_META;
  return buildPowerMetaRecord((name) => makeThemedPowerMetaEntry(name, theme));
};

export const POWER_META_LIST: readonly PowerMeta[] = POWER_NAMES.map((name) => POWER_META[name]);

export const PLAYER_COLORS: readonly string[] = CANONICAL_SEAT_COLORS;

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
 * Generates a value-balanced deck via `lablife-core` (Rust WASM) for any power set & role pool.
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
  const theme = options?.theme ?? getCanonicalTheme();
  return {
    seed,
    powers: options?.powers ?? POWER_NAMES,
    rolePool: theme.content.rolePool,
    config: resolveDeckConfig(config),
  };
};

/**
 * Generates a value-balanced canonical Labyrinth Life deck via `lablife-core` (Rust WASM).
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
