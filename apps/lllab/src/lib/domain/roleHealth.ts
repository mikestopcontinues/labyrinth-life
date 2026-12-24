import * as v from 'valibot';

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
  if (!source) return {};
  if (dim !== 'ontology') return { ...source };
  const out: Record<string, CategoryCredibleBand> = {};
  for (const [k, band] of Object.entries(source)) {
    const norm = normalizeOntologySlug(k) ?? k;
    const prev = out[norm];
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
  return CATEGORY_LABELS[normalized] ?? normalized.replaceAll('_', ' ');
}

export function humanDimension(dim: RoleDimensionKey): string {
  return DIMENSION_META[dim].title;
}

const STOPWORDS = new Set([
  'a',
  'an',
  'the',
  'of',
  'in',
  'on',
  'at',
  'to',
  'for',
  'with',
  'by',
  'from',
  'and',
  'or',
  'but',
  'not',
  'who',
  'that',
  'this',
  'whose',
  'you',
  'your',
  'his',
  'her',
  'its',
  'our',
  'their',
  'one',
  'two',
  'three',
  'into',
  'over',
  'under',
  'between',
  'without',
  'after',
  'before',
  'very',
  'just',
  'another',
  'other',
  'some',
  'any',
  'most',
  'least',
  'only',
  'own',
  'new',
  'old',
  'local',
  'man',
  'men',
  'woman',
  'guy',
  'fellow',
  'first',
  'last',
  'good',
  'best',
  'better',
  'high',
  'higher',
  'true',
  'truly',
  'free',
  'late',
  'back',
  'long',
  'short',
  'wrong',
  'right',
  'dead',
  'end',
  'lost',
  'found',
  'made',
  'make',
  'take',
  'taking',
  'move',
  'moving',
  'mover',
  'turn',
  'turned',
  'time',
  'life',
  'live',
  'work',
  'worker',
  'working',
  'paid',
  'pro',
  'non',
  'self',
  'half',
  'would',
  'could',
  'should',
  'will',
  'all',
  'plus',
  'someone',
  'anyone',
  'everyone',
  'nobody',
  'something',
  'anything',
  'everything',
  'nothing',
  'else',
]);

/**
 * Generic spatial or occupational nouns allowed more than once across 120 cards
 * (aligned with `deckRoleOptimizer.ts`), whereas specific named Maze-World places
 * and institutions remain hapax (`allowance = 1`).
 */
const LORE_STEM_ALLOWANCE: Readonly<Record<string, number>> = {
  maze: 5,
  quadrangle: 2,
  corridor: 2,
  hallway: 2,
  shortcut: 2,
  detour: 2,
  theseus: 2,
  professor: 2,
  minister: 2,
};

/**
 * Extracts normalized whole-word content stems from a role's active display copy.
 * Avoids splitting contractions (`don't` -> never produces `don`) and strips
 * possessive `'s` cleanly before light plural/gerund normalization.
 */
export function extractRoleContentStems(text: string): string[] {
  const flat = text.replace(/\s+/g, ' ').trim().toLowerCase();
  if (!flat) return [];

  const normalizedLore = flat
    .replace(/[\u2018\u2019]/g, "'")
    .replace(
      /\b(?:don't|doesn't|didn't|won't|wouldn't|can't|couldn't|shouldn't|isn't|aren't|wasn't|weren't|haven't|hasn't|hadn't|it's|that's|what's|who's|there's|here's|let's)\b/g,
      ' ',
    )
    .replace(/\bl\.?\s*l\.?\s*u\.?(?=\W|$)/g, ' lore_llu ')
    .replace(/\blabyrinth\s+life\s+university\b/g, ' lore_llu ')
    .replace(/\bhallball\b/g, ' lore_hallball ')
    .replace(/\b(?:old\s+)?mazonia(?:n)?\b/g, ' lore_mazonia ')
    .replace(/\bmazeton\b/g, ' lore_mazeton ')
    .replace(/\b(?:new\s+)?mazeland\b/g, ' lore_mazeland ')
    .replace(/\bmazeman(?:\s+industries)?\b/g, ' lore_mazeman ')
    .replace(/\bbrawntown\b/g, ' lore_brawntown ')
    .replace(/\bleftward\s+province\b/g, ' lore_leftward_province ')
    .replace(/\bexit[-\s]+seekers(?:\s+society)?\b/g, ' lore_exit_seekers ')
    .replace(/\bjunior\s+maze\s+explorers\b/g, ' lore_junior_maze_explorers ')
    .replace(/\bgingerbread\s+hallways\b/g, ' lore_gingerbread_hallways ')
    .replace(/\bwhose\s+maze\s+is\s+this\s+anyway\b/g, ' lore_whose_maze_show ')
    .replace(/\bcritical\s+maze\s+theory\b/g, ' lore_critical_maze_theory ')
    .replace(/\bmaze\s+pope\b/g, ' lore_maze_pope ')
    .replace(/n\.a\.s\.t\.y\./g, 'nasty')
    .replace(/'s\b/g, '');

  const cleaned = normalizedLore.replace(/[^a-z0-9_\s-]/g, ' ').replace(/-/g, ' ');
  const tokens = cleaned
    .split(/\s+/)
    .map((t) => t.trim())
    .filter((t) => t.length >= 3 && !STOPWORDS.has(t));

  const stems = new Set<string>();
  for (const tok of tokens) {
    if (tok.startsWith('lore_')) {
      stems.add(tok);
      continue;
    }
    let s = tok;
    if (s.length > 5 && s.endsWith('ing')) s = s.slice(0, -3);
    else if (s.length > 5 && s.endsWith('ers')) s = s.slice(0, -3);
    else if (s.length > 4 && s.endsWith('es')) s = s.slice(0, -2);
    else if (s.length > 4 && s.endsWith('s') && !s.endsWith('ss') && !s.endsWith('us'))
      s = s.slice(0, -1);
    if (s.length >= 3 && !STOPWORDS.has(s)) {
      stems.add(s);
    }
  }
  return [...stems];
}

export interface RepeatedStemEntry {
  readonly stem: string;
  readonly count: number;
  readonly cardIds: readonly string[];
}

export interface LiveRepeatedStemsResult {
  readonly duplicateStems: readonly RepeatedStemEntry[];
  readonly cardIdsByStem: ReadonlyMap<string, readonly string[]>;
}

/**
 * Computes true content-stem repeats over the live 120 working card texts,
 * returning both the sorted repeated-stem list and the exact matching card IDs
 * per stem (zero substring collisions or stale pre-edit matches).
 */
export function computeLiveRepeatedStems(
  cards: readonly { readonly id: string; readonly activeText: string }[],
): LiveRepeatedStemsResult {
  const map = new Map<string, string[]>();
  for (const card of cards) {
    for (const stem of extractRoleContentStems(card.activeText)) {
      const bucket = map.get(stem);
      if (bucket) {
        bucket.push(card.id);
      } else {
        map.set(stem, [card.id]);
      }
    }
  }

  const dupes: RepeatedStemEntry[] = [];
  for (const [stem, ids] of map.entries()) {
    const allow = LORE_STEM_ALLOWANCE[stem] ?? 1;
    if (ids.length > allow) {
      dupes.push({ stem, count: ids.length, cardIds: ids });
    }
  }
  dupes.sort((a, b) => b.count - a.count || a.stem.localeCompare(b.stem));

  return {
    duplicateStems: dupes,
    cardIdsByStem: map,
  };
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
    ontology: {},
    worldLayer: {},
    register: {},
    comedicDevice: {},
    humanDomain: {},
  };
  const shares: Record<RoleDimensionKey, Record<string, number>> = {
    ontology: {},
    worldLayer: {},
    register: {},
    comedicDevice: {},
    humanDomain: {},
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
            counts[dim][key] = (counts[dim][key] ?? 0) + w / weightSum;
          }
          usedSoft = true;
        }
      }
      if (!usedSoft) {
        const raw = card[dim];
        const val = dim === 'ontology' ? normalizeOntologySlug(raw) : raw;
        if (!val) continue;
        counts[dim][val] = (counts[dim][val] ?? 0) + 1;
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

/**
 * Computes live overall deck health from the user's active 120 selections:
 *   `totalObjective100 = meanQuality100 - klPenaltyTotal - collisionPenaltyTotal`
 * where per-axis KL divergence is 0 inside each category's 95% credible band.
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
  const eps = 1e-4;

  for (const dim of ROLE_DIMENSIONS) {
    const shares = input.distributions.shares[dim] ?? {};
    const rawPrior = input.priors?.[dim];
    const prior: Record<string, number> = {};
    if (rawPrior) {
      for (const [k, val] of Object.entries(rawPrior)) {
        const norm = dim === 'ontology' ? (normalizeOntologySlug(k) ?? k) : k;
        prior[norm] = (prior[norm] ?? 0) + val;
      }
    }
    const bands = normalizeCredibleBandMap(dim, input.priorBands?.[dim]);
    const keys = new Set([...Object.keys(shares), ...Object.keys(prior), ...Object.keys(bands)]);

    let axisKl = 0;
    for (const cat of keys) {
      const p = shares[cat] ?? 0;
      const band = bands[cat];
      if (band) {
        if (p >= band.low95 && p <= band.high95) continue;
        const edge = p < band.low95 ? band.low95 : band.high95;
        if (p > 0) axisKl += p * Math.log((p + eps) / (edge + eps));
        else axisKl += edge * Math.log((edge + eps) / eps) * 0.05;
      } else {
        const q = prior[cat];
        if (q !== undefined && q > 0 && p > 0) {
          axisKl += p * Math.log((p + eps) / (q + eps));
        }
      }
    }
    const clampedAxisKl = Math.max(0, Math.round(axisKl * 10000) / 10000);
    klByAxis[dim] = clampedAxisKl;
    klSum += clampedAxisKl;
  }

  let excessStemOccurrences = 0;
  for (const entry of input.repeatedStems) {
    const allow = LORE_STEM_ALLOWANCE[entry.stem] ?? 1;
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
