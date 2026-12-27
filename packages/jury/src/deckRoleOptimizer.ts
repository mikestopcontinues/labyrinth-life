import type { PowerName } from '@labyrinth-life/engine';

export const ELASTIC_ATTRIBUTE_SPECTRUM: Readonly<Record<PowerName, string>> = {
  brawn: 'physical strength, labor, athletic force, or bodily imposingness',
  charm: 'magnetism, social grace, persuasion, or likability',
  command: 'authority, leadership, bossiness, or institutional power',
  creativity: 'imagination, artistry, invention, or self-expression',
  curiosity:
    'inquisitiveness, investigation, secret hobbies, or personal/identity/sexual experimentation',
  deviance: 'nonconformity, eccentricity, subculture, mischief, or living outside social norms',
  faith: 'spiritual belief, devotion, superstition, blind trust, or religious zealotry',
  greed: 'acquisitiveness, financial ambition, hoarding, or commercial hustle',
  gusto: 'zest, showmanship, enthusiasm, swagger, or appetite for life',
  'know-how': 'practical craft, technical skill, streetwise competence, or trade mastery',
  logic: 'deduction, formal rigor, calculation, or literal-minded order',
  luck: 'fortune, serendipity, gambling, fluke survival, or coincidence',
  lust: 'passion, romantic desire, seduction, infatuation, or innocent puppy-love/crush',
  philosophy: 'existential inquiry, ethics, worldview, or grand theory of life',
  stealth: 'secrecy, sneaking, discretion, double lives, or quietness',
  wit: 'verbal cleverness, irony, humor, or sharp repartee',
};

export const ROLE_ONTOLOGIES = [
  'human_vocational_aspirational',
  'human_relational_persona',
  'mythic_creature_or_oddity',
] as const;
export type RoleOntology = (typeof ROLE_ONTOLOGIES)[number];

export function normalizeRoleOntology(
  raw: string | undefined,
  inhabitableAgency10 = 8.8,
): RoleOntology {
  if (raw === 'human_vocational_aspirational' || raw === 'human_relational_persona') {
    return raw;
  }
  if (
    raw === 'mythic_creature_or_oddity' ||
    raw === 'sentient_mythic_or_anthropomorphic_agent' ||
    raw === 'low_agency_creature' ||
    raw === 'inanimate_object_or_abstract' ||
    raw === 'nonhuman_creature_entity'
  ) {
    return 'mythic_creature_or_oddity';
  }
  return inhabitableAgency10 <= 5.8 ? 'mythic_creature_or_oddity' : 'human_vocational_aspirational';
}

export const ROLE_WORLD_LAYERS = [
  'diegetic_labyrinth_lore',
  'life_navigation_metaphor',
  'universal_human_mosaic',
] as const;
export type RoleWorldLayer = (typeof ROLE_WORLD_LAYERS)[number];

export const ROLE_REGISTERS = [
  'highbrow_intellectual_wit',
  'wry_institutional_civic_satire',
  'aspirational_human_warmth',
  'sly_and_mischievous',
  'transgressive_adult_boundary',
  'absurdist_mythic_play',
  'deadpan_meta_restraint',
] as const;
export type RoleComedicRegister = (typeof ROLE_REGISTERS)[number];

export const ROLE_HUMAN_DOMAINS = [
  'academia_letters',
  'civic_politics_law',
  'commerce_hustle',
  'skilled_trades_labor',
  'arts_media_performance',
  'faith_seekers',
  'science_medicine_tech',
  'kinship_everyday',
  'athletics_exploration',
  'espionage_margins',
  'romance_subculture',
  'surreal_mythic_exception',
] as const;
export type RoleHumanDomain = (typeof ROLE_HUMAN_DOMAINS)[number];

export const ROLE_COMEDIC_DEVICES = [
  'lexical_blend_idiom_twist',
  'self_detonating_oxymoron',
  'diegetic_institution_satire',
  'deflating_qualifier',
  'named_character_pathos',
  'high_low_vocational_collision',
  'deadpan_relational_restraint',
] as const;
export type RoleComedicDevice = (typeof ROLE_COMEDIC_DEVICES)[number];

export const ROLE_SYNTACTIC_FRAMES = [
  'compact_archetype_np',
  'genitive_of_title',
  'prepositional_trait_portrait',
  'possessive_genitive_title',
  'parenthetical_or_appositive_twist',
  'named_character_vignette',
  'participial_or_relative_clause',
] as const;
export type RoleSyntacticFrame = (typeof ROLE_SYNTACTIC_FRAMES)[number];

const FORMULAIC_PUN_PLACE_SUFFIX_RX =
  /\bof\s+(?:(?:the\s+)?[a-z0-9'-]+(?:\s+[a-z0-9'-]+){0,2}\s+(?:row|ward|parish|alley|bend|abbey|priory|wick|lane|street|court|arch|terrace|college|borough|close|nave|mews|quay|wharf|viaduct|commons|cul-de-sac|reach|hollow|crossing|junction|square|quad)|(?:the\s+)?[a-z0-9'-]{3,}(?:wick|minster|thorpe|dale|burgh|shire|ford|bridge|haven|hollow|brook))\b/i;

const FORMULAIC_PUN_PLACE_POSSESSIVE_RX =
  /^(?:(?:the\s+)?[a-z0-9-]+(?:[-\s]+)(?:street|lane|ward|borough|alley|court|row|wick|cul-de-sac|gazette|lodge|bend|viaduct|close|quay|mews)'s|[a-z]{4,}(?:wick|ton|ville|burgh|ford)'s)\b/i;

const HOUSEHOLD_ICON_VIGNETTE_LEADS_RX =
  /^(?:sisyphus|robin\s+hood|conan|drake|theseus|minotaur|icarus|midas|king\s+midas|pandora|prometheus|atlas|medusa|cerberus|ariadne|charon|orpheus|sherlock|frankenstein|dracula|godzilla|bigfoot|santa|tooth\s+fairy|grim\s+reaper|darth|yoda|gandalf|homer|bart|barbie|ken|elvis|einstein|darwin|freud|pavlov|schrodinger|schrödinger|machiavelli|nostradamus|casanova|rasputin|genghis|dalai|cleopatra|napoleon|caesar|joan\s+of\s+arc|blackbeard|pinocchio|cinderella|rapunzel|dad|mom)\b/i;

const ACADEMIC_SAT_JARGON_RX =
  /\b(?:peripatetic|epistemolog\w*|ontolog\w*|hermeneut\w*|teleolog\w*|solipsis\w*|eschatolog\w*|hagiograph\w*|casuist\w*|sublapsarian|latitudinarian|antinomian|millenarian|plenipotentiary|amanuensis|flaneur|flâneur|usufruct\w*|prolegomen\w*|weltanschauung)\b/i;

export function isFormulaicPunPlaceCliche(flatName: string): boolean {
  const norm = flatName
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, ' ')
    .trim();
  return FORMULAIC_PUN_PLACE_SUFFIX_RX.test(norm) || FORMULAIC_PUN_PLACE_POSSESSIVE_RX.test(norm);
}

export function isFakeFirstNameVignette(flatName: string, isCanonicalOriginal = false): boolean {
  if (isCanonicalOriginal) return false;
  const norm = flatName
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();
  return (
    /^[a-z\u00e0-\u00ff]{2,14},\s+/i.test(norm) && !HOUSEHOLD_ICON_VIGNETTE_LEADS_RX.test(norm)
  );
}

const COMMON_DETERMINER_OR_OFFICE_LEAD_RX =
  /^(?:a|an|the|your|our|one|just|some|someone|any|every|that|this|no|sole|first|last|old|new|patron|matron|saint|st\.|mother|father|sister|brother|heir|holder|keeper|master|minister|dean|abbot|abbess|prior|prioress|vicar|bishop|pope|chair|chief|head|senior|junior|deputy|vice|acting|founder|mayor|senator|captain|judge|clerk|bursar|assessor|auditor|notary|curator|archivist|librarian|professor|adjunct|fellow|doctor|coach|scout|guide|chef|baker|barber|tailor|carpenter|plumber|mechanic|engineer|architect|surveyor|cartographer|naturalist|oracle|prophet|poet|editor|critic|correspondent|host|emcee|star|king|queen|prince|princess|duke|duchess|lord|lady|knight|jester|spy|agent|stowaway|hermit|pilgrim|tourist|neighbor|stranger|widow|widower|bride|groom|fiance|fiancé|fiancée|ghost|vampire|robot|night|day|shop|court|guild|hall|club|house|maître|maitre)\b/i;

export function isBareProperNamePun(flatName: string, isCanonicalOriginal = false): boolean {
  if (isCanonicalOriginal) return false;
  const norm = flatName
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/^["'“”‘’]+/, '')
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();
  if (norm.includes(',') || norm.includes("'s")) return false;
  if (COMMON_DETERMINER_OR_OFFICE_LEAD_RX.test(norm)) return false;
  if (HOUSEHOLD_ICON_VIGNETTE_LEADS_RX.test(norm)) return false;
  return true;
}

/**
 * Deterministic 7-frame grammatical construction classifier for character role titles.
 * Separates compressed habitable character badges (`compact_archetype_np`, `genitive_of_title`,
 * `possessive_genitive_title`, `parenthetical_or_appositive_twist`) from explanatory mini-story
 * clauses (`participial_or_relative_clause`) that pointwise LLM rubrics systematically over-score.
 */
export function classifyRoleSyntacticFrame(rawFlatName: string): RoleSyntacticFrame {
  const s = rawFlatName
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();

  // 1. Named first-name character vignette ("manny, the sweet-talking barfly", "drake, and his...")
  if (
    /^(?:(?:aunt|uncle|cousin|brother|sister|father|mother|mom|dad|st\.|saint|dr\.|doctor|sir|lady|lord|king|queen)\s+)?[a-z]+\s*,\s+/.test(
      s,
    ) &&
    !/^(?:secretly|frankly|honestly|technically|officially|privately|quietly|formerly|lately|mostly|partly|half|twice|once)\s*,/.test(
      s,
    )
  ) {
    return 'named_character_vignette';
  }

  // 2. Parenthetical or comma-appositive twist ("the mayor (by default)", "the goalpost mover, night shift")
  if (
    /\([^)]+\)/.test(s) ||
    /^(?:secretly|frankly|honestly|technically|officially|privately|quietly|formerly)\s*,/.test(
      s,
    ) ||
    /,\s+(?!who\b|whose\b|which\b|that\b)[a-z]+/.test(s)
  ) {
    if (
      /,\s+[a-z]+ing\s+/.test(s) ||
      /,\s+(?:adored|saved|hired|fired|banished|promoted|caught|trapped|blessed|cursed)\s+(?:by|in|at|on|for|with)\b/.test(
        s,
      )
    ) {
      return 'participial_or_relative_clause';
    }
    return 'parenthetical_or_appositive_twist';
  }

  // 3. Relative clause, post-nominal participial explanation, or bare verb-led biography
  if (
    /\b(?:who|whose|that|which)\s+[a-z]+/.test(s) ||
    /^(?:kept|loved|monetized|monetizing|forgot|learned|turned|built|sold|bought|stole|lost|found|lived|died|walked|ran|talked|prayed)\b/.test(
      s,
    ) ||
    /\b(?:a|an|the|one)\s+(?:[a-z0-9'-]+\s+){1,2}(?:[a-z]{4,}ing|saved|stuck|caught|trapped|promoted|demoted|hired|banished|retired|addicted|convinced|obsessed|armed|dressed|blessed|cursed|haunted|sworn|born|paid|hiding|living|working|waiting|looking|shopping|smuggling|pricing|checking|conducting|awaiting|running|selling|buying|stealing|reading|writing|counting|praying|preaching|teaching|auditing|billing)\s+(?:to|for|in|on|at|by|with|from|into|out|up|down|over|under|the|a|an|his|her|their|its|every|all|doubts|sermons|handles)\b/.test(
      s,
    )
  ) {
    return 'participial_or_relative_clause';
  }

  // 4. Possessive genitive title ("the orgy's notary public", "a ventriloquist's speechwriter")
  if (/[a-z0-9]'s\s+[a-z]/.test(s) && !/\bof\s+/.test(s)) {
    return 'possessive_genitive_title';
  }

  // 5. Genitive "X of Y" title ("holder of the missionary position", "the dowager duchess of scratch-offs")
  if (/\bof\s+/.test(s)) {
    return 'genitive_of_title';
  }

  // 6. Prepositional trait portrait ("a soulmate with an hourly rate", "a librarian with a sleeper hold")
  if (
    /\b(?:with|in|on|at|by|for|from|under|without|behind|between|beyond|after|before|against)\s+(?:a|an|the|his|her|their|two|three|no|something|nothing|better|worse|[a-z]+)\b/.test(
      s,
    )
  ) {
    return 'prepositional_trait_portrait';
  }

  // 7. Compact archetype noun phrase / cultural-phonetic mashup ("a first-class stowaway", "minotaur jackson")
  return 'compact_archetype_np';
}

export function isAcademicSatJargon(flatName: string, isCanonicalOriginal = false): boolean {
  if (isCanonicalOriginal) return false;
  return ACADEMIC_SAT_JARGON_RX.test(flatName.toLowerCase());
}

export interface RoleLinguisticFeatures {
  readonly syntacticFrame: RoleSyntacticFrame;
  readonly wordCount: number;
  readonly charCount: number;
  readonly isPunPlaceCliche: boolean;
  readonly isBareVerbFragment: boolean;
  readonly isFakeFirstNameVignette: boolean;
  readonly isBareProperNamePun: boolean;
  readonly isAcademicSatJargon: boolean;
  readonly hasAlliterationOrAssonance: boolean;
}

export function extractRoleLinguisticFeatures(
  rawFlatName: string,
  isCanonicalOriginal = false,
): RoleLinguisticFeatures {
  const s = rawFlatName
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();
  const words = s.split(' ').filter(Boolean);
  const contentWords = words
    .map((w) => w.replace(/[^a-z]/g, ''))
    .filter((w) => w.length >= 3 && !STOPWORDS.has(w));
  const initials = contentWords.map((w) =>
    w.startsWith('kn') ? 'n' : w.startsWith('ph') ? 'f' : w[0]!,
  );
  const initCounts = new Map<string, number>();
  for (const ch of initials) initCounts.set(ch, (initCounts.get(ch) ?? 0) + 1);
  let hasAllit = [...initCounts.values()].some((c) => c >= 2);
  // Also detect internal rhyme ("soulmate ... hourly rate", "swiping swami")
  if (!hasAllit && contentWords.length >= 2) {
    for (let i = 0; i < contentWords.length; i++) {
      for (let j = i + 1; j < contentWords.length; j++) {
        const a = contentWords[i]!;
        const b = contentWords[j]!;
        if (a !== b && a.length >= 4 && b.length >= 4 && a.slice(-3) === b.slice(-3)) {
          hasAllit = true;
        }
      }
    }
  }
  return {
    syntacticFrame: classifyRoleSyntacticFrame(s),
    wordCount: words.length,
    charCount: s.length,
    isPunPlaceCliche: isFormulaicPunPlaceCliche(s),
    isBareVerbFragment:
      /^(?:kept|loved|monetized|monetizing|forgot|learned|turned|built|sold|bought|stole)\b/.test(
        s,
      ),
    isFakeFirstNameVignette: isFakeFirstNameVignette(s, isCanonicalOriginal),
    isBareProperNamePun: isBareProperNamePun(s, isCanonicalOriginal),
    isAcademicSatJargon: isAcademicSatJargon(s, isCanonicalOriginal),
    hasAlliterationOrAssonance: hasAllit,
  };
}

export interface RoleSoftDimensionShares {
  readonly ontology?: Partial<Readonly<Record<RoleOntology, number>>>;
  readonly worldLayer?: Partial<Readonly<Record<RoleWorldLayer, number>>>;
  readonly register?: Partial<Readonly<Record<RoleComedicRegister, number>>>;
  readonly humanDomain?: Partial<Readonly<Record<RoleHumanDomain, number>>>;
  readonly comedicDevice?: Partial<Readonly<Record<RoleComedicDevice, number>>>;
}

export interface GatedThematicAxisResolution<T extends string> {
  readonly primary: T;
  readonly secondary: T | null;
  readonly shares: Partial<Record<T, number>>;
}

/**
 * Selective Gated `70 / 30` (`(1 - alpha) / alpha`) resolver for the 3 high-agreement Thematic Axes
 * (`Who You Play`, `World & Setting`, `Walk of Life`):
 * - Selects plurality `primary` across the critic panel.
 * - Preserves pure single-category roles at `100 / 0` (`secondary: null`) unless `>= minSecondaryCritics`
 *   (default `3` of `4`) independently assign a valid distinct non-null secondary tag.
 * - When the consensus gate passes, selects the top off-primary category `secondary` and assigns
 *   `(1 - alpha)` (`0.7`) to `primary` and `alpha` (`0.3`) to `secondary`, solving Grammatical Head-Noun Dominance.
 */
export function resolveSelectiveGated7030ThematicAxis<T extends string>(
  votes: ReadonlyArray<{
    readonly primary: T;
    readonly secondary?: string | null;
  }>,
  allowed: readonly T[],
  opts?: {
    readonly alpha?: number;
    readonly minSecondaryCritics?: number;
  },
): GatedThematicAxisResolution<T> {
  const alpha = opts?.alpha ?? 0.3;
  const minSec = opts?.minSecondaryCritics ?? 3;
  const allowedSet = new Set<string>(allowed);

  const primCounts = new Map<T, number>();
  for (const vote of votes) {
    primCounts.set(vote.primary, (primCounts.get(vote.primary) ?? 0) + 1);
  }
  let primary = votes[0]?.primary ?? allowed[0]!;
  let bestPrimCnt = -1;
  for (const [k, c] of primCounts.entries()) {
    if (c > bestPrimCnt) {
      bestPrimCnt = c;
      primary = k;
    }
  }

  let validSecVotes = 0;
  const offPrimaryMass = new Map<T, number>();
  for (const vote of votes) {
    const rawSec = vote.secondary;
    const hasValidSec =
      typeof rawSec === 'string' &&
      rawSec !== 'none' &&
      rawSec !== vote.primary &&
      allowedSet.has(rawSec);
    if (hasValidSec) {
      validSecVotes++;
    }
    if (vote.primary !== primary) {
      offPrimaryMass.set(
        vote.primary,
        (offPrimaryMass.get(vote.primary) ?? 0) + (hasValidSec ? 1 - alpha : 1),
      );
    }
    if (hasValidSec && rawSec !== primary) {
      const secTyped = allowed.find((item) => item === rawSec)!;
      offPrimaryMass.set(secTyped, (offPrimaryMass.get(secTyped) ?? 0) + alpha);
    }
  }

  const singleShares: Partial<Record<T, number>> = {};
  singleShares[primary] = 1;
  if (validSecVotes < minSec || offPrimaryMass.size === 0) {
    return { primary, secondary: null, shares: singleShares };
  }

  let secondary: T | null = null;
  let bestSecMass = -1;
  for (const [k, mass] of offPrimaryMass.entries()) {
    if (mass > bestSecMass) {
      bestSecMass = mass;
      secondary = k;
    }
  }
  if (!secondary) {
    return { primary, secondary: null, shares: singleShares };
  }
  const dualShares: Partial<Record<T, number>> = {};
  dualShares[primary] = Math.round((1 - alpha) * 10_000) / 10_000;
  dualShares[secondary] = Math.round(alpha * 10_000) / 10_000;
  return { primary, secondary, shares: dualShares };
}

export interface RoleCandidateDescriptor {
  readonly candidateId: string;
  readonly cardId: string;
  readonly isOriginal: boolean;
  readonly authorModel: string;
  readonly flatName: string;
  readonly printName: string;
  readonly minClearanceMm: number;
  readonly ontology: RoleOntology;
  readonly ontologySecondary?: RoleOntology | null;
  readonly worldLayer: RoleWorldLayer;
  readonly worldLayerSecondary?: RoleWorldLayer | null;
  readonly register: RoleComedicRegister;
  readonly humanDomain: RoleHumanDomain;
  readonly humanDomainSecondary?: RoleHumanDomain | null;
  readonly comedicDevice: RoleComedicDevice;
  /**
   * Optional 4-rater fractional vote shares (`p_{i,k} in [0, 1]`, summing to 1 per axis)
   * eliminating winner-take-all discretization jitter on hybrid character archetypes.
   */
  readonly softShares?: RoleSoftDimensionShares;
  /**
   * 0..100 intrinsic Labyrinth Life quality (highbrow wit, phrasing snap, dual-power synthesis, and lore resonance).
   */
  readonly labyrinthVoice100: number;
  /**
   * 1..10 measure of intentional character agency (8–10 = sentient person or mythic/robotic character; 3.5–5.8 = low-agency animal; 1–3 = inanimate object/prop).
   */
  readonly inhabitableAgency10: number;
  /**
   * Normalized content stems used for DPP / lexical collision repulsion across the 120-card set.
   */
  readonly contentStems: readonly string[];
}

export interface DeckSlotPool {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly lockedKeeper: boolean;
  readonly candidates: readonly RoleCandidateDescriptor[];
}

export interface DeckTargetPriors {
  readonly ontology: Readonly<Record<RoleOntology, number>>;
  readonly worldLayer: Readonly<Record<RoleWorldLayer, number>>;
  readonly register: Readonly<Record<RoleComedicRegister, number>>;
  readonly humanDomain: Readonly<Record<RoleHumanDomain, number>>;
  readonly comedicDevice: Readonly<Record<RoleComedicDevice, number>>;
  readonly syntacticFrame?: Readonly<Record<RoleSyntacticFrame, number>>;
}

export interface DeckObjectiveWeights {
  readonly klOntologyWeight: number;
  readonly klWorldLayerWeight: number;
  readonly klRegisterWeight: number;
  readonly klHumanDomainWeight: number;
  readonly klComedicDeviceWeight: number;
  readonly klSyntacticFrameWeight?: number;
  readonly punPlaceClicheMaxAllowance?: number;
  readonly stemCollisionPenalty: number;
  readonly canonicalProperNounCollisionPenalty: number;
  readonly lowAgencyPenalty: number;
}

export interface CategoryCredibleBand {
  readonly target: number;
  readonly low95: number;
  readonly high95: number;
  readonly cards120Target: number;
  readonly cards120Band: readonly [number, number];
}

export interface DeckPriorCredibleBands {
  readonly ontology: Readonly<Record<RoleOntology, CategoryCredibleBand>>;
  readonly worldLayer: Readonly<Record<RoleWorldLayer, CategoryCredibleBand>>;
  readonly register: Readonly<Record<RoleComedicRegister, CategoryCredibleBand>>;
  readonly humanDomain: Readonly<Record<RoleHumanDomain, CategoryCredibleBand>>;
  readonly comedicDevice: Readonly<Record<RoleComedicDevice, CategoryCredibleBand>>;
  readonly syntacticFrame?: Readonly<Record<RoleSyntacticFrame, CategoryCredibleBand>>;
}

/**
 * Empirically calibrated posterior target shares derived from our Common-Random-Numbers (CRN)
 * 24-card single-game table-spread conjoint across 6 verified BGG cohorts (N=23,531 users,
 * 4-player table-seat coalition weights) x 4 independent model families (744 HumanLM utterances ->
 * gemini-decision-2 rubric PMFs, 31 spreads including dedicated Sly & mischievous sweep) re-anchored
 * under Selective Gated 70 / 30 dual-tagging (>= 3 of 4 critics) on the 3 Thematic Axes
 * (`ontology`, `worldLayer`, `humanDomain`) and 4-critic single-vote softShares on the 2 Craft Axes
 * (`register`, `comedicDevice`).
 */
export const CANONICAL_DECK_PRIORS: DeckTargetPriors = {
  ontology: {
    human_vocational_aspirational: 0.65,
    human_relational_persona: 0.279,
    mythic_creature_or_oddity: 0.071,
  },
  worldLayer: {
    universal_human_mosaic: 0.659,
    diegetic_labyrinth_lore: 0.223,
    life_navigation_metaphor: 0.118,
  },
  register: {
    highbrow_intellectual_wit: 0.221,
    aspirational_human_warmth: 0.181,
    wry_institutional_civic_satire: 0.144,
    sly_and_mischievous: 0.136,
    deadpan_meta_restraint: 0.131,
    transgressive_adult_boundary: 0.094,
    absurdist_mythic_play: 0.093,
  },
  humanDomain: {
    romance_subculture: 0.1,
    arts_media_performance: 0.099,
    academia_letters: 0.098,
    skilled_trades_labor: 0.09,
    kinship_everyday: 0.089,
    faith_seekers: 0.087,
    athletics_exploration: 0.084,
    civic_politics_law: 0.081,
    commerce_hustle: 0.079,
    espionage_margins: 0.073,
    surreal_mythic_exception: 0.068,
    science_medicine_tech: 0.052,
  },
  comedicDevice: {
    lexical_blend_idiom_twist: 0.234,
    high_low_vocational_collision: 0.225,
    diegetic_institution_satire: 0.15,
    self_detonating_oxymoron: 0.131,
    deflating_qualifier: 0.121,
    named_character_pathos: 0.08,
    deadpan_relational_restraint: 0.059,
  },
  syntacticFrame: {
    compact_archetype_np: 0.44,
    genitive_of_title: 0.21,
    prepositional_trait_portrait: 0.11,
    parenthetical_or_appositive_twist: 0.08,
    named_character_vignette: 0.07,
    possessive_genitive_title: 0.06,
    participial_or_relative_clause: 0.03,
  },
};

export const CANONICAL_DECK_PRIOR_BANDS: DeckPriorCredibleBands = {
  ontology: {
    human_vocational_aspirational: {
      target: 0.65,
      low95: 0.594,
      high95: 0.706,
      cards120Target: 78,
      cards120Band: [71, 85],
    },
    human_relational_persona: {
      target: 0.279,
      low95: 0.226,
      high95: 0.332,
      cards120Target: 33,
      cards120Band: [27, 40],
    },
    mythic_creature_or_oddity: {
      target: 0.071,
      low95: 0.041,
      high95: 0.101,
      cards120Target: 9,
      cards120Band: [5, 12],
    },
  },
  worldLayer: {
    universal_human_mosaic: {
      target: 0.659,
      low95: 0.603,
      high95: 0.715,
      cards120Target: 79,
      cards120Band: [72, 86],
    },
    diegetic_labyrinth_lore: {
      target: 0.223,
      low95: 0.174,
      high95: 0.272,
      cards120Target: 27,
      cards120Band: [21, 33],
    },
    life_navigation_metaphor: {
      target: 0.118,
      low95: 0.08,
      high95: 0.156,
      cards120Target: 14,
      cards120Band: [10, 19],
    },
  },
  register: {
    highbrow_intellectual_wit: {
      target: 0.221,
      low95: 0.17,
      high95: 0.272,
      cards120Target: 27,
      cards120Band: [20, 33],
    },
    aspirational_human_warmth: {
      target: 0.181,
      low95: 0.134,
      high95: 0.228,
      cards120Target: 22,
      cards120Band: [16, 27],
    },
    wry_institutional_civic_satire: {
      target: 0.144,
      low95: 0.103,
      high95: 0.185,
      cards120Target: 17,
      cards120Band: [12, 22],
    },
    sly_and_mischievous: {
      target: 0.136,
      low95: 0.095,
      high95: 0.177,
      cards120Target: 16,
      cards120Band: [11, 21],
    },
    deadpan_meta_restraint: {
      target: 0.131,
      low95: 0.091,
      high95: 0.171,
      cards120Target: 16,
      cards120Band: [11, 21],
    },
    transgressive_adult_boundary: {
      target: 0.094,
      low95: 0.06,
      high95: 0.128,
      cards120Target: 11,
      cards120Band: [7, 15],
    },
    absurdist_mythic_play: {
      target: 0.093,
      low95: 0.059,
      high95: 0.127,
      cards120Target: 11,
      cards120Band: [7, 15],
    },
  },
  humanDomain: {
    romance_subculture: {
      target: 0.1,
      low95: 0.065,
      high95: 0.135,
      cards120Target: 12,
      cards120Band: [8, 16],
    },
    arts_media_performance: {
      target: 0.099,
      low95: 0.064,
      high95: 0.134,
      cards120Target: 12,
      cards120Band: [8, 16],
    },
    academia_letters: {
      target: 0.098,
      low95: 0.063,
      high95: 0.133,
      cards120Target: 12,
      cards120Band: [8, 16],
    },
    skilled_trades_labor: {
      target: 0.09,
      low95: 0.056,
      high95: 0.124,
      cards120Target: 11,
      cards120Band: [7, 15],
    },
    kinship_everyday: {
      target: 0.089,
      low95: 0.056,
      high95: 0.122,
      cards120Target: 11,
      cards120Band: [7, 15],
    },
    faith_seekers: {
      target: 0.087,
      low95: 0.054,
      high95: 0.12,
      cards120Target: 10,
      cards120Band: [6, 14],
    },
    athletics_exploration: {
      target: 0.084,
      low95: 0.052,
      high95: 0.116,
      cards120Target: 10,
      cards120Band: [6, 14],
    },
    civic_politics_law: {
      target: 0.081,
      low95: 0.049,
      high95: 0.113,
      cards120Target: 10,
      cards120Band: [6, 14],
    },
    commerce_hustle: {
      target: 0.079,
      low95: 0.047,
      high95: 0.111,
      cards120Target: 9,
      cards120Band: [6, 13],
    },
    espionage_margins: {
      target: 0.073,
      low95: 0.043,
      high95: 0.103,
      cards120Target: 9,
      cards120Band: [5, 12],
    },
    surreal_mythic_exception: {
      target: 0.068,
      low95: 0.039,
      high95: 0.097,
      cards120Target: 8,
      cards120Band: [5, 12],
    },
    science_medicine_tech: {
      target: 0.052,
      low95: 0.026,
      high95: 0.078,
      cards120Target: 6,
      cards120Band: [3, 9],
    },
  },
  comedicDevice: {
    lexical_blend_idiom_twist: {
      target: 0.234,
      low95: 0.184,
      high95: 0.284,
      cards120Target: 28,
      cards120Band: [22, 34],
    },
    high_low_vocational_collision: {
      target: 0.225,
      low95: 0.176,
      high95: 0.274,
      cards120Target: 27,
      cards120Band: [21, 33],
    },
    diegetic_institution_satire: {
      target: 0.15,
      low95: 0.108,
      high95: 0.192,
      cards120Target: 18,
      cards120Band: [13, 23],
    },
    self_detonating_oxymoron: {
      target: 0.131,
      low95: 0.091,
      high95: 0.171,
      cards120Target: 16,
      cards120Band: [11, 21],
    },
    deflating_qualifier: {
      target: 0.121,
      low95: 0.081,
      high95: 0.161,
      cards120Target: 15,
      cards120Band: [10, 19],
    },
    named_character_pathos: {
      target: 0.08,
      low95: 0.047,
      high95: 0.113,
      cards120Target: 10,
      cards120Band: [6, 14],
    },
    deadpan_relational_restraint: {
      target: 0.059,
      low95: 0.031,
      high95: 0.087,
      cards120Target: 7,
      cards120Band: [4, 10],
    },
  },
  syntacticFrame: {
    compact_archetype_np: {
      target: 0.44,
      low95: 0.36,
      high95: 0.54,
      cards120Target: 53,
      cards120Band: [43, 65],
    },
    genitive_of_title: {
      target: 0.21,
      low95: 0.15,
      high95: 0.27,
      cards120Target: 25,
      cards120Band: [18, 32],
    },
    prepositional_trait_portrait: {
      target: 0.11,
      low95: 0.065,
      high95: 0.16,
      cards120Target: 13,
      cards120Band: [8, 19],
    },
    parenthetical_or_appositive_twist: {
      target: 0.08,
      low95: 0.04,
      high95: 0.125,
      cards120Target: 10,
      cards120Band: [5, 15],
    },
    named_character_vignette: {
      target: 0.07,
      low95: 0.035,
      high95: 0.115,
      cards120Target: 8,
      cards120Band: [4, 14],
    },
    possessive_genitive_title: {
      target: 0.06,
      low95: 0.025,
      high95: 0.105,
      cards120Target: 7,
      cards120Band: [3, 13],
    },
    participial_or_relative_clause: {
      target: 0.03,
      low95: 0.008,
      high95: 0.067,
      cards120Target: 4,
      cards120Band: [1, 8],
    },
  },
};

export const DEFAULT_DECK_OBJECTIVE_WEIGHTS: DeckObjectiveWeights = {
  klOntologyWeight: 18.0,
  klWorldLayerWeight: 6.5,
  klRegisterWeight: 7.5,
  klHumanDomainWeight: 6.0,
  klComedicDeviceWeight: 4.5,
  klSyntacticFrameWeight: 6.5,
  punPlaceClicheMaxAllowance: 3,
  stemCollisionPenalty: 0.11, // ~13.2 single-card points per exact noun/prop collision across the 120-card deck
  canonicalProperNounCollisionPenalty: 0.36, // ~43.2 single-card points for reusing an existing hapax Maze-World proper noun
  lowAgencyPenalty: 18.0,
};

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
  'who',
  'that',
  'whose',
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
  'for',
  'pro',
  'non',
  'self',
  'half',
]);

/**
 * Generic spatial or occupational nouns may appear more than once across 120 cards,
 * whereas every specific named Maze-World place/institution (`L.L.U.`, `Hallball`,
 * `Old Mazonia`, `Mazeton`, `Brawntown`, `Mazeman Industries`, etc.) is strictly hapax (`allowance = 1`).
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

export const CANONICAL_HAPAX_PROPER_NOUN_STEMS = new Set([
  'lore_llu',
  'lore_hallball',
  'lore_mazonia',
  'lore_mazeton',
  'lore_mazeland',
  'lore_mazeman',
  'lore_brawntown',
  'lore_leftward_province',
  'lore_exit_seekers',
  'lore_junior_maze_explorers',
  'lore_gingerbread_hallways',
  'lore_whose_maze_show',
  'lore_critical_maze_theory',
  'lore_maze_pope',
]);

const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const round2 = (x: number): number => Math.round(x * 100) / 100;

export function extractContentStems(flatName: string): string[] {
  const normalizedLore = flatName
    .toLowerCase()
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
    .replace(/n\.a\.s\.t\.y\./g, 'nasty');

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
    stems.add(s);
  }
  return [...stems];
}

export function isBoundaryPowerPair(powers: readonly [PowerName, PowerName]): boolean {
  return (
    powers[0] === 'deviance' ||
    powers[0] === 'lust' ||
    powers[1] === 'deviance' ||
    powers[1] === 'lust'
  );
}

const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));

/**
 * 3-Tier Ontology & Intentional-Agency adjustment (in z-score units):
 * - Tier 1 (Sentient Persons — human OR sentient mythic/folkloric/robotic/personified characters):
 *   0 ontology penalty; full parity with humans (only mild phrasing-passivity slope if agency < 6.5).
 * - Tier 2 (Low-Agency Creatures / ordinary animals):
 *   Secondary moderate bias on new candidates (-0.50 to -0.85 z), minimal (-0.10 z) on canonical animal keepers.
 * - Tier 3 (Inanimate Objects, Props & Unpersonified Abstractions):
 *   Primary heavy penalty (-1.55 to -2.05 z).
 */
export function computeOntologyAgencyGateZ(params: {
  readonly ontology: RoleOntology;
  readonly inhabitableAgency10: number;
  readonly isCanonicalOriginal?: boolean;
}): number {
  const { ontology, inhabitableAgency10, isCanonicalOriginal } = params;
  switch (ontology) {
    case 'human_vocational_aspirational':
    case 'human_relational_persona': {
      if (inhabitableAgency10 < 6.5) {
        const deficit = (6.5 - inhabitableAgency10) / 5.5;
        return -0.65 * deficit * (1 + deficit);
      }
      if (inhabitableAgency10 >= 7.5) {
        return 0.1 * ((inhabitableAgency10 - 7.5) / 2.5);
      }
      return 0;
    }
    case 'mythic_creature_or_oddity': {
      if (inhabitableAgency10 >= 6.8) {
        if (inhabitableAgency10 >= 7.5) {
          return 0.1 * ((inhabitableAgency10 - 7.5) / 2.5);
        }
        return 0;
      }
      if (inhabitableAgency10 >= 3.8) {
        if (isCanonicalOriginal) {
          return -0.1;
        }
        return -0.5 - 0.35 * clamp01((5.5 - inhabitableAgency10) / 3.0);
      }
      return -1.55 - 0.5 * clamp01((3.8 - inhabitableAgency10) / 2.8);
    }
    default: {
      const exhaustive: never = ontology;
      return exhaustive;
    }
  }
}

export function computeContextualCardUtility(
  cand: RoleCandidateDescriptor,
  _powers: readonly [PowerName, PowerName],
  weights: DeckObjectiveWeights = DEFAULT_DECK_OBJECTIVE_WEIGHTS,
): number {
  let u = cand.labyrinthVoice100;

  const agencyGateZ = computeOntologyAgencyGateZ({
    ontology: cand.ontology,
    inhabitableAgency10: cand.inhabitableAgency10,
    isCanonicalOriginal: cand.isOriginal,
  });
  u += (weights.lowAgencyPenalty / 1.35) * agencyGateZ;

  return round4(u);
}

/**
 * Smooth C^1 Bregman KL divergence to a category's 95% credible tolerance band `[low95, high95]`:
 * - Zero penalty everywhere inside `[low95, high95]` (preventing overfitting to finite-deck sampling noise),
 * - Strictly convex, smooth push back toward the band whenever `pHat < low95` or `pHat > high95`.
 */
export function credibleBandKlDivergence<K extends string>(
  keys: readonly K[],
  counts: Readonly<Record<K, number>>,
  total: number,
  prior: Readonly<Record<K, number>>,
  bands?: Readonly<Record<K, { readonly low95: number; readonly high95: number }>>,
  eps = 0.005,
): number {
  if (total <= 0) return 0;
  let div = 0;
  for (const k of keys) {
    const pHat = (counts[k] ?? 0) / total;
    const pSmooth = (1 - eps) * pHat + eps * prior[k];
    const lo = Math.max(1e-6, bands ? bands[k].low95 : prior[k]);
    const hi = Math.max(lo, bands ? bands[k].high95 : prior[k]);
    const proj = Math.min(Math.max(pSmooth, lo), hi);
    if (pSmooth > 1e-9) {
      div += pSmooth * Math.log(pSmooth / proj) - pSmooth + proj;
    } else {
      div += proj;
    }
  }
  return div;
}

function accumulateSoftOrHard<K extends string>(
  target: Record<K, number>,
  keys: readonly K[],
  hardKey: K,
  softMap?: Partial<Readonly<Record<K, number>>>,
): void {
  if (!softMap) {
    target[hardKey] += 1;
    return;
  }
  let sum = 0;
  for (const k of keys) sum += softMap[k] ?? 0;
  if (sum <= 1e-6) {
    target[hardKey] += 1;
    return;
  }
  for (const k of keys) {
    const v = softMap[k];
    if (v && v > 0) target[k] += v / sum;
  }
}

function normalizeCounts<K extends string>(
  keys: readonly K[],
  counts: Readonly<Record<K, number>>,
  total: number,
): Record<K, number> {
  const out: Record<K, number> = { ...counts };
  for (const k of keys) {
    out[k] = round4(total > 0 ? (counts[k] ?? 0) / total : 0);
  }
  return out;
}

function rankDeficitsByKey<K extends string>(
  keys: readonly K[],
  emp: Readonly<Record<K, number>>,
  pri: Readonly<Record<K, number>>,
  filterFn?: (k: K) => boolean,
): K[] {
  const filtered = filterFn ? keys.filter(filterFn) : [...keys];
  return filtered.toSorted((a, b) => pri[b] - emp[b] - (pri[a] - emp[a]));
}

function shuffleIndices(indices: readonly number[], rng: () => number): number[] {
  const out = [...indices];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rng() * (i + 1));
    const tmp = out[i]!;
    out[i] = out[j]!;
    out[j] = tmp;
  }
  return out;
}

export interface DeckObjectiveBreakdown {
  readonly totalObjective100: number;
  readonly meanContextualUtility100: number;
  readonly klPenaltyTotal: number;
  readonly klByAxis: {
    readonly ontology: number;
    readonly worldLayer: number;
    readonly register: number;
    readonly humanDomain: number;
    readonly comedicDevice: number;
    readonly syntacticFrame: number;
  };
  readonly punPlaceClicheCount: number;
  readonly collisionPenaltyTotal: number;
  readonly duplicateStems: ReadonlyArray<{ readonly stem: string; readonly count: number }>;
  readonly empiricalDistributions: {
    readonly ontology: Readonly<Record<RoleOntology, number>>;
    readonly worldLayer: Readonly<Record<RoleWorldLayer, number>>;
    readonly register: Readonly<Record<RoleComedicRegister, number>>;
    readonly humanDomain: Readonly<Record<RoleHumanDomain, number>>;
    readonly comedicDevice: Readonly<Record<RoleComedicDevice, number>>;
    readonly syntacticFrame: Readonly<Record<RoleSyntacticFrame, number>>;
  };
}

export function evaluateFullDeckObjective(
  deck: ReadonlyArray<{
    readonly powers: readonly [PowerName, PowerName];
    readonly role: RoleCandidateDescriptor;
  }>,
  priors: DeckTargetPriors = CANONICAL_DECK_PRIORS,
  weights: DeckObjectiveWeights = DEFAULT_DECK_OBJECTIVE_WEIGHTS,
  priorBands: DeckPriorCredibleBands | null = priors === CANONICAL_DECK_PRIORS
    ? CANONICAL_DECK_PRIOR_BANDS
    : null,
): DeckObjectiveBreakdown {
  const n = deck.length;
  const ontCounts: Record<RoleOntology, number> = {
    human_vocational_aspirational: 0,
    human_relational_persona: 0,
    mythic_creature_or_oddity: 0,
  };
  const worldCounts: Record<RoleWorldLayer, number> = {
    diegetic_labyrinth_lore: 0,
    life_navigation_metaphor: 0,
    universal_human_mosaic: 0,
  };
  const regCounts: Record<RoleComedicRegister, number> = {
    highbrow_intellectual_wit: 0,
    wry_institutional_civic_satire: 0,
    aspirational_human_warmth: 0,
    sly_and_mischievous: 0,
    transgressive_adult_boundary: 0,
    absurdist_mythic_play: 0,
    deadpan_meta_restraint: 0,
  };
  const domCounts: Record<RoleHumanDomain, number> = {
    academia_letters: 0,
    civic_politics_law: 0,
    commerce_hustle: 0,
    skilled_trades_labor: 0,
    arts_media_performance: 0,
    faith_seekers: 0,
    science_medicine_tech: 0,
    kinship_everyday: 0,
    athletics_exploration: 0,
    espionage_margins: 0,
    romance_subculture: 0,
    surreal_mythic_exception: 0,
  };
  const devCounts: Record<RoleComedicDevice, number> = {
    lexical_blend_idiom_twist: 0,
    self_detonating_oxymoron: 0,
    diegetic_institution_satire: 0,
    deflating_qualifier: 0,
    named_character_pathos: 0,
    high_low_vocational_collision: 0,
    deadpan_relational_restraint: 0,
  };
  const synCounts: Record<RoleSyntacticFrame, number> = {
    compact_archetype_np: 0,
    genitive_of_title: 0,
    prepositional_trait_portrait: 0,
    possessive_genitive_title: 0,
    parenthetical_or_appositive_twist: 0,
    named_character_vignette: 0,
    participial_or_relative_clause: 0,
  };

  let utilSum = 0;
  let punPlaceClicheCount = 0;
  const stemCounts = new Map<string, number>();

  for (const slot of deck) {
    const r = slot.role;
    utilSum += computeContextualCardUtility(r, slot.powers, weights);
    accumulateSoftOrHard(ontCounts, ROLE_ONTOLOGIES, r.ontology, r.softShares?.ontology);
    accumulateSoftOrHard(worldCounts, ROLE_WORLD_LAYERS, r.worldLayer, r.softShares?.worldLayer);
    accumulateSoftOrHard(regCounts, ROLE_REGISTERS, r.register, r.softShares?.register);
    accumulateSoftOrHard(domCounts, ROLE_HUMAN_DOMAINS, r.humanDomain, r.softShares?.humanDomain);
    accumulateSoftOrHard(
      devCounts,
      ROLE_COMEDIC_DEVICES,
      r.comedicDevice,
      r.softShares?.comedicDevice,
    );
    synCounts[classifyRoleSyntacticFrame(r.flatName)] += 1;
    if (isFormulaicPunPlaceCliche(r.flatName)) {
      punPlaceClicheCount += 1;
    }
    for (const st of r.contentStems) {
      stemCounts.set(st, (stemCounts.get(st) ?? 0) + 1);
    }
  }

  const klOnt = credibleBandKlDivergence(
    ROLE_ONTOLOGIES,
    ontCounts,
    n,
    priors.ontology,
    priorBands?.ontology,
  );
  const klWorld = credibleBandKlDivergence(
    ROLE_WORLD_LAYERS,
    worldCounts,
    n,
    priors.worldLayer,
    priorBands?.worldLayer,
  );
  const klReg = credibleBandKlDivergence(
    ROLE_REGISTERS,
    regCounts,
    n,
    priors.register,
    priorBands?.register,
  );
  const klDom = credibleBandKlDivergence(
    ROLE_HUMAN_DOMAINS,
    domCounts,
    n,
    priors.humanDomain,
    priorBands?.humanDomain,
  );
  const klDev = credibleBandKlDivergence(
    ROLE_COMEDIC_DEVICES,
    devCounts,
    n,
    priors.comedicDevice,
    priorBands?.comedicDevice,
  );
  const synPrior = priors.syntacticFrame ?? CANONICAL_DECK_PRIORS.syntacticFrame!;
  const synBands =
    priorBands?.syntacticFrame ??
    (priorBands ? CANONICAL_DECK_PRIOR_BANDS.syntacticFrame : undefined);
  const klSyn = credibleBandKlDivergence(ROLE_SYNTACTIC_FRAMES, synCounts, n, synPrior, synBands);

  const klPenaltyTotal =
    weights.klOntologyWeight * klOnt +
    weights.klWorldLayerWeight * klWorld +
    weights.klRegisterWeight * klReg +
    weights.klHumanDomainWeight * klDom +
    weights.klComedicDeviceWeight * klDev +
    (weights.klSyntacticFrameWeight ?? 6.5) * klSyn;

  let collisionRaw = 0;
  let properNounCollisionRaw = 0;
  const dupes: Array<{ stem: string; count: number }> = [];
  for (const [stem, cnt] of stemCounts.entries()) {
    const allow = LORE_STEM_ALLOWANCE[stem] ?? 1;
    if (cnt > allow) {
      const over = cnt - allow;
      if (CANONICAL_HAPAX_PROPER_NOUN_STEMS.has(stem)) {
        properNounCollisionRaw += over * (over + 1) * 0.5;
      } else {
        collisionRaw += over * (over + 1) * 0.5;
      }
      dupes.push({ stem, count: cnt });
    }
  }
  const punAllow = Math.max(1, Math.round(((weights.punPlaceClicheMaxAllowance ?? 3) * n) / 120));
  if (punPlaceClicheCount > punAllow) {
    const overPun = punPlaceClicheCount - punAllow;
    collisionRaw += overPun * (overPun + 1) * 0.5;
  }
  const sortedDupes = dupes.toSorted((a, b) => b.count - a.count || a.stem.localeCompare(b.stem));
  const perCardScale = n > 0 ? 120 / n : 1;
  const collisionPenaltyTotal =
    perCardScale *
    (weights.stemCollisionPenalty * collisionRaw +
      weights.canonicalProperNounCollisionPenalty * properNounCollisionRaw);
  const meanUtil = n > 0 ? utilSum / n : 0;
  const totalObj = meanUtil - klPenaltyTotal - collisionPenaltyTotal;

  return {
    totalObjective100: round4(totalObj),
    meanContextualUtility100: round4(meanUtil),
    klPenaltyTotal: round4(klPenaltyTotal),
    klByAxis: {
      ontology: round4(klOnt),
      worldLayer: round4(klWorld),
      register: round4(klReg),
      humanDomain: round4(klDom),
      comedicDevice: round4(klDev),
      syntacticFrame: round4(klSyn),
    },
    punPlaceClicheCount,
    collisionPenaltyTotal: round4(collisionPenaltyTotal),
    duplicateStems: sortedDupes,
    empiricalDistributions: {
      ontology: normalizeCounts(ROLE_ONTOLOGIES, ontCounts, n),
      worldLayer: normalizeCounts(ROLE_WORLD_LAYERS, worldCounts, n),
      register: normalizeCounts(ROLE_REGISTERS, regCounts, n),
      humanDomain: normalizeCounts(ROLE_HUMAN_DOMAINS, domCounts, n),
      comedicDevice: normalizeCounts(ROLE_COMEDIC_DEVICES, devCounts, n),
      syntacticFrame: normalizeCounts(ROLE_SYNTACTIC_FRAMES, synCounts, n),
    },
  };
}

export interface SlotGradientBrief {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly boundaryAdultAllowed: boolean;
  readonly topDeficitWorldLayers: readonly RoleWorldLayer[];
  readonly topDeficitRegisters: readonly RoleComedicRegister[];
  readonly topDeficitHumanDomains: readonly RoleHumanDomain[];
  readonly topDeficitDevices: readonly RoleComedicDevice[];
  readonly saturatedOntologies: readonly RoleOntology[];
  readonly saturatedStemsToAvoid: readonly string[];
}

export function computeSlotGradientBrief(
  deck: ReadonlyArray<{
    readonly powers: readonly [PowerName, PowerName];
    readonly role: RoleCandidateDescriptor;
  }>,
  slotIndex: number,
  priors: DeckTargetPriors = CANONICAL_DECK_PRIORS,
): SlotGradientBrief {
  const target = deck[slotIndex]!;
  const rest = deck.filter((_, idx) => idx !== slotIndex);
  const evalRest = evaluateFullDeckObjective(rest, priors);
  const boundary = isBoundaryPowerPair(target.powers);

  const topWorld = rankDeficitsByKey(
    ROLE_WORLD_LAYERS,
    evalRest.empiricalDistributions.worldLayer,
    priors.worldLayer,
  );
  const topReg = rankDeficitsByKey(
    ROLE_REGISTERS,
    evalRest.empiricalDistributions.register,
    priors.register,
    (r) => (boundary ? true : r !== 'transgressive_adult_boundary'),
  );
  const topDom = rankDeficitsByKey(
    ROLE_HUMAN_DOMAINS,
    evalRest.empiricalDistributions.humanDomain,
    priors.humanDomain,
    (d) => d !== 'surreal_mythic_exception' && (boundary ? true : d !== 'romance_subculture'),
  );
  const topDev = rankDeficitsByKey(
    ROLE_COMEDIC_DEVICES,
    evalRest.empiricalDistributions.comedicDevice,
    priors.comedicDevice,
  );

  const satOnt = ROLE_ONTOLOGIES.filter(
    (k) => evalRest.empiricalDistributions.ontology[k] >= priors.ontology[k],
  );

  const stemSet = new Map<string, number>();
  for (const s of rest) {
    for (const st of s.role.contentStems) {
      stemSet.set(st, (stemSet.get(st) ?? 0) + 1);
    }
  }
  const saturatedStems = [...stemSet.entries()]
    .filter(([st, cnt]) => cnt >= (LORE_STEM_ALLOWANCE[st] ?? 1))
    .map(([st]) => st);

  return {
    cardId: target.role.cardId,
    powers: target.powers,
    boundaryAdultAllowed: boundary,
    topDeficitWorldLayers: topWorld.slice(0, 2),
    topDeficitRegisters: topReg.slice(0, 3),
    topDeficitHumanDomains: topDom.slice(0, 4),
    topDeficitDevices: topDev.slice(0, 3),
    saturatedOntologies: satOnt,
    saturatedStemsToAvoid: saturatedStems,
  };
}

export interface OptimizedSlotResult {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly selectedCandidateId: string;
  readonly rankedCandidates: ReadonlyArray<{
    readonly candidate: RoleCandidateDescriptor;
    readonly contextualUtility100: number;
    readonly marginalDeckGainPts: number;
  }>;
}

export interface CoordinateAscentDeckSolution {
  readonly initialBreakdown: DeckObjectiveBreakdown;
  readonly optimizedBreakdown: DeckObjectiveBreakdown;
  readonly objectiveLift100: number;
  readonly slotResults: Readonly<Record<string, OptimizedSlotResult>>;
}

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function optimizeDeckCoordinateAscent(
  pools: readonly DeckSlotPool[],
  priors: DeckTargetPriors = CANONICAL_DECK_PRIORS,
  weights: DeckObjectiveWeights = DEFAULT_DECK_OBJECTIVE_WEIGHTS,
  restarts = 6,
): CoordinateAscentDeckSolution {
  const initialAssignment = pools.map((p) => {
    const orig = p.candidates.find((c) => c.isOriginal) ?? p.candidates[0]!;
    return { powers: p.powers, role: orig };
  });
  const initialBreakdown = evaluateFullDeckObjective(initialAssignment, priors, weights);

  const mutableIndices = pools
    .map((p, idx) => (!p.lockedKeeper && p.candidates.length > 1 ? idx : -1))
    .filter((idx) => idx >= 0);

  let globalBestDeck = initialAssignment.map((x) => ({ ...x }));
  let globalBestScore = initialBreakdown.totalObjective100;

  for (let r = 0; r < restarts; r++) {
    const rng = mulberry32(0x9e3779b9 ^ (r * 7919 + 17));
    const curDeck =
      r === 0
        ? initialAssignment.map((x) => ({ ...x }))
        : pools.map((p) => {
            if (p.lockedKeeper || p.candidates.length <= 1) {
              return { powers: p.powers, role: p.candidates[0]! };
            }
            const pick = p.candidates[Math.floor(rng() * p.candidates.length)]!;
            return { powers: p.powers, role: pick };
          });

    let curScore = evaluateFullDeckObjective(curDeck, priors, weights).totalObjective100;

    const saSweeps = r === 0 ? 3 : 6;
    for (let sw = 0; sw < saSweeps; sw++) {
      const temp = 0.25 * Math.pow(0.35, sw);
      const order = shuffleIndices(mutableIndices, rng);
      for (const idx of order) {
        const pool = pools[idx]!;
        let bestCand = curDeck[idx]!.role;
        let bestCandObj = curScore;
        for (const cand of pool.candidates) {
          curDeck[idx] = { powers: pool.powers, role: cand };
          const obj = evaluateFullDeckObjective(curDeck, priors, weights).totalObjective100;
          const delta = obj - bestCandObj;
          if (delta > 1e-7 || (temp > 0.01 && Math.exp((delta * 120) / temp) > rng() * 1.6)) {
            bestCand = cand;
            bestCandObj = obj;
          }
        }
        curDeck[idx] = { powers: pool.powers, role: bestCand };
        curScore = bestCandObj;
      }
    }

    for (let iter = 0; iter < 16; iter++) {
      let improved = false;
      const order = shuffleIndices(mutableIndices, rng);
      for (const idx of order) {
        const pool = pools[idx]!;
        let bestCand = curDeck[idx]!.role;
        let bestObj = curScore;
        for (const cand of pool.candidates) {
          if (cand.candidateId === bestCand.candidateId) continue;
          curDeck[idx] = { powers: pool.powers, role: cand };
          const obj = evaluateFullDeckObjective(curDeck, priors, weights).totalObjective100;
          if (obj > bestObj + 1e-6) {
            bestObj = obj;
            bestCand = cand;
            improved = true;
          }
        }
        curDeck[idx] = { powers: pool.powers, role: bestCand };
        curScore = bestObj;
      }
      if (!improved) break;
    }

    if (curScore > globalBestScore) {
      globalBestScore = curScore;
      globalBestDeck = curDeck.map((x) => ({ ...x }));
    }
  }

  const optimizedBreakdown = evaluateFullDeckObjective(globalBestDeck, priors, weights);
  const n = pools.length;
  const slotResults: Record<string, OptimizedSlotResult> = {};

  for (let idx = 0; idx < pools.length; idx++) {
    const pool = pools[idx]!;
    if (pool.candidates.length <= 1 && pool.lockedKeeper) continue;
    const probeDeck = globalBestDeck.map((x) => ({ ...x }));
    const origCand = pool.candidates.find((c) => c.isOriginal) ?? pool.candidates[0]!;
    probeDeck[idx] = { powers: pool.powers, role: origCand };
    const origDeckObj = evaluateFullDeckObjective(probeDeck, priors, weights).totalObjective100;

    const evaluated = pool.candidates.map((cand) => {
      probeDeck[idx] = { powers: pool.powers, role: cand };
      const candDeckObj = evaluateFullDeckObjective(probeDeck, priors, weights).totalObjective100;
      return {
        candidate: cand,
        contextualUtility100: round2(computeContextualCardUtility(cand, pool.powers, weights)),
        marginalDeckGainPts: round2((candDeckObj - origDeckObj) * n),
      };
    });

    const nonOrig = evaluated
      .filter((e) => !e.candidate.isOriginal)
      .toSorted(
        (a, b) =>
          b.marginalDeckGainPts - a.marginalDeckGainPts ||
          b.contextualUtility100 - a.contextualUtility100,
      );
    const origEval = evaluated.find((e) => e.candidate.isOriginal);

    slotResults[pool.cardId] = {
      cardId: pool.cardId,
      powers: pool.powers,
      selectedCandidateId: globalBestDeck[idx]!.role.candidateId,
      rankedCandidates: origEval ? [origEval, ...nonOrig] : nonOrig,
    };
  }

  return {
    initialBreakdown,
    optimizedBreakdown,
    objectiveLift100: round4(
      optimizedBreakdown.totalObjective100 - initialBreakdown.totalObjective100,
    ),
    slotResults,
  };
}

export interface InducedKeeperGradientShift {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly flatName: string;
  readonly marginalDeckContributionBeforePts: number;
  readonly marginalDeckContributionAfterPts: number;
  readonly shiftPts: number;
  readonly reasonForShift: string;
}

export function computeInducedKeeperShifts(
  deckBefore: ReadonlyArray<{
    readonly powers: readonly [PowerName, PowerName];
    readonly role: RoleCandidateDescriptor;
  }>,
  deckAfter: ReadonlyArray<{
    readonly powers: readonly [PowerName, PowerName];
    readonly role: RoleCandidateDescriptor;
  }>,
  untouchedCardIds: ReadonlySet<string>,
  priors: DeckTargetPriors = CANONICAL_DECK_PRIORS,
  weights: DeckObjectiveWeights = DEFAULT_DECK_OBJECTIVE_WEIGHTS,
): InducedKeeperGradientShift[] {
  const n = deckBefore.length;
  const fullBefore = evaluateFullDeckObjective(deckBefore, priors, weights).totalObjective100;
  const fullAfter = evaluateFullDeckObjective(deckAfter, priors, weights).totalObjective100;

  const out: InducedKeeperGradientShift[] = [];
  for (let i = 0; i < n; i++) {
    const slotB = deckBefore[i]!;
    if (!untouchedCardIds.has(slotB.role.cardId)) continue;
    const slotA = deckAfter[i]!;

    const withoutBefore = evaluateFullDeckObjective(
      deckBefore.filter((_, idx) => idx !== i),
      priors,
      weights,
    ).totalObjective100;
    const withoutAfter = evaluateFullDeckObjective(
      deckAfter.filter((_, idx) => idx !== i),
      priors,
      weights,
    ).totalObjective100;

    const contribBefore = round2((fullBefore - withoutBefore) * n);
    const contribAfter = round2((fullAfter - withoutAfter) * n);
    const shift = round2(contribAfter - contribBefore);

    const stemsA = new Set(slotA.role.contentStems);
    const collidingPeers = deckAfter
      .filter(
        (x, idx) =>
          idx !== i &&
          x.role.contentStems.some((st) => stemsA.has(st) && (LORE_STEM_ALLOWANCE[st] ?? 1) === 1),
      )
      .map((x) => x.role.cardId);

    const reason =
      collidingPeers.length > 0
        ? `Shares content stem with ${collidingPeers.join(', ')}`
        : shift < -1.0
          ? `Niche (${slotA.role.register} / ${slotA.role.humanDomain}) became better supplied across updated peers`
          : shift > 1.0
            ? `Scarcity value of (${slotA.role.worldLayer} / ${slotA.role.humanDomain}) increased after Wave-1 rebalance`
            : `Stable marginal contribution (${slotA.role.worldLayer})`;

    out.push({
      cardId: slotA.role.cardId,
      powers: slotA.powers,
      flatName: slotA.role.flatName,
      marginalDeckContributionBeforePts: contribBefore,
      marginalDeckContributionAfterPts: contribAfter,
      shiftPts: shift,
      reasonForShift: reason,
    });
  }

  return out.toSorted(
    (a, b) => a.marginalDeckContributionAfterPts - b.marginalDeckContributionAfterPts,
  );
}
