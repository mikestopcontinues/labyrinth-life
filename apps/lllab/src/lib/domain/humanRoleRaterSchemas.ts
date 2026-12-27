import * as v from 'valibot';
import { humanCategory } from './roleHealth';

export const CALIBRATION_STRATA = [
  'shared_scale_anchor',
  'd_optimal_tone_world_frame',
  'high_disagreement_blind_spot',
  'contested_bottom15_contender',
] as const;
export type CalibrationStratum = (typeof CALIBRATION_STRATA)[number];

export const RATER_ONTOLOGIES = [
  'human_vocational_aspirational',
  'human_relational_persona',
  'mythic_creature_or_oddity',
] as const;

export const RATER_WORLD_LAYERS = [
  'universal_human_mosaic',
  'diegetic_labyrinth_lore',
  'life_navigation_metaphor',
] as const;

export const RATER_REGISTERS = [
  'highbrow_intellectual_wit',
  'wry_institutional_civic_satire',
  'transgressive_adult_boundary',
  'sly_and_mischievous',
  'deadpan_meta_restraint',
  'aspirational_human_warmth',
  'absurdist_mythic_play',
] as const;

export const RATER_SYNTACTIC_FRAMES = [
  'compact_archetype_np',
  'genitive_of_title',
  'named_character_vignette',
  'parenthetical_or_appositive_twist',
  'participial_or_relative_clause',
  'possessive_genitive_title',
  'prepositional_trait_portrait',
] as const;

export const RATING_SCALE_OPTIONS = [
  { value: 1, keycap: '1', label: 'Dislike', shortLabel: 'Dislike' },
  { value: 2, keycap: '2', label: 'Meh', shortLabel: 'Meh' },
  { value: 3, keycap: '3', label: 'Solid', shortLabel: 'Solid' },
  { value: 4, keycap: '4', label: 'Really like', shortLabel: 'Like' },
  { value: 5, keycap: '5', label: 'Love / classic', shortLabel: 'Love' },
] as const;

export const SYNTACTIC_FRAME_LABELS: Readonly<Record<string, string>> = {
  compact_archetype_np: 'Short title ("the maze pope")',
  genitive_of_title: '"… of …" title',
  named_character_vignette: 'Named character ("Minotaur Jackson")',
  parenthetical_or_appositive_twist: 'Comma / parenthetical twist',
  participial_or_relative_clause: 'Action / "who…" clause',
  possessive_genitive_title: 'Possessive title ("someone’s …")',
  prepositional_trait_portrait: 'Trait portrait ("with / in / on …")',
};

export function humanSyntacticFrame(slug: string): string {
  return SYNTACTIC_FRAME_LABELS[slug] ?? slug.replaceAll('_', ' ');
}

export function humanRaterCategory(slug: string): string {
  return SYNTACTIC_FRAME_LABELS[slug] ?? humanCategory(slug);
}

export const CalibrationPoolRoleSchema = v.object({
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  printName: v.string(),
  isCanonicalOriginal: v.boolean(),
  isWorkingBaselineActive: v.boolean(),
  stratum: v.picklist(CALIBRATION_STRATA),
  isSharedAnchor: v.boolean(),
  ontology: v.string(),
  worldLayer: v.string(),
  register: v.string(),
  humanDomain: v.string(),
  comedicDevice: v.string(),
  syntacticFrame: v.string(),
  wordCount: v.number(),
  isPunPlaceCliche: v.boolean(),
  modelComposite100: v.number(),
  plackettLuceLogWorth: v.optional(v.number(), 0),
  criticSpreadSd10: v.optional(v.number(), 0),
});
export type CalibrationPoolRole = v.InferOutput<typeof CalibrationPoolRoleSchema>;

export const CalibrationPoolDocumentSchema = v.object({
  poolId: v.string(),
  generatedAt: v.string(),
  defaultSessionSize: v.number(),
  sharedAnchorCount: v.number(),
  totalPoolSize: v.number(),
  roles: v.array(CalibrationPoolRoleSchema),
});
export type CalibrationPoolDocument = v.InferOutput<typeof CalibrationPoolDocumentSchema>;

export const HumanRoleRatingEntrySchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  raterSlug: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  flatName: v.string(),
  rating1To5: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(5)),
  responseMs: v.optional(v.pipe(v.number(), v.minValue(0))),
  ratedAt: v.string(),
});
export type HumanRoleRatingEntry = v.InferOutput<typeof HumanRoleRatingEntrySchema>;

export const HumanRoleRatingsStoreSchema = v.object({
  version: v.literal(1),
  updatedAt: v.string(),
  ratings: v.array(HumanRoleRatingEntrySchema),
});
export type HumanRoleRatingsStore = v.InferOutput<typeof HumanRoleRatingsStoreSchema>;

export const UpsertHumanRoleRatingInputSchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  flatName: v.string(),
  rating1To5: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(5)),
  responseMs: v.optional(v.pipe(v.number(), v.minValue(0))),
});
export type UpsertHumanRoleRatingInput = v.InferOutput<typeof UpsertHumanRoleRatingInputSchema>;

export const RemoveHumanRoleRatingInputSchema = v.object({
  raterName: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(80)),
  roleKey: v.pipe(v.string(), v.minLength(3)),
});
export type RemoveHumanRoleRatingInput = v.InferOutput<typeof RemoveHumanRoleRatingInputSchema>;

export function normalizeRaterSlug(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}
