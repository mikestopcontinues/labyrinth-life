import * as v from 'valibot';
import { nullRecord, ownLookup } from './narrow';

export const ROLE_DIMENSIONS = [
  'ontology',
  'worldLayer',
  'register',
  'comedicDevice',
  'humanDomain',
] as const;

const RoleDimensionKeySchema = v.picklist(ROLE_DIMENSIONS);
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

const MYTHIC_CREATURE_OR_ODDITY = 'mythic_creature_or_oddity';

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

export const CategoryCredibleBandSchema = v.object({
  target: v.number(),
  low95: v.number(),
  high95: v.number(),
  cards120Target: v.optional(v.number()),
  cards120Band: v.optional(v.tuple([v.number(), v.number()])),
});
export type CategoryCredibleBand = v.InferOutput<typeof CategoryCredibleBandSchema>;

/**
 * Normalizes a dimension's 95% credible-band map for bar display, merging legacy non-human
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

const CATEGORY_LABELS: Readonly<Record<string, string>> = {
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

const RepeatedStemSchema = v.object({
  stem: v.string(),
  count: v.number(),
  cardIds: v.array(v.string()),
});
export type RepeatedStemEntry = v.InferOutput<typeof RepeatedStemSchema>;

const DimensionNumberMapSchema = v.object({
  ontology: v.record(v.string(), v.number()),
  worldLayer: v.record(v.string(), v.number()),
  register: v.record(v.string(), v.number()),
  comedicDevice: v.record(v.string(), v.number()),
  humanDomain: v.record(v.string(), v.number()),
});

const RoleDimensionDistributionsSchema = v.object({
  shares: DimensionNumberMapSchema,
  counts: DimensionNumberMapSchema,
});
export type LiveDimensionDistributions = v.InferOutput<typeof RoleDimensionDistributionsSchema>;

const RoleDeckObjectiveSchema = v.object({
  totalObjective100: v.number(),
  meanContextualUtility100: v.number(),
  klPenaltyTotal: v.number(),
  klByAxis: v.record(v.string(), v.number()),
  collisionPenaltyTotal: v.number(),
});

export const RoleDeckHealthSchema = v.object({
  objective: RoleDeckObjectiveSchema,
  distributions: RoleDimensionDistributionsSchema,
  repeatedStems: v.array(RepeatedStemSchema),
  cardIdsByStem: v.record(v.string(), v.array(v.string())),
  activeTiersByCardId: v.record(v.string(), v.string()),
  modifiedCount: v.number(),
});
export type RoleDeckHealthPayload = v.InferOutput<typeof RoleDeckHealthSchema>;

/**
 * Formats fractional card-equivalent counts cleanly (integers without `.0`,
 * non-integers to 1 decimal place so floating-point tails never surface in UI strings).
 */
export function formatCardCount(count: number): string {
  const rounded = Math.round(count * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

export interface RankedRoleOptionLike {
  readonly opt: {
    readonly optionNumber: number;
    readonly isOriginal: boolean;
  };
  readonly displayRank: number;
}

/**
 * Keeps up to `maxCount` (default 12) highest-ranked suggestions while guaranteeing
 * the card's original role (and any currently selected option) stays visible in order.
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
