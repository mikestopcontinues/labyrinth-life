import * as v from 'valibot';
import { CanonicalTileLoopsSchema } from './deckTiles';
import {
  CalibrationPoolDocumentSchema,
  HumanPpiCalibrationSummarySchema,
  HumanRoleRatingEntrySchema,
  HumanRoleRatingsStoreSchema,
} from './humanRoleRaterSchemas';
import { EvaluateCustomRoleJobSchema, GenerateRoleIdeasJobSchema } from './jobs';
import { MultiOptionPerfMapSchema } from './optionPerfSchemas';
import { CategoryCredibleBandSchema, RoleDeckHealthSchema } from './roleHealth';
import {
  BayesianRunSchema,
  DatasetEpochSchema,
  DynamicPageSpecSchema,
  JointConfigDetailSchema,
  JointRecordSchema,
  PriorityRequestSchema,
} from './schemas';
import { ReleaseConvergenceReportSchema } from './releaseConvergence';
import { SweepConfigSchema, SweepStatusSchema } from './sweepSchemas';

const ModelScoresSchema = v.object({
  grok: v.number(),
  fable: v.number(),
  astra: v.number(),
  carbon: v.number(),
  decision2: v.number(),
});

const PartialModelScoresSchema = v.object({
  grok: v.optional(v.number()),
  fable: v.optional(v.number()),
  astra: v.optional(v.number()),
  carbon: v.optional(v.number()),
  decision2: v.optional(v.number()),
});

const RoleNotesSchema = v.object({
  grok: v.optional(v.string()),
  fable: v.optional(v.string()),
  astra: v.optional(v.string()),
  carbon: v.optional(v.string()),
});

const SoftSharesSchema = v.object({
  ontology: v.optional(v.record(v.string(), v.number())),
  worldLayer: v.optional(v.record(v.string(), v.number())),
  register: v.optional(v.record(v.string(), v.number())),
  comedicDevice: v.optional(v.record(v.string(), v.number())),
  humanDomain: v.optional(v.record(v.string(), v.number())),
});

const RoleItemSchema = v.object({
  deckRank: v.number(),
  id: v.string(),
  blindCode: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  printName: v.string(),
  tier: v.string(),
  minClearanceMm: v.number(),
  wasInInitial18Clinic: v.boolean(),
  iterateVotesOutOf4: v.number(),
  iterateVoters: v.array(v.string()),
  deckComposite100: v.number(),
  meanRaw10: v.number(),
  meanPunch10: v.number(),
  meanAppeal10: v.number(),
  raw10: ModelScoresSchema,
  punch10: ModelScoresSchema,
  appeal10: ModelScoresSchema,
  notes: RoleNotesSchema,
  ontology: v.optional(v.string()),
  ontologySecondary: v.optional(v.nullable(v.string())),
  worldLayer: v.optional(v.string()),
  worldLayerSecondary: v.optional(v.nullable(v.string())),
  register: v.optional(v.string()),
  humanDomain: v.optional(v.string()),
  humanDomainSecondary: v.optional(v.nullable(v.string())),
  comedicDevice: v.optional(v.string()),
  softShares: v.optional(SoftSharesSchema),
  inhabitableAgency10: v.optional(v.number()),
  cahShock10: v.optional(v.number()),
});
export type RoleItem = v.InferOutput<typeof RoleItemSchema>;

const RoleDeckAuditSchema = v.object({
  studyId: v.optional(v.string()),
  generatedAt: v.optional(v.string()),
  ranked120: v.optional(v.array(RoleItemSchema)),
});

const WritersRoomOptionSchema = v.object({
  optionNumber: v.number(),
  isOriginal: v.boolean(),
  isCoordinateAscentOptimal: v.optional(v.boolean()),
  mechanism: v.optional(v.string()),
  authorModel: v.optional(v.string()),
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.optional(v.number()),
  ontology: v.optional(v.string()),
  ontologySecondary: v.optional(v.nullable(v.string())),
  worldLayer: v.optional(v.string()),
  worldLayerSecondary: v.optional(v.nullable(v.string())),
  register: v.optional(v.string()),
  humanDomain: v.optional(v.string()),
  humanDomainSecondary: v.optional(v.nullable(v.string())),
  comedicDevice: v.optional(v.string()),
  softShares: v.optional(SoftSharesSchema),
  inhabitableAgency10: v.optional(v.number()),
  cahShock10: v.optional(v.number()),
  tournamentWinRate: v.optional(v.number()),
  composite100: v.optional(v.number()),
  deltaVsOriginal100: v.optional(v.number()),
  marginalDeckGainPts: v.optional(v.number()),
  meanPunch10: v.optional(v.number()),
  meanAppeal10: v.optional(v.number()),
  raw10: v.optional(PartialModelScoresSchema),
  notes: v.optional(RoleNotesSchema),
  punchNote: v.optional(v.string()),
  isPriorSuggestion: v.optional(v.boolean()),
  isUserCustom: v.optional(v.boolean()),
  priorSource: v.optional(v.string()),
  priorSourceLabel: v.optional(v.string()),
  legacyComposite100: v.optional(v.number()),
  scoreShiftVsLegacyPts: v.optional(v.number()),
});
export type WritersRoomOption = v.InferOutput<typeof WritersRoomOptionSchema>;

const WritersRoomCardSchema = v.object({
  id: v.string(),
  deckRank: v.optional(v.number()),
  recommendedOptionNumber: v.optional(v.number()),
  bestNewComposite100: v.optional(v.number()),
  bestDeltaVsOriginal100: v.optional(v.number()),
  options: v.array(WritersRoomOptionSchema),
  priorOptions: v.optional(v.array(WritersRoomOptionSchema)),
});
export type WritersRoomCard = v.InferOutput<typeof WritersRoomCardSchema>;

const DeckHealthBreakdownSchema = v.object({
  totalObjective100: v.number(),
  meanContextualUtility100: v.number(),
  klPenaltyTotal: v.number(),
  klByAxis: v.record(v.string(), v.number()),
  collisionPenaltyTotal: v.number(),
  duplicateStems: v.optional(v.array(v.object({ stem: v.string(), count: v.number() }))),
  empiricalDistributions: v.optional(v.record(v.string(), v.record(v.string(), v.number()))),
});
export type DeckHealthBreakdown = v.InferOutput<typeof DeckHealthBreakdownSchema>;

const DeckHealthNonHumanRowSchema = v.object({
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  ontology: v.string(),
  agency10: v.number(),
  workingSetFit100: v.number(),
  workingWeakestRank: v.number(),
});
export type DeckHealthNonHumanRow = v.InferOutput<typeof DeckHealthNonHumanRowSchema>;

const DeckHealthBottomRowSchema = v.object({
  weakestRank: v.number(),
  cardId: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  flatName: v.string(),
  ontology: v.optional(v.string()),
  setFit100: v.number(),
  topIdeas: v.optional(v.array(v.object({ flatName: v.string(), score: v.number() }))),
});
export type DeckHealthBottomRow = v.InferOutput<typeof DeckHealthBottomRowSchema>;

const PriorsMapSchema = v.record(v.string(), v.record(v.string(), v.number()));
const PriorBandsMapSchema = v.record(v.string(), v.record(v.string(), CategoryCredibleBandSchema));

const SetGradientStudySchema = v.object({
  priors: v.optional(PriorsMapSchema),
  priorBands: v.optional(PriorBandsMapSchema),
  initialBreakdown: v.optional(DeckHealthBreakdownSchema),
  optimizedBreakdown: v.optional(DeckHealthBreakdownSchema),
});
export type SetGradientStudy = v.InferOutput<typeof SetGradientStudySchema>;

const DeckHealthAuditSchema = v.object({
  studyId: v.optional(v.string()),
  priors: v.optional(PriorsMapSchema),
  priorBands: v.optional(PriorBandsMapSchema),
  canonicalObjectiveBefore: v.optional(DeckHealthBreakdownSchema),
  workingBaselineObjective: v.optional(DeckHealthBreakdownSchema),
  objectiveLiftPts: v.optional(v.number()),
  modifiedCards: v.optional(v.array(v.unknown())),
  sentientMythicAndNonHumanRolesInBaseline: v.optional(v.array(DeckHealthNonHumanRowSchema)),
  bottom15Overall: v.optional(v.array(DeckHealthBottomRowSchema)),
});
export type DeckHealthAudit = v.InferOutput<typeof DeckHealthAuditSchema>;

const WritersRoomDocumentSchema = v.object({
  generatedAt: v.optional(v.nullable(v.string())),
  cards: v.array(WritersRoomCardSchema),
  priorClinicCards: v.optional(v.array(WritersRoomCardSchema)),
  setOptimization: v.optional(v.nullable(SetGradientStudySchema)),
});

const LogoAblationRowSchema = v.object({
  logoSpearmanRho: v.optional(v.number()),
  logoPearsonR: v.optional(v.number()),
  logoRmseBggPts: v.optional(v.number()),
  logoMaeBggPts: v.optional(v.number()),
  jackknifePlus90CoveragePct: v.optional(v.number()),
});

const ExternalBacktestStudySchema = v.object({
  corpusSummary: v.optional(
    v.nullable(
      v.object({
        publishedGamesEvaluated: v.optional(v.number()),
        totalRealBggUserRatingsAnchored: v.optional(v.number()),
      }),
    ),
  ),
  logoAblationComparison: v.optional(v.nullable(v.record(v.string(), LogoAblationRowSchema))),
  externalConstructValidityTests: v.optional(
    v.nullable(
      v.object({
        partialCorrelationWithMechanicsResidualizedBggRating: v.optional(
          v.nullable(
            v.object({
              rawPointwiseWitOnly_r: v.optional(v.number()),
              fullCalibratedDeckObjective_r: v.optional(v.number()),
            }),
          ),
        ),
      }),
    ),
  ),
  perGameLogoResults: v.optional(
    v.array(
      v.object({
        name: v.string(),
        actualBayesBgg10: v.number(),
        fullObjLogoPred: v.number(),
        deckObjective100: v.number(),
      }),
    ),
  ),
});

const LongitudinalFatigueStudySchema = v.object({
  rankedRegimesByGame5Bgg10: v.optional(
    v.array(
      v.object({
        regimeId: v.string(),
        label: v.string(),
        tableWeightedGame1Bgg10: v.number(),
        tableWeightedGame5Bgg10: v.number(),
        fatigueSlopeGame5MinusGame1: v.number(),
        tableGame5BounceProb: v.number(),
        tableGame5EvergreenProb: v.number(),
      }),
    ),
  ),
});

const LocoRankerRowSchema = v.object({
  pairwiseConcordancePct: v.optional(v.number()),
  top1HitPct: v.optional(v.number()),
  top3HitPct: v.optional(v.number()),
});

const CardRankingStudySchema = v.object({
  ablationLadderLoco: v.optional(v.nullable(v.record(v.string(), LocoRankerRowSchema))),
  perCriticPointwiseVsTournamentPairwisePct: v.optional(
    v.nullable(
      v.object({
        pointwise1To10: v.optional(v.record(v.string(), v.number())),
        plackettLuceTournament: v.optional(v.record(v.string(), v.number())),
      }),
    ),
  ),
});

const CategoryCalibrationStudySchema = v.object({
  backtestAndSycophancyAudit: v.optional(
    v.nullable(
      v.object({
        positiveControlTableBgg10: v.optional(v.number()),
        negWeakPlaceholdersTableBgg10: v.optional(v.number()),
        negLowAgencyOddityFloodTableBgg10: v.optional(v.number()),
        negCahShockMonocultureTableBgg10: v.optional(v.number()),
      }),
    ),
  ),
  reliability: v.optional(
    v.nullable(
      v.object({
        totalUniqueRolesClassified: v.optional(v.number()),
        fleissKappa: v.optional(v.number()),
        pairwiseAgreementPct: v.optional(v.number()),
      }),
    ),
  ),
  slyMischievousCrnDoseResponse: v.optional(
    v.array(
      v.object({
        spreadId: v.string(),
        designNote: v.string(),
        tableWeightedBgg10: v.number(),
        tableBounceProb: v.number(),
      }),
    ),
  ),
});

const RoleStudiesSchema = v.object({
  externalBacktest: v.nullable(ExternalBacktestStudySchema),
  longitudinalFatigue: v.nullable(LongitudinalFatigueStudySchema),
  cardRanking: v.nullable(CardRankingStudySchema),
  categoryCalibration: v.nullable(CategoryCalibrationStudySchema),
});
export type RoleStudies = v.InferOutput<typeof RoleStudiesSchema>;

export const RoleStudioPayloadSchema = v.object({
  audit: v.nullable(RoleDeckAuditSchema),
  auditSource: v.picklist(['drop', 'sims-worktree', 'missing']),
  writersRoom: v.nullable(WritersRoomDocumentSchema),
  writersRoomMtime: v.nullable(v.string()),
  setGradient: v.nullable(SetGradientStudySchema),
  workingBaselineAudit: v.nullable(DeckHealthAuditSchema),
  initialDeckHealth: v.nullable(RoleDeckHealthSchema),
  canonicalTileLoops: v.optional(v.nullable(CanonicalTileLoopsSchema)),
  roleStudies: RoleStudiesSchema,
});
export type RoleStudioPayload = v.InferOutput<typeof RoleStudioPayloadSchema>;

const IconCandidateSchema = v.object({
  id: v.string(),
  power: v.string(),
  title: v.optional(v.string()),
  svgPathD: v.string(),
  balancedSvgPathD: v.optional(v.string()),
  totalScore100: v.number(),
  rankWithinPower: v.number(),
});
export type IconCandidate = v.InferOutput<typeof IconCandidateSchema>;

const RankedIconSetSchema = v.object({
  setId: v.string(),
  name: v.string(),
  strategyTag: v.string(),
  description: v.string(),
  rank: v.number(),
  iconsByPower: v.record(v.string(), v.string()),
  totalSetScore100: v.optional(v.number()),
  maxPairwiseRotationalIou: v.optional(v.number()),
});
export type RankedIconSet = v.InferOutput<typeof RankedIconSetSchema>;

const RotationalPairRowSchema = v.object({
  powerA: v.string(),
  powerB: v.string(),
  maxRotationalIou: v.number(),
  worstRelativeRotationDeg: v.number(),
  isRedGreenCvdCollisionPair: v.optional(v.boolean()),
});

const IconSystemAuditSchema = v.object({
  minWcagBlackContrastAcross16Colors: v.optional(v.number()),
  maxCvdCollisionPairRotationalIou: v.optional(v.number()),
  maxPairwiseRotationalIou: v.optional(v.number()),
  cvdCollisionPairChecks: v.optional(v.array(RotationalPairRowSchema)),
  topClosestPairs: v.optional(v.array(RotationalPairRowSchema)),
});
export type IconSystemAudit = v.InferOutput<typeof IconSystemAuditSchema>;

const CvdAuditRowSchema = v.object({
  mode: v.string(),
  minDeltaE2000: v.number(),
  pairsUnder10SmallPatchRisk: v.number(),
  pairsUnder6Indistinguishable: v.number(),
});

const VisualLegibilityAuditSchema = v.object({
  srgbGamutClippedPowers: v.optional(v.array(v.string())),
  cvdAudits: v.optional(v.array(CvdAuditRowSchema)),
  typographyAudit: v.optional(
    v.nullable(
      v.object({
        table4To6PlayerRedGreenCvdIncidencePct: v.optional(v.number()),
        powerTitleArcminutesTilted: v.optional(v.number()),
        roleArcminutesTilted: v.optional(v.number()),
      }),
    ),
  ),
});
export type VisualLegibilityAudit = v.InferOutput<typeof VisualLegibilityAuditSchema>;

export const IconStudioPayloadSchema = v.object({
  permutations: v.nullable(
    v.object({
      generatedAt: v.optional(v.nullable(v.string())),
      totalCandidates: v.optional(v.nullable(v.number())),
      candidatesPerPower: v.optional(v.nullable(v.number())),
      mikeWorkingSelection: v.optional(v.nullable(v.record(v.string(), v.string()))),
      rankedSets: v.optional(v.nullable(v.array(RankedIconSetSchema))),
      loadedPowers: v.array(v.string()),
      candidates: v.array(IconCandidateSchema),
    }),
  ),
  permutationsMtime: v.nullable(v.string()),
  iconStudies: v.object({
    iconAudit: v.nullable(IconSystemAuditSchema),
    legibilityAudit: v.nullable(VisualLegibilityAuditSchema),
  }),
  canonicalTileLoops: v.optional(v.nullable(CanonicalTileLoopsSchema)),
});
export type IconStudioPayload = v.InferOutput<typeof IconStudioPayloadSchema>;

export const IconCandidatesForPowerSchema = v.object({
  power: v.string(),
  candidates: v.array(IconCandidateSchema),
});

const CqrCalibrationSummarySchema = v.object({
  corpusSize: v.number(),
  transferCatalogSize: v.number(),
  standaloneCompetitiveCount: v.number(),
  reviewsCount: v.number(),
  ratingsDemeaned: v.number(),
  cvPearsonR: v.number(),
  cvRSquared: v.number(),
  oofCoverage80Pct: v.number(),
  oofCoverage90Pct: v.number(),
  reviewBetas: v.object({
    apDowntime: v.number(),
    chaosRandom: v.number(),
    ruleClutter: v.number(),
    flatToothless: v.number(),
    takeThatMean: v.number(),
    visualPraise: v.number(),
    agencyCombo: v.number(),
    goodChaosFun: v.number(),
  }),
});

const ComparableGameRowSchema = v.object({
  name: v.string(),
  year: v.optional(v.number()),
  weight: v.optional(v.number()),
  minutes: v.optional(v.number()),
  actualBgg: v.number(),
  voterStddev: v.optional(v.number()),
  outOfFoldPredBgg: v.number(),
});

const RulesCalibrationStudiesDataSchema = v.object({
  corpusSummary: v.nullable(
    v.object({
      transferCatalogGames: v.optional(v.number()),
      calibrationGamesSelected: v.optional(v.number()),
      clusteredLongitudinalUsers: v.optional(v.number()),
      standaloneInteractiveTop10: v.optional(v.array(ComparableGameRowSchema)),
    }),
  ),
  groupedCvBenchmarks: v.array(
    v.object({
      modelId: v.string(),
      description: v.optional(v.string()),
      pearsonR: v.number(),
      rSquared: v.number(),
      mae: v.number(),
      pairwiseAccuracyPct: v.number(),
    }),
  ),
  conformalCoverageAudit: v.array(
    v.object({
      sliceId: v.string(),
      conditioningBasis: v.optional(v.string()),
      nGames: v.number(),
      target80CoveragePct: v.number(),
      mean80WidthPts: v.number(),
      target90CoveragePct: v.number(),
      mean90WidthPts: v.number(),
    }),
  ),
  rankStability: v.nullable(
    v.object({
      meanWorldToNominalSpearmanRho: v.optional(v.number()),
    }),
  ),
  cohorts: v.array(
    v.object({
      cohortId: v.string(),
      label: v.string(),
      marketRole: v.string(),
      userCount: v.optional(v.number()),
      populationShare: v.optional(v.number()),
    }),
  ),
  coalitionWeights: v.nullable(
    v.object({
      realizedBoxBuyerWeights: v.optional(v.record(v.string(), v.number())),
      live4PlayerTableSeatWeights: v.optional(v.record(v.string(), v.number())),
      cohortExpectedRatings: v.optional(v.record(v.string(), v.number())),
    }),
  ),
  bggEmpiricalCorpus: v.nullable(
    v.object({
      corpusGames: v.optional(v.number()),
    }),
  ),
});
export type RulesCalibrationStudiesData = v.InferOutput<typeof RulesCalibrationStudiesDataSchema>;

export const RulesCalibrationPayloadSchema = v.object({
  modelName: v.nullable(v.string()),
  generatedAt: v.nullable(v.string()),
  cqrCalibrationSummary: v.nullable(CqrCalibrationSummarySchema),
  rulesCalibration: RulesCalibrationStudiesDataSchema,
});
export type RulesCalibrationPayload = v.InferOutput<typeof RulesCalibrationPayloadSchema>;

export const OverviewPayloadSchema = v.object({
  ruleset: v.object({
    ready: v.boolean(),
    epoch: DatasetEpochSchema,
    model: v.nullable(v.string()),
    generatedAt: v.nullable(v.string()),
    snapshotVersion: v.optional(v.nullable(v.string())),
    bayesianRun: v.nullable(BayesianRunSchema),
    defaultKey: v.nullable(v.string()),
    candidates: v.array(JointRecordSchema),
    initialDetails: v.record(v.string(), JointConfigDetailSchema),
  }),
  sweep: v.object({
    config: SweepConfigSchema,
    status: v.nullable(SweepStatusSchema),
    pendingPriorityCount: v.number(),
  }),
  audience: v.object({
    roles: v.object({
      totalCards: v.number(),
      meanScore: v.nullable(v.number()),
      tierCounts: v.nullable(v.record(v.string(), v.number())),
      workingBaselineObjective: v.nullable(v.number()),
      backupEditedCount: v.number(),
      backupCustomCount: v.number(),
      backupQueuedCount: v.number(),
      backupSavedAt: v.nullable(v.string()),
    }),
    icons: v.nullable(
      v.object({
        totalCandidates: v.optional(v.nullable(v.number())),
        mikeWorkingSelection: v.optional(v.nullable(v.record(v.string(), v.string()))),
        rankedSets: v.optional(v.nullable(v.array(RankedIconSetSchema))),
        setReferenced: v.array(IconCandidateSchema),
      }),
    ),
  }),
  rater: v.object({
    poolSize: v.number(),
    totalRatings: v.number(),
    ratersCount: v.number(),
    updatedAt: v.nullable(v.string()),
  }),
  reports: v.object({
    rulesCount: v.number(),
    audienceCount: v.number(),
  }),
  canonicalTileLoops: v.optional(v.nullable(CanonicalTileLoopsSchema)),
  convergenceConfigKey: v.optional(v.nullable(v.string())),
  releaseConvergence: v.optional(v.nullable(ReleaseConvergenceReportSchema)),
});
export type OverviewPayload = v.InferOutput<typeof OverviewPayloadSchema>;

export const LoadedSweepDataSchema = v.object({
  config: SweepConfigSchema,
  configExists: v.boolean(),
  configMtimeIso: v.nullable(v.string()),
  status: v.nullable(SweepStatusSchema),
  statusMtimeIso: v.nullable(v.string()),
  dataDir: v.string(),
  optionPerformance: v.optional(MultiOptionPerfMapSchema, {}),
});
export type LoadedSweepData = v.InferOutput<typeof LoadedSweepDataSchema>;

export const SaveSweepConfigResponseSchema = v.object({
  ok: v.literal(true),
  config: SweepConfigSchema,
  totalConfigs: v.number(),
});

export const SaveRoleBrowserStateResponseSchema = v.object({
  ok: v.literal(true),
  skippedEmpty: v.optional(v.boolean()),
  skippedClobber: v.optional(v.boolean()),
  path: v.optional(v.string()),
});

export const PrioritySingleResponseSchema = v.object({
  request: PriorityRequestSchema,
  deduplicated: v.boolean(),
  pendingCount: v.number(),
});

export const PriorityBatchResponseSchema = v.object({
  requests: v.array(PriorityRequestSchema),
  addedCount: v.number(),
  deduplicatedCount: v.number(),
  pendingCount: v.number(),
});

export const DynamicPageResponseSchema = v.object({
  spec: v.nullable(DynamicPageSpecSchema),
});

export const HumanRoleRaterBundleSchema = v.object({
  pool: v.nullable(CalibrationPoolDocumentSchema),
  store: HumanRoleRatingsStoreSchema,
  summary: HumanPpiCalibrationSummarySchema,
  canonicalTileLoops: v.optional(v.nullable(CanonicalTileLoopsSchema)),
});

export const RecordHumanRoleRatingResponseSchema = v.object({
  store: HumanRoleRatingsStoreSchema,
  entry: HumanRoleRatingEntrySchema,
  summary: HumanPpiCalibrationSummarySchema,
});

export const UndoHumanRoleRatingResponseSchema = v.object({
  store: HumanRoleRatingsStoreSchema,
  summary: HumanPpiCalibrationSummarySchema,
});

export const EnqueueEvaluateCustomRoleResponseSchema = v.object({
  job: EvaluateCustomRoleJobSchema,
  deduplicated: v.boolean(),
});

export const EnqueueGenerateRoleIdeasResponseSchema = v.object({
  job: GenerateRoleIdeasJobSchema,
  deduplicated: v.boolean(),
});
