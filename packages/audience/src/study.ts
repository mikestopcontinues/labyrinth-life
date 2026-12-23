import * as v from 'valibot';
import { WithinGameReviewModelSchema } from './model';

export const ComparableGameRowSchema = v.object({
  id: v.number(),
  name: v.string(),
  year: v.number(),
  weight: v.number(),
  minutes: v.number(),
  actualBgg: v.number(),
  voterStddev: v.number(),
  outOfFoldPredBgg: v.number(),
});

export type ComparableGameRow = v.InferOutput<typeof ComparableGameRowSchema>;

export const CqrCorpusSummarySchema = v.object({
  totalCatalogRows: v.number(),
  transferCatalogGames: v.number(),
  calibrationGamesSelected: v.number(),
  targetGamesWithEmpiricalComments: v.number(),
  clusteredLongitudinalUsers: v.number(),
  standaloneCompetitiveGames: v.number(),
  distinctFranchises: v.number(),
  actualMedian: v.number(),
  actualP90: v.number(),
  actualP98: v.number(),
  standaloneInteractiveTop10: v.array(ComparableGameRowSchema),
});

export type CqrCorpusSummary = v.InferOutput<typeof CqrCorpusSummarySchema>;

export const CqrCvBenchmarkRowSchema = v.object({
  modelId: v.string(),
  description: v.string(),
  nGames: v.number(),
  pearsonR: v.number(),
  spearmanRho: v.number(),
  rSquared: v.number(),
  mae: v.number(),
  rmse: v.number(),
  predMin: v.number(),
  predMax: v.number(),
  topTail765Bias: v.number(),
  pairwiseAccuracyPct: v.number(),
});

export const CqrCoverageSliceRowSchema = v.object({
  sliceId: v.string(),
  conditioningBasis: v.string(),
  nGames: v.number(),
  target80CoveragePct: v.number(),
  lower10MissPct: v.number(),
  upper90MissPct: v.number(),
  mean80WidthPts: v.number(),
  target90CoveragePct: v.number(),
  lower05MissPct: v.number(),
  upper95MissPct: v.number(),
  mean90WidthPts: v.number(),
});

export const ReviewAspectCoefficientRowSchema = v.object({
  aspect: v.string(),
  mentions: v.number(),
  empiricalRate: v.number(),
  betaPts: v.number(),
  stdErr: v.number(),
  tStat: v.number(),
});

export const CqrRankStabilitySchema = v.object({
  legacyVsRecalibratedSpearmanRho: v.number(),
  meanWorldToNominalSpearmanRho: v.number(),
  minWorldToNominalSpearmanRho: v.number(),
  legacyTop15OverlapWithRecalibratedTop15: v.number(),
});

export const BggConfidenceStudyV3Schema = v.object({
  studyId: v.string(),
  version: v.literal(3),
  featureSpecHash: v.string(),
  generatedAt: v.string(),
  elapsedMs: v.number(),
  stage1Calibration: v.object({
    corpusSummary: CqrCorpusSummarySchema,
    groupedCvBenchmarks: v.array(CqrCvBenchmarkRowSchema),
    postLaunchReviewResidualOracle: v.optional(CqrCvBenchmarkRowSchema),
    conformalCoverageAudit: v.array(CqrCoverageSliceRowSchema),
    withinGameReviewModel: WithinGameReviewModelSchema,
    reviewAspectCoefficients: v.array(ReviewAspectCoefficientRowSchema),
  }),
  stage2ASensitivity: v.object({
    measuredConfigsAudited: v.number(),
    allMeasuredCqrRange: v.tuple([v.number(), v.number()]),
    passingMeasuredCqrRange: v.tuple([v.number(), v.number()]),
    rankStability: CqrRankStabilitySchema,
  }),
});

export type BggConfidenceStudyV3 = v.InferOutput<typeof BggConfidenceStudyV3Schema>;
