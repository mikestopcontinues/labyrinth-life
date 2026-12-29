import * as v from 'valibot';
import { humanCategory } from './roleHealth';

const CALIBRATION_STRATA = [
  'shared_scale_anchor',
  'd_optimal_tone_world_frame',
  'high_disagreement_blind_spot',
  'contested_bottom15_contender',
] as const;

export const RATING_SCALE_OPTIONS = [
  { value: 1, keycap: '1', label: 'Dislike', shortLabel: 'Dislike' },
  { value: 2, keycap: '2', label: 'Meh', shortLabel: 'Meh' },
  { value: 3, keycap: '3', label: 'Solid', shortLabel: 'Solid' },
  { value: 4, keycap: '4', label: 'Really like', shortLabel: 'Like' },
  { value: 5, keycap: '5', label: 'Love / classic', shortLabel: 'Love' },
] as const;

const SYNTACTIC_FRAME_LABELS: Readonly<Record<string, string>> = {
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

const CalibrationPoolRoleSchema = v.object({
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

const RaterProfileSummarySchema = v.object({
  raterSlug: v.string(),
  raterName: v.string(),
  ratingsCount: v.number(),
  meanRating1To5: v.number(),
  sdRating1To5: v.number(),
  anchorOffsetVsGroup: v.number(),
  modelPairwiseAgreementPct: v.number(),
  favoriteTone: v.nullable(v.string()),
  lastRatedAt: v.string(),
});
export type RaterProfileSummary = v.InferOutput<typeof RaterProfileSummarySchema>;

const CategoryPpiShiftSchema = v.object({
  category: v.string(),
  humanSampleCount: v.number(),
  meanNormalizedHuman1To5: v.number(),
  meanModelImplied1To5: v.number(),
  ppiResidualHumanMinusModel: v.number(),
  halfWidth95: v.number(),
});
export type CategoryPpiShift = v.InferOutput<typeof CategoryPpiShiftSchema>;

const RoleDisagreementItemSchema = v.object({
  roleKey: v.string(),
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  humanMean1To5: v.number(),
  modelComposite100: v.number(),
  raterCount: v.number(),
});
export type RoleDisagreementItem = v.InferOutput<typeof RoleDisagreementItemSchema>;

const ConsensusMatrixItemSchema = v.object({
  roleKey: v.string(),
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  isCanonicalOriginal: v.boolean(),
  register: v.string(),
  raterScores: v.record(v.string(), v.number()),
  humanMean1To5: v.number(),
  blend6040Score1To5: v.number(),
  modelComposite100: v.number(),
});
export type ConsensusMatrixItem = v.InferOutput<typeof ConsensusMatrixItemSchema>;

const DeconfoundedCraftSummarySchema = v.object({
  canonicalCount: v.number(),
  syntheticCount: v.number(),
  authorRaterSlug: v.nullable(v.string()),
  coldReaderSlug: v.nullable(v.string()),
  authorCanonicalMean1To5: v.nullable(v.number()),
  authorSyntheticMean1To5: v.nullable(v.number()),
  coldReaderCanonicalMean1To5: v.nullable(v.number()),
  coldReaderSyntheticMean1To5: v.nullable(v.number()),
  coldReaderCraftGapStars: v.nullable(v.number()),
  creatorFamiliarityGapStars: v.nullable(v.number()),
  canonicalModelMean100: v.number(),
  syntheticModelMean100: v.number(),
  modelSelfPreferencePts: v.number(),
});

export const HumanPpiCalibrationSummarySchema = v.object({
  totalRatingsCount: v.number(),
  distinctRatersCount: v.number(),
  distinctRolesRatedCount: v.number(),
  sharedAnchorInterRaterCorrelation: v.nullable(v.number()),
  mutualOverlapCount: v.number(),
  mutualOverlapInterRaterCorrelation: v.nullable(v.number()),
  mutualOverlapWithinAiPairwisePct: v.nullable(v.number()),
  overallHumanModelPairwiseConcordancePct: v.nullable(v.number()),
  raters: v.array(RaterProfileSummarySchema),
  ppiByRegister: v.array(CategoryPpiShiftSchema),
  ppiByOntology: v.array(CategoryPpiShiftSchema),
  ppiByWorldLayer: v.array(CategoryPpiShiftSchema),
  ppiBySyntacticFrame: v.array(CategoryPpiShiftSchema),
  humanLovedSleepers: v.array(RoleDisagreementItemSchema),
  modelOverratedFalsePositives: v.array(RoleDisagreementItemSchema),
  deconfoundedCraftVsFamiliarity: v.nullable(DeconfoundedCraftSummarySchema),
  consensusClassics: v.array(ConsensusMatrixItemSchema),
  consensusAiBreakthroughs: v.array(ConsensusMatrixItemSchema),
  unanimousAiSlop: v.array(ConsensusMatrixItemSchema),
  coldReaderBlindSpots: v.array(ConsensusMatrixItemSchema),
  coldReaderSleepers: v.array(ConsensusMatrixItemSchema),
});
export type HumanPpiCalibrationSummary = v.InferOutput<typeof HumanPpiCalibrationSummarySchema>;

export function normalizeRaterSlug(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}
