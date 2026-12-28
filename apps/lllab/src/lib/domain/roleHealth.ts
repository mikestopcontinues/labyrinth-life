import * as v from 'valibot';
import { nullRecord, ownLookup } from './narrow';
import {
  computeLiveRepeatedStems,
  extractRoleContentStems,
  LORE_STEM_ALLOWANCE,
  type LiveRepeatedStemsResult,
  type RepeatedStemEntry,
} from './roleHealthStems';

export {
  computeLiveRepeatedStems,
  extractRoleContentStems,
  type LiveRepeatedStemsResult,
  type RepeatedStemEntry,
};

export const ROLE_DIMENSIONS = [
  'ontology',
  'worldLayer',
  'register',
  'comedicDevice',
  'humanDomain',
] as const;

export const RoleDimensionKeySchema = v.picklist(ROLE_DIMENSIONS);
export type RoleDimensionKey = v.InferOutput<typeof RoleDimensionKeySchema>;

export interface DimensionMeta {
  readonly title: string;
  readonly subtitle: string;
  readonly order: number;
  readonly maxShown: number;
}

export const DIMENSION_META: Readonly<Record<RoleDimensionKey, DimensionMeta>> = {
  ontology: {
    title: 'Who You Play',
    subtitle: 'Everyday jobs and personas alongside a flavor budget of oddities',
    order: 1,
    maxShown: 3,
  },
  worldLayer: {
    title: 'World & Setting',
    subtitle: 'Mix of humanity, Labyrinth lore, and life metaphor',
    order: 2,
    maxShown: 3,
  },
  register: {
    title: 'Comedy Tone',
    subtitle: 'Spread across clever wit, satire, warmth, sly mischief, and absurdity',
    order: 3,
    maxShown: 7,
  },
  comedicDevice: {
    title: 'Joke Style',
    subtitle: 'Variety of punchline shapes so cards do not repeat the same formula',
    order: 4,
    maxShown: 7,
  },
  humanDomain: {
    title: 'Walk of Life',
    subtitle: 'All 12 domains represented across the 120 roles (arts, commerce, trades, etc.)',
    order: 5,
    maxShown: 12,
  },
};

export const MYTHIC_CREATURE_OR_ODDITY = 'mythic_creature_or_oddity';

const LEGACY_NONHUMAN_ONTOLOGIES = new Set([
  MYTHIC_CREATURE_OR_ODDITY,
  'sentient_mythic_or_anthropomorphic_agent',
  'low_agency_creature',
  'inanimate_object_or_abstract',
  'nonhuman_creature_entity',
]);

export function normalizeOntologySlug(slug?: string): string | undefined {
  if (!slug) return undefined;
  return LEGACY_NONHUMAN_ONTOLOGIES.has(slug) ? MYTHIC_CREATURE_OR_ODDITY : slug;
}

export interface CategoryCredibleBand {
  readonly target: number;
  readonly low95: number;
  readonly high95: number;
  readonly cards120Target?: number;
  readonly cards120Band?: readonly [number, number];
}

/**
 * Normalizes a dimension's 95% credible-band map, merging any legacy non-human
 * ontology keys under `mythic_creature_or_oddity` and clamping bounds to `[0, 1]`.
 */
export function normalizeCredibleBandMap(
  dim: RoleDimensionKey,
  source: Readonly<Record<string, CategoryCredibleBand>> | undefined,
): Record<string, CategoryCredibleBand> {
  const out = nullRecord<CategoryCredibleBand>();
  if (!source) return out;
  if (dim !== 'ontology') {
    for (const [k, band] of Object.entries(source)) {
      out[k] = { ...band };
    }
    return out;
  }
  for (const [k, band] of Object.entries(source)) {
    const norm = normalizeOntologySlug(k) ?? k;
    const prev = ownLookup(out, norm);
    if (!prev) {
      out[norm] = { ...band };
    } else {
      out[norm] = {
        target: Math.min(1, prev.target + band.target),
        low95: Math.min(1, prev.low95 + band.low95),
        high95: Math.min(1, prev.high95 + band.high95),
      };
    }
  }
  return out;
}

export function isNonHumanOntologySlug(slug?: string): boolean {
  return normalizeOntologySlug(slug) === MYTHIC_CREATURE_OR_ODDITY;
}

export const CATEGORY_LABELS: Readonly<Record<string, string>> = {
  // Who You Play
  human_vocational_aspirational: 'Jobs & ambitions',
  human_relational_persona: 'Relationships & social',
  mythic_creature_or_oddity: 'Oddities',
  // World & Setting
  universal_human_mosaic: 'Humanity',
  diegetic_labyrinth_lore: 'Labyrinth lore',
  life_navigation_metaphor: 'Life metaphor',
  // Comedy Tone
  highbrow_intellectual_wit: 'Clever / bookish wit',
  wry_institutional_civic_satire: 'Institutional satire',
  transgressive_adult_boundary: 'Cheeky / edgy',
  sly_and_mischievous: 'Sly & mischievous',
  deadpan_meta_restraint: 'Dry & deadpan',
  aspirational_human_warmth: 'Warm / aspirational',
  absurdist_mythic_play: 'Absurd / mythic',
  // Joke Style
  lexical_blend_idiom_twist: 'Wordplay / idiom twist',
  deflating_qualifier: 'Deflating punchline',
  high_low_vocational_collision: 'High / low contrast',
  diegetic_institution_satire: 'Labyrinth bureaucracy',
  self_detonating_oxymoron: 'Self-undercutting twist',
  deadpan_relational_restraint: 'Dry understatement',
  named_character_pathos: 'Named character story',
  // Walk of Life
  arts_media_performance: 'Arts & media',
  commerce_hustle: 'Commerce & hustle',
  faith_seekers: 'Faith & seekers',
  skilled_trades_labor: 'Trades & craft',
  academia_letters: 'Academia & letters',
  civic_politics_law: 'Civic & law',
  science_medicine_tech: 'Science & tech',
  kinship_everyday: 'Family & everyday',
  athletics_exploration: 'Sports & exploration',
  romance_subculture: 'Romance & subculture',
  espionage_margins: 'Espionage & margins',
  surreal_mythic_exception: 'Mythic exceptions',
};

export function humanCategory(slug: string): string {
  const normalized = normalizeOntologySlug(slug) ?? slug;
  return ownLookup(CATEGORY_LABELS, normalized) ?? normalized.replaceAll('_', ' ');
}

export function humanDimension(dim: RoleDimensionKey): string {
  return DIMENSION_META[dim].title;
}

export interface LiveDimensionDistributions {
  readonly shares: Readonly<Record<RoleDimensionKey, Readonly<Record<string, number>>>>;
  readonly counts: Readonly<Record<RoleDimensionKey, Readonly<Record<string, number>>>>;
}

export type SoftSharesByDimension = Partial<
  Record<RoleDimensionKey, Readonly<Record<string, number>>>
>;

export interface LiveDimensionCardInput extends Partial<Record<RoleDimensionKey, string>> {
  readonly softShares?: SoftSharesByDimension;
}

/**
 * Formats fractional card-equivalent counts cleanly (integers without `.0`,
 * non-integers to 1 decimal place so floating-point tails like `10.899999999999999`
 * never surface in UI strings).
 */
export function formatCardCount(count: number): string {
  const rounded = Math.round(count * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

/**
 * Computes exact live card-equivalent counts and shares across the 5 variety dimensions
 * using Selective Gated `70/30` + 4-critic `softShares` when present (falling back to
 * hard single-tag tallies when `softShares` is omitted or empty for a dimension).
 */
export function computeLiveDimensionDistributions(
  cards: readonly LiveDimensionCardInput[],
): LiveDimensionDistributions {
  const total = cards.length;
  const counts: Record<RoleDimensionKey, Record<string, number>> = {
    ontology: nullRecord<number>(),
    worldLayer: nullRecord<number>(),
    register: nullRecord<number>(),
    comedicDevice: nullRecord<number>(),
    humanDomain: nullRecord<number>(),
  };
  const shares: Record<RoleDimensionKey, Record<string, number>> = {
    ontology: nullRecord<number>(),
    worldLayer: nullRecord<number>(),
    register: nullRecord<number>(),
    comedicDevice: nullRecord<number>(),
    humanDomain: nullRecord<number>(),
  };

  for (const card of cards) {
    for (const dim of ROLE_DIMENSIONS) {
      const soft = card.softShares?.[dim];
      let usedSoft = false;
      if (soft) {
        let weightSum = 0;
        const positiveEntries: [string, number][] = [];
        for (const [k, rawW] of Object.entries(soft)) {
          if (typeof rawW === 'number' && Number.isFinite(rawW) && rawW > 0) {
            const normKey = dim === 'ontology' ? (normalizeOntologySlug(k) ?? k) : k;
            positiveEntries.push([normKey, rawW]);
            weightSum += rawW;
          }
        }
        if (weightSum > 0) {
          for (const [key, w] of positiveEntries) {
            counts[dim][key] = (ownLookup(counts[dim], key) ?? 0) + w / weightSum;
          }
          usedSoft = true;
        }
      }
      if (!usedSoft) {
        const raw = card[dim];
        const val = dim === 'ontology' ? normalizeOntologySlug(raw) : raw;
        if (!val) continue;
        counts[dim][val] = (ownLookup(counts[dim], val) ?? 0) + 1;
      }
    }
  }

  if (total > 0) {
    for (const dim of ROLE_DIMENSIONS) {
      for (const [cat, c] of Object.entries(counts[dim])) {
        shares[dim][cat] = c / total;
      }
    }
  }

  return { shares, counts };
}

export interface RankedRoleOptionLike {
  readonly opt: {
    readonly optionNumber: number;
    readonly isOriginal: boolean;
  };
  readonly displayRank: number;
}

/**
 * Keeps up to `maxCount` (default 12) highest-ranked suggestions while
 * guaranteeing the card's original role (and any currently selected option)
 * is always visible in its ranked position.
 */
export function selectVisibleRoleOptions<T extends RankedRoleOptionLike>(
  sortedOptions: readonly T[],
  maxCount = 12,
  selectedOptionNumber?: number,
): T[] {
  if (sortedOptions.length <= maxCount) {
    return [...sortedOptions];
  }

  const chosen = new Set<number>();
  for (let i = 0; i < maxCount; i++) {
    chosen.add(i);
  }

  const ensureIncluded = (predicate: (item: T) => boolean) => {
    const idx = sortedOptions.findIndex(predicate);
    if (idx === -1 || chosen.has(idx)) return;
    // Evict the lowest-ranked non-pinned item currently in the visible set
    const evictIdx = [...chosen]
      .toSorted((a, b) => b - a)
      .find((i) => {
        const item = sortedOptions[i]!;
        if (item.opt.isOriginal) return false;
        if (selectedOptionNumber !== undefined && item.opt.optionNumber === selectedOptionNumber) {
          return false;
        }
        return true;
      });
    if (evictIdx !== undefined) {
      chosen.delete(evictIdx);
      chosen.add(idx);
    }
  };

  ensureIncluded((item) => item.opt.isOriginal);
  if (selectedOptionNumber !== undefined) {
    ensureIncluded((item) => item.opt.optionNumber === selectedOptionNumber);
  }

  return [...chosen].toSorted((a, b) => a - b).map((i) => sortedOptions[i]!);
}

export interface SearchableRoleLike {
  readonly id: string;
  readonly flatName: string;
  readonly printName: string;
  readonly powers: readonly string[];
}

function normalizeSearchPhrase(text: string): string {
  return text.replace(/\s+/g, ' ').trim();
}

function collapseHyphenBreaks(text: string): string {
  return text
    .replace(/-\s*\n\s*/g, '-')
    .replace(/\s+/g, ' ')
    .trim();
}

/**
 * Matches a role card against a user search query using card ID, power names,
 * the active/selected role text, AND the original role name (both flat and line-broken).
 */
export function matchesRoleSearch(
  role: SearchableRoleLike,
  currentText: string,
  rawQuery: string,
): boolean {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return true;

  const hay = [
    role.id,
    role.flatName,
    normalizeSearchPhrase(role.printName),
    collapseHyphenBreaks(role.printName),
    normalizeSearchPhrase(currentText),
    collapseHyphenBreaks(currentText),
    role.powers.join(' '),
  ]
    .join(' ')
    .toLowerCase();

  return hay.includes(q);
}

export type RoleTierKey =
  | 'top_classic'
  | 'solid_keeper'
  | 'borderline_polish'
  | 'consensus_iterate';

/**
 * Derives a role's live quality tier from its active 0–100 composite score so edited
 * cards shed stale pre-edit `Needs rewrite` badges immediately.
 */
export function deriveLiveRoleTier(score100: number): RoleTierKey {
  if (score100 >= 80) return 'top_classic';
  if (score100 >= 65) return 'solid_keeper';
  if (score100 >= 50) return 'borderline_polish';
  return 'consensus_iterate';
}

export interface LiveDeckObjectiveResult {
  readonly totalObjective100: number;
  readonly meanContextualUtility100: number;
  readonly klPenaltyTotal: number;
  readonly klByAxis: Record<string, number>;
  readonly collisionPenaltyTotal: number;
}

const ZERO_Q_EPS = 1e-6;

/**
 * Single-category generalized KL (Bregman I-divergence) term:
 *   `D_I(p || q) = p * ln(p / q) - p + q` for `p > 0, q > 0`,
 *   continuous limit `D_I(0 || q) = q`, and `0` when `p === q`.
 * Strictly non-negative and convex for both under-representation (`p < q`) and
 * over-representation (`p > q`), matching `lablife-jury::credible_band_kl_divergence`.
 */
export function generalizedKlTerm(p: number, q: number): number {
  const pClamped = Number.isFinite(p) && p > 0 ? p : 0;
  const qClamped = Number.isFinite(q) && q > 0 ? q : 0;
  if (Math.abs(pClamped - qClamped) <= 1e-12) return 0;
  if (pClamped === 0) return qClamped;
  const qSafe = qClamped > 0 ? qClamped : ZERO_Q_EPS;
  return Math.max(0, pClamped * Math.log(pClamped / qSafe) - pClamped + qSafe);
}

/**
 * Unrounded credible-band generalized KL (Bregman I-divergence) for one variety dimension,
 * matching `lablife-jury::credible_band_kl_divergence` across Rust and TypeScript.
 */
export function credibleBandKlDivergence(
  shares: Readonly<Record<string, number>>,
  bands: Readonly<Record<string, CategoryCredibleBand>>,
  prior?: Readonly<Record<string, number>>,
): number {
  const keys = new Set([
    ...Object.keys(shares),
    ...(prior ? Object.keys(prior) : []),
    ...Object.keys(bands),
  ]);

  let axisKl = 0;
  for (const cat of keys) {
    const rawP = ownLookup(shares, cat) ?? 0;
    const p = Number.isFinite(rawP) && rawP > 0 ? rawP : 0;
    const band = ownLookup(bands, cat);
    if (band) {
      const lo = Number.isFinite(band.low95) && band.low95 > 0 ? band.low95 : 0;
      const hi = Number.isFinite(band.high95) && band.high95 > lo ? band.high95 : lo;
      const q = p < lo ? lo : p > hi ? hi : p;
      axisKl += generalizedKlTerm(p, q);
    } else if (prior) {
      const q = ownLookup(prior, cat);
      if (q !== undefined && Number.isFinite(q) && q > 0) {
        axisKl += generalizedKlTerm(p, q);
      }
    }
  }
  return Math.max(0, axisKl);
}

/**
 * Computes live overall deck health from the user's active 120 selections:
 *   `totalObjective100 = meanQuality100 - klPenaltyTotal - collisionPenaltyTotal`
 * where per-axis generalized KL (Bregman I-divergence) is 0 inside each category's
 * 95% credible band and strictly positive for both under- and over-representation.
 */
export function computeLiveDeckHealthObjective(input: {
  readonly meanQuality100: number;
  readonly distributions: LiveDimensionDistributions;
  readonly priors?: Readonly<Record<string, Readonly<Record<string, number>>>>;
  readonly priorBands?: Readonly<Record<string, Readonly<Record<string, CategoryCredibleBand>>>>;
  readonly repeatedStems: readonly RepeatedStemEntry[];
}): LiveDeckObjectiveResult {
  const klByAxis: Record<string, number> = {};
  let klSum = 0;

  for (const dim of ROLE_DIMENSIONS) {
    const shares = input.distributions.shares[dim] ?? {};
    const rawPrior = ownLookup(input.priors, dim);
    const prior = nullRecord<number>();
    if (rawPrior) {
      for (const [k, val] of Object.entries(rawPrior)) {
        const norm = dim === 'ontology' ? (normalizeOntologySlug(k) ?? k) : k;
        prior[norm] = (ownLookup(prior, norm) ?? 0) + val;
      }
    }
    const bands = normalizeCredibleBandMap(dim, ownLookup(input.priorBands, dim));
    const axisKl = credibleBandKlDivergence(shares, bands, prior);
    const clampedAxisKl = Math.max(0, Math.round(axisKl * 10000) / 10000);
    klByAxis[dim] = clampedAxisKl;
    klSum += clampedAxisKl;
  }

  let excessStemOccurrences = 0;
  for (const entry of input.repeatedStems) {
    const allow = ownLookup(LORE_STEM_ALLOWANCE, entry.stem) ?? 1;
    excessStemOccurrences += Math.max(0, entry.count - allow);
  }

  const klPenaltyTotal = Math.round(klSum * 5.5 * 10000) / 10000;
  const collisionPenaltyTotal = Math.round(excessStemOccurrences * 0.11 * 10000) / 10000;
  const meanContextualUtility100 = Math.round(input.meanQuality100 * 10000) / 10000;
  const totalObjective100 =
    Math.round((meanContextualUtility100 - klPenaltyTotal - collisionPenaltyTotal) * 10000) / 10000;

  return {
    totalObjective100,
    meanContextualUtility100,
    klPenaltyTotal,
    klByAxis,
    collisionPenaltyTotal,
  };
}
