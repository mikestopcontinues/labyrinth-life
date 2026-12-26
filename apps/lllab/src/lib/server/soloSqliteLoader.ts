import 'server-only';
import { existsSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import * as v from 'valibot';
import {
  extractCommonSoloChips,
  getPrimaryEvalTier,
  SOLO_CONVERGENCE_WAVES,
  SOLO_DATASET_KEYS,
  SOLO_DATASET_META,
  SoloRulesReportSchema,
  sortSoloTiers,
  type SoloAblationEntry,
  type SoloAudienceCohortScore,
  type SoloAudienceModeOverlay,
  type SoloAudienceWave2Overlay,
  type SoloBtTournamentRow,
  type SoloConfigEntry,
  type SoloCqrV2CalibrationSummary,
  type SoloCqrV2FinalistRow,
  type SoloDatasetKey,
  type SoloDatasetPayload,
  type SoloPortfolioPackageRow,
  type SoloRulesReport,
  type SoloRunMeta,
  type SoloTierEval,
  type SoloWavePoint,
} from '~/lib/domain/solo';
import { getDataDir, getSoloBggStudyFile, getSoloDataDir, safeResolve } from './dataRoot';

const RunRowSchema = v.object({
  run_id: v.string(),
  started_at: v.string(),
  git_sha: v.string(),
  host: v.string(),
  games_per_tier: v.number(),
  notes: v.string(),
});

const ConfigScoreRowSchema = v.object({
  config_id: v.string(),
  archetype: v.string(),
  label: v.string(),
  is_control: v.number(),
  config_json: v.string(),
  run_id: v.string(),
  total: v.number(),
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
  pass_phase0: v.number(),
  notes: v.string(),
});

const EvalRowSchema = v.object({
  config_id: v.string(),
  agent_tier: v.string(),
  num_games: v.number(),
  win_rate: v.number(),
  avg_turns: v.number(),
  avg_progress_norm: v.number(),
  zero_exit_rate: v.number(),
  pure_rotary_rate: v.number(),
  stall_rotary_rate: v.nullable(v.number()),
  unique_coord_ratio: v.number(),
  charm_cmd_pick_rate: v.number(),
  charm_cmd_offer_rate: v.number(),
  sanctuary_use_rate: v.number(),
  clutch_rate: v.number(),
  walking_dead_frac: v.number(),
  avg_q_gap: v.number(),
  avg_max_no_progress: v.number(),
  min_power_pick_rate: v.number(),
  defeat_reasons_json: v.string(),
  power_offered_json: v.optional(v.string(), '[]'),
  power_picked_json: v.optional(v.string(), '[]'),
  mode_metrics_json: v.string(),
});

const AblationRowSchema = v.object({
  base_config_id: v.string(),
  ablation_config_id: v.string(),
  ablation_kind: v.string(),
  win_rate_delta: v.number(),
  progress_delta: v.number(),
  policy_jsd: v.number(),
  num_seeds: v.number(),
});

const NumberMapSchema = v.record(v.string(), v.number());
const NumberArraySchema = v.array(v.number());

const AudienceCohortSchema = v.object({
  score1To5: v.number(),
  actionApp: v.optional(v.number()),
  actionAppPct: v.optional(v.number()),
});

const AudienceRankedModeSchema = v.object({
  id: v.string(),
  archetype: v.string(),
  unifiedSoloBgg: v.number(),
  quantSoloCqrBgg: v.number(),
  quantCqr80: v.optional(v.tuple([v.number(), v.number()])),
  unified1PApprovalPct: v.number(),
  topChoiceSharePct: v.number(),
  byCohort: v.optional(v.record(v.string(), AudienceCohortSchema), {}),
});

const AudienceStudyFileSchema = v.object({
  studyId: v.optional(v.string()),
  rankedWave1Finalists: v.optional(v.array(AudienceRankedModeSchema)),
  rankedSoloModes: v.optional(v.array(AudienceRankedModeSchema)),
});

const SoloCqrV2ModeEvalSchema = v.object({
  quantSoloCqrV2Bgg: v.number(),
  quantCi80: v.tuple([v.number(), v.number()]),
  poll1PRecPlus: v.number(),
  poll1PBest: v.number(),
  mechDeltaBgg: v.number(),
  avatarD1To5: v.number(),
  avatarCalibratedBgg: v.number(),
  avatarRecPlus: v.number(),
  avatarBounce: v.number(),
  bySharedBoxCohortD1To5: v.record(v.string(), v.number()),
  unifiedSoloBggV2: v.number(),
  unifiedCi80: v.tuple([v.number(), v.number()]),
});

const SoloCqrV2FinalistSchema = v.object({
  modePrefix: v.string(),
  engineLabel: v.string(),
  currentBaseline: SoloCqrV2ModeEvalSchema,
  wave2ZeroComponentEnhanced: SoloCqrV2ModeEvalSchema,
  wave2StructuralLiftBgg: v.number(),
  wave2AvatarLiftBgg: v.number(),
});

const SoloCqrV2QuantRowSchema = v.object({
  configId: v.string(),
  label: v.string(),
  archetype: v.string(),
  wave2Enhanced: v.optional(v.boolean(), false),
  poll: v.object({
    pBest: v.number(),
    pRecPlus: v.number(),
  }),
  mechHealth: v.object({
    mechDeltaBgg: v.number(),
  }),
  soloCqrV2: v.object({
    pointBgg: v.number(),
    ci80: v.tuple([v.number(), v.number()]),
  }),
});

const MultiWaveConvPointSchema = v.object({
  datasetKey: v.string(),
  bestUnifiedEstBggV2: v.number(),
});

const SoloBtLeaderboardRowSchema = v.object({
  code: v.string(),
  engineLabel: v.string(),
  archetype: v.string(),
  btLogStrength: v.number(),
  meanPairwiseWinRate: v.number(),
  stationarySingleCellAvatarBgg: v.number(),
  btShrinkageAvatarBgg: v.number(),
});

const SoloPortfolioPackageRowSchema = v.object({
  packageId: v.string(),
  label: v.string(),
  modeCount: v.number(),
  soloRulebookPages: v.number(),
  firstNightSmoothStartProb: v.number(),
  directRecPlusProb: v.number(),
  empiricalRulebookBloatDragBgg: v.number(),
  portfolio1PSoloBggV3: v.number(),
  projectedOverall1To6PBoxBgg: v.number(),
});

const SoloV6EvalRowSchema = v.object({
  label: v.string(),
  archetype: v.string(),
  quantSoloCqrV3Bgg: v.number(),
  unifiedSoloBggV3: v.number(),
  ci80: v.tuple([v.number(), v.number()]),
  r10PolicyUndertrained: v.optional(v.boolean(), false),
  r10Note: v.optional(v.nullable(v.string()), null),
});

const SoloCqrV2FileSchema = v.object({
  schemaVersion: v.string(),
  validationSummary: v.object({
    pollRecPlusSlices: v.object({
      sharedBoxes2PPlus: v.object({
        n: v.number(),
        mae: v.number(),
        spearmanRho: v.number(),
      }),
    }),
    ratingAndSplitConformalSlices: v.object({
      sharedBoxes2PPlus: v.object({
        n: v.number(),
        r2: v.number(),
        mae: v.number(),
        weightedCoverage80: v.number(),
        weightedCoverage90: v.number(),
      }),
    }),
    simplexViolations: v.number(),
  }),
  empiricalDecision2BenchmarkAnchor: v.object({
    loocvMetrics: v.object({
      n: v.number(),
      r2: v.number(),
      mae: v.number(),
      pearsonR: v.number(),
      spearmanRho: v.number(),
    }),
  }),
  hypeImmunityNegativeControlAudit: v.object({
    neutralStrip91CalibratedBgg: v.number(),
    hypedStrip91CalibratedBgg: v.number(),
    hypeInflationBggDelta: v.number(),
    bothStrictlyBelowAllFinalists: v.boolean(),
  }),
  finalistUnifiedSummary: v.array(SoloCqrV2FinalistSchema),
  all23Phase2QuantV2: v.array(SoloCqrV2QuantRowSchema),
  multiWaveTrajectory: v.optional(
    v.object({
      perArchetypeConvergence: v.optional(
        v.record(v.string(), v.array(MultiWaveConvPointSchema)),
        {},
      ),
    }),
  ),
  pairwiseBradleyTerryTournament: v.optional(
    v.object({
      leaderboard: v.optional(v.array(SoloBtLeaderboardRowSchema), []),
    }),
  ),
  multiModePortfolioAnalysis: v.optional(v.array(SoloPortfolioPackageRowSchema), []),
  v6NeuralEvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
  wave4EvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
  wave45EvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
  wave5EvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
  wave55EvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
  v7NeuralEvaluationSummary: v.optional(v.array(SoloV6EvalRowSchema), []),
});

function inferArchetypeFromEngineLabel(label: string): string {
  const prefix = label.split('/')[0] ?? label;
  const map: Readonly<Record<string, string>> = {
    'usurpers-wake': 'usurpers-wake',
    'wake-final': 'usurpers-wake',
    'w3-wake': 'usurpers-wake',
    'w35-wake': 'usurpers-wake',
    'w3-rival': 'usurpers-wake',
    'w35-rival': 'usurpers-wake',
    'v6-rival': 'usurpers-wake',
    'v6-wake': 'usurpers-wake',
    'w4-rival': 'usurpers-wake',
    'w4-wake': 'usurpers-wake',
    'w45-rival': 'usurpers-wake',
    'w45-wake': 'usurpers-wake',
    'w5-rival': 'usurpers-wake',
    'w5-wake': 'usurpers-wake',
    'w55-rival': 'usurpers-wake',
    'w55-wake': 'usurpers-wake',
    'v7-rival': 'usurpers-wake',
    'v7-wake': 'usurpers-wake',
    'other-you': 'the-other-you',
    'the-other-you': 'the-other-you',
    'other-final': 'the-other-you',
    'w3-orbit': 'the-other-you',
    'w35-orbit': 'the-other-you',
    'v6-orbit': 'the-other-you',
    'w4-orbit': 'the-other-you',
    'w45-orbit': 'the-other-you',
    'w5-orbit': 'the-other-you',
    'w55-orbit': 'the-other-you',
    'v7-orbit': 'the-other-you',
    'devils-arith': 'devils-arithmetic',
    'devils-arithmetic': 'devils-arithmetic',
    'devil-final': 'devils-arithmetic',
    'w3-devil': 'devils-arithmetic',
    'w35-devil': 'devils-arithmetic',
    'v6-devil': 'devils-arithmetic',
    'w4-devil': 'devils-arithmetic',
    'w45-devil': 'devils-arithmetic',
    'w5-devil': 'devils-arithmetic',
    'w55-devil': 'devils-arithmetic',
    'v7-devil': 'devils-arithmetic',
    'shadow-hunt': 'shadow-hunt',
    'shadow-final': 'shadow-hunt',
    'w3-shadow': 'shadow-hunt',
    'w35-shadow': 'shadow-hunt',
    'v6-shadow': 'shadow-hunt',
    'w4-shadow': 'shadow-hunt',
    'w45-shadow': 'shadow-hunt',
    'w5-shadow': 'shadow-hunt',
    'w55-shadow': 'shadow-hunt',
    'v7-shadow': 'shadow-hunt',
    'patron-tour': 'patron-tour',
    'w3-patron': 'patron-tour',
    'w35-patron': 'patron-tour',
    'v6-patron': 'patron-tour',
    'w4-patron': 'patron-tour',
    'w45-patron': 'patron-tour',
    'w5-patron': 'patron-tour',
    'w55-patron': 'patron-tour',
    'v7-patron': 'patron-tour',
    'w4-sleepwalk': 'patron-tour',
    ferryman: 'the-ferryman',
    'the-ferryman': 'the-ferryman',
    'no-honor': 'no-honor-among-thieves',
    'no-honor-among-thieves': 'no-honor-among-thieves',
    'w4-heist': 'no-honor-among-thieves',
    'w45-heist': 'no-honor-among-thieves',
    'w5-heist': 'no-honor-among-thieves',
    'w55-heist': 'no-honor-among-thieves',
    'v7-heist': 'no-honor-among-thieves',
  };
  return map[prefix] ?? prefix;
}

function parseNumberMap(rawJson: string): Readonly<Record<string, number>> {
  try {
    const parsed: unknown = JSON.parse(rawJson);
    const res = v.safeParse(NumberMapSchema, parsed);
    return res.success ? res.output : {};
  } catch {
    return {};
  }
}

function parseNumberArray(rawJson: string): readonly number[] {
  try {
    const parsed: unknown = JSON.parse(rawJson);
    const res = v.safeParse(NumberArraySchema, parsed);
    return res.success ? res.output : [];
  } catch {
    return [];
  }
}

function parseJsonSafe(rawJson: string): unknown {
  try {
    return JSON.parse(rawJson);
  } catch {
    return null;
  }
}

interface SoloAudienceOverlayResult {
  readonly studyLabel: string | null;
  readonly fingerprint: string;
  readonly byArchetype: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly byVariant: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly waveBestBgg: Readonly<Record<string, Readonly<Record<string, number>>>>;
  readonly calibration: SoloCqrV2CalibrationSummary | null;
}

let audienceOverlayCache: {
  path: string;
  mtimeMs: number;
  result: SoloAudienceOverlayResult;
} | null = null;

function buildSoloCqrV2Overlay(
  doc: v.InferOutput<typeof SoloCqrV2FileSchema>,
  fingerprint: string,
): SoloAudienceOverlayResult {
  const byArchetype: Record<string, SoloAudienceModeOverlay> = {};
  const byVariant: Record<string, SoloAudienceModeOverlay> = {};
  const archetypeByLabel = new Map<string, string>();
  const wave2EnhancedByLabel = new Map<string, boolean>();

  for (const row of doc.all23Phase2QuantV2) {
    archetypeByLabel.set(row.label, row.archetype);
    wave2EnhancedByLabel.set(row.label, row.wave2Enhanced);
    const entry: SoloAudienceModeOverlay = {
      archetype: row.archetype,
      variantId: row.label,
      unifiedSoloBgg: row.soloCqrV2.pointBgg,
      quantSoloCqrBgg: row.soloCqrV2.pointBgg,
      quantCqr80: row.soloCqrV2.ci80,
      unified1PApprovalPct: row.poll.pRecPlus * 100,
      topChoiceSharePct: row.poll.pBest * 100,
      pollBestPct: row.poll.pBest * 100,
      avatarRecPlusPct: null,
      avatarBouncePct: null,
      mechDeltaBgg: row.mechHealth.mechDeltaBgg,
      isFinalistUnified: false,
      isWave2Enhanced: row.wave2Enhanced,
      byCohort: {},
      wave2: null,
    };
    byVariant[row.label] = entry;
    const prev = byArchetype[row.archetype];
    if (!prev || entry.unifiedSoloBgg > prev.unifiedSoloBgg) {
      byArchetype[row.archetype] = entry;
    }
  }

  for (const evalRow of [
    ...doc.v6NeuralEvaluationSummary,
    ...doc.wave4EvaluationSummary,
    ...doc.wave45EvaluationSummary,
    ...doc.wave5EvaluationSummary,
    ...doc.wave55EvaluationSummary,
    ...doc.v7NeuralEvaluationSummary,
  ]) {
    const existing = byVariant[evalRow.label];
    const upgraded: SoloAudienceModeOverlay = {
      archetype: existing?.archetype ?? evalRow.archetype,
      variantId: evalRow.label,
      unifiedSoloBgg: evalRow.unifiedSoloBggV3,
      quantSoloCqrBgg: evalRow.quantSoloCqrV3Bgg,
      quantCqr80: evalRow.ci80,
      unified1PApprovalPct: existing?.unified1PApprovalPct ?? 0,
      topChoiceSharePct: existing?.topChoiceSharePct ?? 0,
      pollBestPct: existing?.pollBestPct ?? null,
      avatarRecPlusPct: existing?.avatarRecPlusPct ?? null,
      avatarBouncePct: existing?.avatarBouncePct ?? null,
      mechDeltaBgg: existing?.mechDeltaBgg ?? null,
      isFinalistUnified: existing?.isFinalistUnified ?? false,
      isWave2Enhanced: existing?.isWave2Enhanced ?? true,
      r10PolicyUndertrained: evalRow.r10PolicyUndertrained,
      r10Note: evalRow.r10Note,
      byCohort: existing?.byCohort ?? {},
      wave2: existing?.wave2 ?? null,
    };
    byVariant[evalRow.label] = upgraded;
  }

  const finalists: SoloCqrV2FinalistRow[] = [];
  for (const fin of doc.finalistUnifiedSummary) {
    const archetype =
      archetypeByLabel.get(fin.engineLabel) ?? inferArchetypeFromEngineLabel(fin.engineLabel);
    const base = fin.currentBaseline;
    const w2 = fin.wave2ZeroComponentEnhanced;
    const isAlreadyWave2 = wave2EnhancedByLabel.get(fin.engineLabel) === true;
    const active = isAlreadyWave2 ? w2 : base;

    const cohorts: Record<string, SoloAudienceCohortScore> = {};
    for (const [ck, score] of Object.entries(base.bySharedBoxCohortD1To5)) {
      cohorts[ck] = { score1To5: score, actionApp: 0 };
    }
    const wave2: SoloAudienceWave2Overlay = {
      unifiedSoloBgg: w2.unifiedSoloBggV2,
      unifiedCi80: w2.unifiedCi80,
      poll1PRecPlusPct: w2.poll1PRecPlus * 100,
      avatarRecPlusPct: w2.avatarRecPlus * 100,
      avatarBouncePct: w2.avatarBounce * 100,
      structuralLiftBgg: fin.wave2StructuralLiftBgg,
      avatarLiftBgg: fin.wave2AvatarLiftBgg,
      byCohortD1To5: w2.bySharedBoxCohortD1To5,
    };
    const unifiedEntry: SoloAudienceModeOverlay = {
      archetype,
      variantId: fin.engineLabel,
      unifiedSoloBgg: active.unifiedSoloBggV2,
      baselineSoloBgg: base.unifiedSoloBggV2,
      quantSoloCqrBgg: active.quantSoloCqrV2Bgg,
      quantCqr80: active.unifiedCi80,
      unified1PApprovalPct: active.poll1PRecPlus * 100,
      topChoiceSharePct: active.poll1PBest * 100,
      pollBestPct: active.poll1PBest * 100,
      avatarRecPlusPct: active.avatarRecPlus * 100,
      avatarBouncePct: active.avatarBounce * 100,
      mechDeltaBgg: active.mechDeltaBgg,
      isFinalistUnified: true,
      isWave2Enhanced: isAlreadyWave2,
      byCohort: cohorts,
      wave2,
    };
    byVariant[fin.engineLabel] = unifiedEntry;
    byArchetype[archetype] = unifiedEntry;

    finalists.push({
      modePrefix: fin.modePrefix,
      engineLabel: fin.engineLabel,
      archetype,
      baselineBgg: base.unifiedSoloBggV2,
      baselineCi80: base.unifiedCi80,
      baselineRecPlusPct: base.poll1PRecPlus * 100,
      baselineAvatarRecPct: base.avatarRecPlus * 100,
      wave2Bgg: w2.unifiedSoloBggV2,
      wave2Ci80: w2.unifiedCi80,
      wave2RecPlusPct: w2.poll1PRecPlus * 100,
      wave2AvatarRecPct: w2.avatarRecPlus * 100,
      liftBgg: fin.wave2StructuralLiftBgg,
      avatarLiftBgg: fin.wave2AvatarLiftBgg,
    });
  }

  finalists.sort((a, b) => b.wave2Bgg - a.wave2Bgg || a.engineLabel.localeCompare(b.engineLabel));

  const sbRating = doc.validationSummary.ratingAndSplitConformalSlices.sharedBoxes2PPlus;
  const sbPoll = doc.validationSummary.pollRecPlusSlices.sharedBoxes2PPlus;
  const loocv = doc.empiricalDecision2BenchmarkAnchor.loocvMetrics;
  const hype = doc.hypeImmunityNegativeControlAudit;

  const waveBestBgg: Record<string, Record<string, number>> = {};
  const convMap = doc.multiWaveTrajectory?.perArchetypeConvergence ?? {};
  for (const [arch, pts] of Object.entries(convMap)) {
    const byWave: Record<string, number> = {};
    for (const pt of pts) byWave[pt.datasetKey] = pt.bestUnifiedEstBggV2;
    waveBestBgg[arch] = byWave;
  }

  const btLeaderboard: readonly SoloBtTournamentRow[] = (
    doc.pairwiseBradleyTerryTournament?.leaderboard ?? []
  ).map((row) => ({
    code: row.code,
    engineLabel: row.engineLabel,
    archetype: row.archetype,
    btLogStrength: row.btLogStrength,
    meanPairwiseWinRate: row.meanPairwiseWinRate,
    stationarySingleCellAvatarBgg: row.stationarySingleCellAvatarBgg,
    btShrinkageAvatarBgg: row.btShrinkageAvatarBgg,
  }));

  const portfolioPackages: readonly SoloPortfolioPackageRow[] = doc.multiModePortfolioAnalysis
    .map((pkg) => ({
      packageId: pkg.packageId,
      label: pkg.label,
      modeCount: pkg.modeCount,
      soloRulebookPages: pkg.soloRulebookPages,
      firstNightSmoothStartProb: pkg.firstNightSmoothStartProb,
      directRecPlusProb: pkg.directRecPlusProb,
      empiricalRulebookBloatDragBgg: pkg.empiricalRulebookBloatDragBgg,
      portfolio1PSoloBggV3: pkg.portfolio1PSoloBggV3,
      projectedOverall1To6PBoxBgg: pkg.projectedOverall1To6PBoxBgg,
    }))
    .toSorted((a, b) => b.portfolio1PSoloBggV3 - a.portfolio1PSoloBggV3);

  const studyLabel = doc.schemaVersion.startsWith('solo-cqr-v3') ? 'SoloCQR v3' : 'SoloCQR v2';

  return {
    studyLabel,
    fingerprint,
    byArchetype,
    byVariant,
    waveBestBgg,
    calibration: {
      schemaVersion: doc.schemaVersion,
      sharedBoxValidation: {
        n: sbRating.n,
        r2: sbRating.r2,
        mae: sbRating.mae,
        coverage80: sbRating.weightedCoverage80,
        coverage90: sbRating.weightedCoverage90,
      },
      pollValidation: {
        n: sbPoll.n,
        mae: sbPoll.mae,
        spearmanRho: sbPoll.spearmanRho,
        simplexViolations: doc.validationSummary.simplexViolations,
      },
      benchmarkAnchor: {
        n: loocv.n,
        r2: loocv.r2,
        mae: loocv.mae,
        pearsonR: loocv.pearsonR,
        spearmanRho: loocv.spearmanRho,
      },
      hypeAudit: {
        neutralBgg: hype.neutralStrip91CalibratedBgg,
        hypedBgg: hype.hypedStrip91CalibratedBgg,
        hypeDeltaBgg: hype.hypeInflationBggDelta,
        belowAllFinalists: hype.bothStrictlyBelowAllFinalists,
      },
      finalists,
      btLeaderboard,
      portfolioPackages,
    },
  };
}

function loadSoloAudienceOverlay(candidatePaths: readonly string[]): SoloAudienceOverlayResult {
  for (const p of candidatePaths) {
    if (!p || !existsSync(p)) continue;
    try {
      const st = statSync(p);
      if (!st.isFile()) continue;
      if (
        audienceOverlayCache &&
        audienceOverlayCache.path === p &&
        audienceOverlayCache.mtimeMs === st.mtimeMs
      ) {
        return audienceOverlayCache.result;
      }
      const raw: unknown = JSON.parse(readFileSync(p, 'utf8'));
      const fp = `${path.basename(p)}:${st.size}:${Math.floor(st.mtimeMs)}`;

      const v2 = v.safeParse(SoloCqrV2FileSchema, raw);
      if (v2.success) {
        const result = buildSoloCqrV2Overlay(v2.output, fp);
        audienceOverlayCache = { path: p, mtimeMs: st.mtimeMs, result };
        return result;
      }

      const parsed = v.safeParse(AudienceStudyFileSchema, raw);
      if (!parsed.success) continue;
      const modes = parsed.output.rankedWave1Finalists ?? parsed.output.rankedSoloModes ?? [];
      if (modes.length === 0) continue;
      const studyLabel =
        parsed.output.studyId?.includes('phase15') || parsed.output.rankedWave1Finalists
          ? 'Phase 1.5'
          : 'Phase 1';
      const byArchetype: Record<string, SoloAudienceModeOverlay> = {};
      const byVariant: Record<string, SoloAudienceModeOverlay> = {};
      for (const m of modes) {
        const cohorts: Record<string, SoloAudienceCohortScore> = {};
        for (const [ck, cv] of Object.entries(m.byCohort)) {
          cohorts[ck] = {
            score1To5: cv.score1To5,
            actionApp: cv.actionAppPct ?? cv.actionApp ?? 0,
          };
        }
        const entry: SoloAudienceModeOverlay = {
          archetype: m.archetype,
          variantId: m.id,
          unifiedSoloBgg: m.unifiedSoloBgg,
          quantSoloCqrBgg: m.quantSoloCqrBgg,
          quantCqr80: m.quantCqr80 ?? null,
          unified1PApprovalPct: m.unified1PApprovalPct,
          topChoiceSharePct: m.topChoiceSharePct,
          byCohort: cohorts,
        };
        byVariant[m.id] = entry;
        const prev = byArchetype[m.archetype];
        if (!prev || m.unifiedSoloBgg > prev.unifiedSoloBgg) {
          byArchetype[m.archetype] = entry;
        }
      }
      const result: SoloAudienceOverlayResult = {
        studyLabel,
        fingerprint: fp,
        byArchetype,
        byVariant,
        waveBestBgg: {},
        calibration: null,
      };
      audienceOverlayCache = { path: p, mtimeMs: st.mtimeMs, result };
      return result;
    } catch {
      continue;
    }
  }
  return {
    studyLabel: null,
    fingerprint: 'none',
    byArchetype: {},
    byVariant: {},
    waveBestBgg: {},
    calibration: null,
  };
}

function resolveSoloDbPaths(
  dirs: readonly string[],
): Readonly<Record<SoloDatasetKey, string | null>> {
  const result: Record<SoloDatasetKey, string | null> = {
    v7: null,
    wave55: null,
    wave5: null,
    wave45: null,
    wave4: null,
    v6: null,
    wave35: null,
    wave3: null,
    phase2: null,
    wave25: null,
    wave2: null,
    phase15: null,
    phase1: null,
    phase0: null,
  };
  for (const key of SOLO_DATASET_KEYS) {
    const filename = SOLO_DATASET_META[key].filename;
    for (const dir of dirs) {
      const abs = safeResolve(dir, filename);
      if (abs && existsSync(abs)) {
        result[key] = abs;
        break;
      }
    }
  }
  return result;
}

interface SoloSqliteSummary {
  readonly latestRunId: string | null;
  readonly tiers: readonly string[];
}

function inspectSoloSqliteSummary(dbPath: string | null): SoloSqliteSummary | null {
  if (!dbPath) return null;
  try {
    const db = new DatabaseSync(dbPath, { readOnly: true });
    try {
      const runRow = db
        .prepare('SELECT run_id FROM solo_runs ORDER BY started_at DESC LIMIT 1')
        .get();
      const latestRunId =
        typeof runRow === 'object' &&
        runRow !== null &&
        'run_id' in runRow &&
        typeof runRow.run_id === 'string'
          ? runRow.run_id
          : null;
      const tiers = db
        .prepare('SELECT DISTINCT agent_tier FROM solo_evaluations')
        .all()
        .map((r) =>
          typeof r === 'object' &&
          r !== null &&
          'agent_tier' in r &&
          typeof r.agent_tier === 'string'
            ? r.agent_tier
            : '',
        )
        .filter(Boolean);
      return { latestRunId, tiers };
    } finally {
      db.close();
    }
  } catch {
    return null;
  }
}

function describeSweepDatasetLabel(key: SoloDatasetKey, summary: SoloSqliteSummary | null): string {
  if (!summary) return SOLO_DATASET_META[key].label;
  const { tiers } = summary;
  const hasNeural = tiers.some((t) => t === 'pol' || t === 'az' || t.includes('nn'));
  if (key === 'v7') {
    return `Wave 5 Final · solo-v7 AZ (${tiers.length} tiers)`;
  }
  if (key === 'wave55') {
    return `Wave 5.5 · Centering (${tiers.length} tiers)`;
  }
  if (key === 'wave5') {
    return `Wave 5 · 8.00+ (${tiers.length} tiers)`;
  }
  if (key === 'wave45') {
    return `Wave 4.5 · Stacked (${tiers.length} tiers)`;
  }
  if (key === 'wave4') {
    return `Wave 4 · Breakthroughs (${tiers.length} tiers)`;
  }
  if (key === 'v6') {
    return `Wave 3.5 Final · solo-v6 AZ (${tiers.length} tiers)`;
  }
  if (key === 'wave35') {
    return `Wave 3.5 · Zero-BFS (${tiers.length} tiers)`;
  }
  if (key === 'wave3') {
    return `Wave 3 · Unified (${tiers.length} tiers)`;
  }
  if (key === 'phase2') {
    return `Phase 2 · AlphaZero (${tiers.length} tiers)`;
  }
  if (key === 'wave25') {
    return `Wave 2.5 · Refined (${tiers.length} tiers)`;
  }
  if (key === 'wave2') {
    return `Wave 2 · Enhanced (${tiers.length} tiers)`;
  }
  if (key === 'phase15') {
    return `Phase 1.5 · Ablated (${tiers.length} tiers)`;
  }
  if (key === 'phase1') {
    return `Phase 1 · Calibrated (${tiers.length} tiers)`;
  }
  if (hasNeural || tiers.length >= 5) {
    return `Phase 2 · Live Sweep (${tiers.length} tiers)`;
  }
  return `Phase 0 · Broad Archive (${tiers.length} tiers)`;
}

interface SoloCacheEntry {
  readonly fingerprint: string;
  readonly payload: SoloDatasetPayload;
}

const soloCache = new Map<string, SoloCacheEntry>();

const waveSummaryCache = new Map<
  string,
  { readonly fingerprint: string; readonly byArchetype: ReadonlyMap<string, SoloWavePoint> }
>();

let rulesReportCache: {
  readonly path: string;
  readonly mtimeMs: number;
  readonly report: SoloRulesReport;
} | null = null;

export const SOLO_RULES_REPORT_FILENAME = 'solo-rules-report.json';

function loadSoloRulesReportFromDirs(dirs: readonly string[]): {
  readonly report: SoloRulesReport | null;
  readonly fingerprint: string;
} {
  for (const dir of dirs) {
    const abs = safeResolve(dir, SOLO_RULES_REPORT_FILENAME);
    if (!abs || !existsSync(abs)) continue;
    try {
      const st = statSync(abs);
      if (!st.isFile()) continue;
      const fp = `${st.size}:${Math.floor(st.mtimeMs)}`;
      if (
        rulesReportCache &&
        rulesReportCache.path === abs &&
        rulesReportCache.mtimeMs === st.mtimeMs
      ) {
        return { report: rulesReportCache.report, fingerprint: fp };
      }
      const raw: unknown = JSON.parse(readFileSync(abs, 'utf8'));
      const parsed = v.safeParse(SoloRulesReportSchema, raw);
      if (!parsed.success) continue;
      rulesReportCache = { path: abs, mtimeMs: st.mtimeMs, report: parsed.output };
      return { report: parsed.output, fingerprint: fp };
    } catch {
      continue;
    }
  }
  return { report: null, fingerprint: 'none' };
}

export function loadSoloRulesReport(): SoloRulesReport | null {
  return loadSoloRulesReportFromDirs([getDataDir()]).report;
}

const WaveScoreRowSchema = v.object({
  config_id: v.string(),
  archetype: v.string(),
  label: v.string(),
  is_control: v.number(),
  total: v.number(),
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
});

const WaveEvalTinyRowSchema = v.object({
  agent_tier: v.string(),
  win_rate: v.number(),
  mode_metrics_json: v.string(),
});

function loadSingleWaveArchetypeBest(
  waveKey: SoloDatasetKey,
  waveLabel: string,
  dbPath: string,
): { readonly fingerprint: string; readonly byArchetype: ReadonlyMap<string, SoloWavePoint> } {
  const st = statSqliteWithWal(dbPath);
  const fp = st ? `${st.size}:${Math.floor(st.mtimeMs)}` : '0';
  const cacheKey = `${waveKey}|${dbPath}`;
  const hit = waveSummaryCache.get(cacheKey);
  if (hit && hit.fingerprint === fp) return hit;

  const byArchetype = new Map<string, SoloWavePoint>();
  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const runRow = db
      .prepare('SELECT run_id, games_per_tier FROM solo_runs ORDER BY started_at DESC LIMIT 1')
      .get();
    const runId =
      typeof runRow === 'object' &&
      runRow !== null &&
      'run_id' in runRow &&
      typeof runRow.run_id === 'string'
        ? runRow.run_id
        : null;
    const gamesPerTier =
      typeof runRow === 'object' &&
      runRow !== null &&
      'games_per_tier' in runRow &&
      typeof runRow.games_per_tier === 'number'
        ? runRow.games_per_tier
        : 0;

    const rawRows = runId
      ? db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control,
                    s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             WHERE s.run_id = ?
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all(runId)
      : db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control,
                    s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all();

    const counts = new Map<string, number>();
    const bestRowByArch = new Map<string, v.InferOutput<typeof WaveScoreRowSchema>>();
    for (const raw of rawRows) {
      const parsed = v.safeParse(WaveScoreRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      counts.set(r.archetype, (counts.get(r.archetype) ?? 0) + 1);
      if (r.is_control !== 0) continue;
      const prev = bestRowByArch.get(r.archetype);
      if (!prev || r.total > prev.total) bestRowByArch.set(r.archetype, r);
    }

    const evalStmt = runId
      ? db.prepare(
          'SELECT agent_tier, win_rate, mode_metrics_json FROM solo_evaluations WHERE run_id = ? AND config_id = ?',
        )
      : db.prepare(
          'SELECT agent_tier, win_rate, mode_metrics_json FROM solo_evaluations WHERE config_id = ?',
        );

    for (const [arch, best] of bestRowByArch) {
      const evalRaws = runId ? evalStmt.all(runId, best.config_id) : evalStmt.all(best.config_id);
      const pseudoTiers: SoloTierEval[] = [];
      let hasNeural = false;
      for (const er of evalRaws) {
        const ep = v.safeParse(WaveEvalTinyRowSchema, er);
        if (!ep.success) continue;
        if (ep.output.agent_tier === 'az' || ep.output.agent_tier === 'pol') hasNeural = true;
        pseudoTiers.push({
          agentTier: ep.output.agent_tier,
          numGames: gamesPerTier,
          winRate: ep.output.win_rate,
          avgTurns: 0,
          avgProgressNorm: 0,
          zeroExitRate: 0,
          pureRotaryRate: 0,
          stallRotaryRate: null,
          uniqueCoordRatio: 0,
          charmCmdPickRate: 0,
          charmCmdOfferRate: 0,
          sanctuaryUseRate: 0,
          clutchRate: 0,
          walkingDeadFrac: 0,
          avgQGap: 0,
          avgMaxNoProgress: 0,
          minPowerPickRate: 0,
          defeatReasons: {},
          powerOffered: [],
          powerPicked: [],
          modeMetrics: parseNumberMap(ep.output.mode_metrics_json),
        });
      }
      const pTier = getPrimaryEvalTier(sortSoloTiers(pseudoTiers));
      const vlap =
        pTier && typeof pTier.modeMetrics.victory_lap_frac === 'number'
          ? pTier.modeMetrics.victory_lap_frac
          : null;
      byArchetype.set(arch, {
        waveKey,
        waveLabel,
        evalFamily: hasNeural ? 'neural' : 'cpu',
        gamesPerTier,
        configCount: counts.get(arch) ?? 0,
        bestConfigLabel: best.label,
        bestTotal: best.total,
        bestBgg: null,
        sk: best.sk,
        dr: best.dr,
        tn: best.tn,
        ae: best.ae,
        sf: best.sf,
        mn: best.mn,
        primaryWinRate: pTier ? pTier.winRate : null,
        victoryLapFrac: vlap,
      });
    }
  } finally {
    db.close();
  }

  const res = { fingerprint: fp, byArchetype };
  waveSummaryCache.set(cacheKey, res);
  return res;
}

function loadSoloConvergenceHistory(
  resolved: Readonly<Record<SoloDatasetKey, string | null>>,
  waveBestBgg: Readonly<Record<string, Readonly<Record<string, number>>>>,
): {
  readonly byArchetype: Readonly<Record<string, readonly SoloWavePoint[]>>;
  readonly fingerprint: string;
} {
  const grouped = new Map<string, SoloWavePoint[]>();
  const fpParts: string[] = [];

  for (const wave of SOLO_CONVERGENCE_WAVES) {
    const dbPath = resolved[wave.key];
    if (!dbPath) continue;
    try {
      const summary = loadSingleWaveArchetypeBest(wave.key, wave.shortLabel, dbPath);
      fpParts.push(`${wave.key}:${summary.fingerprint}`);
      for (const [arch, pt] of summary.byArchetype) {
        const bgg = waveBestBgg[arch]?.[wave.key] ?? null;
        const enriched: SoloWavePoint = bgg !== null ? { ...pt, bestBgg: bgg } : pt;
        const list = grouped.get(arch);
        if (list) list.push(enriched);
        else grouped.set(arch, [enriched]);
      }
    } catch {
      continue;
    }
  }

  const byArchetype: Record<string, readonly SoloWavePoint[]> = {};
  for (const [arch, pts] of grouped) byArchetype[arch] = pts;
  return { byArchetype, fingerprint: fpParts.join('|') || 'none' };
}

function statSqliteWithWal(absPath: string): { size: number; mtimeMs: number } | null {
  try {
    const dbSt = statSync(absPath);
    if (!dbSt.isFile()) return null;
    let size = dbSt.size;
    let mtimeMs = dbSt.mtimeMs;
    try {
      const walSt = statSync(`${absPath}-wal`);
      size += walSt.size;
      if (walSt.mtimeMs > mtimeMs) mtimeMs = walSt.mtimeMs;
    } catch {
      // -wal absent after checkpoint
    }
    return { size, mtimeMs };
  } catch {
    return null;
  }
}

export function getSoloFingerprint(
  dirs: readonly string[] = [getDataDir(), getSoloDataDir()],
): string {
  const resolved = resolveSoloDbPaths(dirs);
  const parts: string[] = [];
  for (const key of SOLO_DATASET_KEYS) {
    const abs = resolved[key];
    if (!abs) continue;
    const st = statSqliteWithWal(abs);
    if (st) parts.push(`${key}:${st.size}:${Math.floor(st.mtimeMs)}`);
  }
  const primaryDir = dirs[0];
  if (primaryDir) {
    for (const [tag, file] of [
      ['cqr3', path.join('audience', 'solo-cqr-v3-calibration.json')],
      ['cqr2', path.join('audience', 'solo-cqr-v2-calibration.json')],
    ] as const) {
      const cqrPath = safeResolve(primaryDir, file);
      if (cqrPath && existsSync(cqrPath)) {
        try {
          const st = statSync(cqrPath);
          if (st.isFile()) parts.push(`${tag}:${st.size}:${Math.floor(st.mtimeMs)}`);
        } catch {
          // ignore transient read race
        }
      }
    }
    const reportPath = safeResolve(primaryDir, SOLO_RULES_REPORT_FILENAME);
    if (reportPath && existsSync(reportPath)) {
      try {
        const st = statSync(reportPath);
        if (st.isFile()) parts.push(`rules:${st.size}:${Math.floor(st.mtimeMs)}`);
      } catch {
        // ignore transient read race
      }
    }
  }
  return parts.join('|') || 'empty';
}

export function loadSoloDatasetFromDirs(
  dirs: readonly string[],
  requested?: SoloDatasetKey | null,
  audienceStudyPaths: readonly string[] = [],
): SoloDatasetPayload {
  const resolved = resolveSoloDbPaths(dirs);
  const summaries: Record<SoloDatasetKey, SoloSqliteSummary | null> = {
    v7: inspectSoloSqliteSummary(resolved.v7),
    wave55: inspectSoloSqliteSummary(resolved.wave55),
    wave5: inspectSoloSqliteSummary(resolved.wave5),
    wave45: inspectSoloSqliteSummary(resolved.wave45),
    wave4: inspectSoloSqliteSummary(resolved.wave4),
    v6: inspectSoloSqliteSummary(resolved.v6),
    wave35: inspectSoloSqliteSummary(resolved.wave35),
    wave3: inspectSoloSqliteSummary(resolved.wave3),
    phase2: inspectSoloSqliteSummary(resolved.phase2),
    wave25: inspectSoloSqliteSummary(resolved.wave25),
    wave2: inspectSoloSqliteSummary(resolved.wave2),
    phase15: inspectSoloSqliteSummary(resolved.phase15),
    phase1: inspectSoloSqliteSummary(resolved.phase1),
    phase0: inspectSoloSqliteSummary(resolved.phase0),
  };

  const phase2RunId = summaries.phase2?.latestRunId ?? null;
  const phase0DuplicatesPhase2 =
    phase2RunId !== null && summaries.phase0?.latestRunId === phase2RunId;

  const available: SoloDatasetKey[] = [];
  for (const key of SOLO_DATASET_KEYS) {
    if (!resolved[key]) continue;
    if (key === 'phase0' && phase0DuplicatesPhase2) continue;
    available.push(key);
  }

  const datasetLabels: Record<SoloDatasetKey, string> = {
    v7: describeSweepDatasetLabel('v7', summaries.v7),
    wave55: describeSweepDatasetLabel('wave55', summaries.wave55),
    wave5: describeSweepDatasetLabel('wave5', summaries.wave5),
    wave45: describeSweepDatasetLabel('wave45', summaries.wave45),
    wave4: describeSweepDatasetLabel('wave4', summaries.wave4),
    v6: describeSweepDatasetLabel('v6', summaries.v6),
    wave35: describeSweepDatasetLabel('wave35', summaries.wave35),
    wave3: describeSweepDatasetLabel('wave3', summaries.wave3),
    phase2: describeSweepDatasetLabel('phase2', summaries.phase2),
    wave25: describeSweepDatasetLabel('wave25', summaries.wave25),
    wave2: describeSweepDatasetLabel('wave2', summaries.wave2),
    phase15: describeSweepDatasetLabel('phase15', summaries.phase15),
    phase1: describeSweepDatasetLabel('phase1', summaries.phase1),
    phase0: describeSweepDatasetLabel('phase0', summaries.phase0),
  };

  const chosen: SoloDatasetKey =
    requested && available.includes(requested)
      ? requested
      : (available[0] ?? requested ?? 'phase2');
  const filename = SOLO_DATASET_META[chosen].filename;
  const dbPath = resolved[chosen];
  const audienceOverlay = loadSoloAudienceOverlay(audienceStudyPaths);
  const rulesReportRes = loadSoloRulesReportFromDirs(dirs.slice(0, 1));
  const convergenceRes = loadSoloConvergenceHistory(resolved, audienceOverlay.waveBestBgg);

  if (!dbPath || !available.includes(chosen)) {
    return {
      ready: false,
      dataset: chosen,
      availableDatasets: available,
      datasetLabels,
      sourceFile: filename,
      updatedAt: null,
      run: null,
      configs: [],
      ablations: [],
      audienceStudyLabel: audienceOverlay.studyLabel,
      audienceByArchetype: audienceOverlay.byArchetype,
      audienceByVariant: audienceOverlay.byVariant,
      audienceCalibration: audienceOverlay.calibration,
      convergenceByArchetype: convergenceRes.byArchetype,
      rulesReport: rulesReportRes.report,
    };
  }

  const st = statSqliteWithWal(dbPath);
  const cacheKey = `${dbPath}|${available.join(',')}|${audienceOverlay.fingerprint}|${rulesReportRes.fingerprint}|${convergenceRes.fingerprint}`;
  const fp = st ? `${st.size}:${Math.floor(st.mtimeMs)}` : '0';
  const hit = soloCache.get(cacheKey);
  if (hit && hit.fingerprint === fp) {
    return hit.payload;
  }

  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const runRows = db
      .prepare(
        `SELECT run_id, started_at, git_sha, host, games_per_tier, notes
         FROM solo_runs
         ORDER BY started_at DESC
         LIMIT 1`,
      )
      .all();
    const latestRunRaw = runRows[0] ? v.safeParse(RunRowSchema, runRows[0]) : null;
    const run: SoloRunMeta | null =
      latestRunRaw && latestRunRaw.success
        ? {
            runId: latestRunRaw.output.run_id,
            startedAt: latestRunRaw.output.started_at,
            gitSha: latestRunRaw.output.git_sha,
            host: latestRunRaw.output.host,
            gamesPerTier: latestRunRaw.output.games_per_tier,
            notes: latestRunRaw.output.notes,
          }
        : null;

    const targetRunId = run?.runId ?? null;

    const scoreRowsRaw = targetRunId
      ? db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json,
                    s.run_id, s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             WHERE s.run_id = ?
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all(targetRunId)
      : db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json,
                    s.run_id, s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all();

    const evalCols = new Set(
      db
        .prepare('PRAGMA table_info(solo_evaluations)')
        .all()
        .map((row) =>
          typeof row === 'object' && row !== null && 'name' in row && typeof row.name === 'string'
            ? row.name
            : '',
        ),
    );
    const rotarySelect = evalCols.has('pure_rotary_rate')
      ? 'pure_rotary_rate'
      : '0.0 AS pure_rotary_rate';
    const stallRotarySelect = evalCols.has('stall_rotary_rate')
      ? 'stall_rotary_rate'
      : 'NULL AS stall_rotary_rate';

    const evalSelectSql = `SELECT config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm,
                    zero_exit_rate, ${rotarySelect}, ${stallRotarySelect}, unique_coord_ratio,
                    charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate,
                    clutch_rate, walking_dead_frac, avg_q_gap, avg_max_no_progress,
                    min_power_pick_rate, defeat_reasons_json, power_offered_json, power_picked_json, mode_metrics_json
             FROM solo_evaluations`;

    const evalRowsRaw = targetRunId
      ? db.prepare(`${evalSelectSql} WHERE run_id = ?`).all(targetRunId)
      : db.prepare(evalSelectSql).all();

    const evalsByConfig = new Map<string, SoloTierEval[]>();
    for (const raw of evalRowsRaw) {
      const parsed = v.safeParse(EvalRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      const entry: SoloTierEval = {
        agentTier: r.agent_tier,
        numGames: r.num_games,
        winRate: r.win_rate,
        avgTurns: r.avg_turns,
        avgProgressNorm: r.avg_progress_norm,
        zeroExitRate: r.zero_exit_rate,
        pureRotaryRate: r.pure_rotary_rate,
        stallRotaryRate: r.stall_rotary_rate,
        uniqueCoordRatio: r.unique_coord_ratio,
        charmCmdPickRate: r.charm_cmd_pick_rate,
        charmCmdOfferRate: r.charm_cmd_offer_rate,
        sanctuaryUseRate: r.sanctuary_use_rate,
        clutchRate: r.clutch_rate,
        walkingDeadFrac: r.walking_dead_frac,
        avgQGap: r.avg_q_gap,
        avgMaxNoProgress: r.avg_max_no_progress,
        minPowerPickRate: r.min_power_pick_rate,
        defeatReasons: parseNumberMap(r.defeat_reasons_json),
        powerOffered: parseNumberArray(r.power_offered_json),
        powerPicked: parseNumberArray(r.power_picked_json),
        modeMetrics: parseNumberMap(r.mode_metrics_json),
      };
      const list = evalsByConfig.get(r.config_id);
      if (list) list.push(entry);
      else evalsByConfig.set(r.config_id, [entry]);
    }

    const configs: SoloConfigEntry[] = [];
    for (const raw of scoreRowsRaw) {
      const parsed = v.safeParse(ConfigScoreRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      const tiers = sortSoloTiers(evalsByConfig.get(r.config_id) ?? []);
      configs.push({
        configId: r.config_id,
        archetype: r.archetype,
        label: r.label,
        isControl: r.is_control !== 0,
        commonAxes: extractCommonSoloChips(parseJsonSafe(r.config_json)),
        score: {
          total: r.total,
          sk: r.sk,
          dr: r.dr,
          tn: r.tn,
          ae: r.ae,
          sf: r.sf,
          mn: r.mn,
          passPhase0: r.pass_phase0 !== 0,
          notes: r.notes,
        },
        tiers,
      });
    }

    const ablationsRaw = targetRunId
      ? db
          .prepare(
            `SELECT base_config_id, ablation_config_id, ablation_kind,
                    win_rate_delta, progress_delta, policy_jsd, num_seeds
             FROM solo_ablations
             WHERE run_id = ?
             ORDER BY policy_jsd DESC`,
          )
          .all(targetRunId)
      : db
          .prepare(
            `SELECT base_config_id, ablation_config_id, ablation_kind,
                    win_rate_delta, progress_delta, policy_jsd, num_seeds
             FROM solo_ablations
             ORDER BY policy_jsd DESC`,
          )
          .all();

    const ablations: SoloAblationEntry[] = [];
    for (const raw of ablationsRaw) {
      const parsed = v.safeParse(AblationRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      ablations.push({
        baseConfigId: r.base_config_id,
        ablationConfigId: r.ablation_config_id,
        ablationKind: r.ablation_kind,
        winRateDelta: r.win_rate_delta,
        progressDelta: r.progress_delta,
        policyJsd: r.policy_jsd,
        numSeeds: r.num_seeds,
      });
    }

    const payload: SoloDatasetPayload = {
      ready: configs.length > 0,
      dataset: chosen,
      availableDatasets: available,
      datasetLabels,
      sourceFile: filename,
      updatedAt: st ? new Date(st.mtimeMs).toISOString() : null,
      run,
      configs,
      ablations,
      audienceStudyLabel: audienceOverlay.studyLabel,
      audienceByArchetype: audienceOverlay.byArchetype,
      audienceByVariant: audienceOverlay.byVariant,
      audienceCalibration: audienceOverlay.calibration,
      convergenceByArchetype: convergenceRes.byArchetype,
      rulesReport: rulesReportRes.report,
    };

    soloCache.set(cacheKey, { fingerprint: fp, payload });
    return payload;
  } finally {
    db.close();
  }
}

export function loadSoloDatasetFromDir(
  soloDir: string,
  requested?: SoloDatasetKey | null,
): SoloDatasetPayload {
  return loadSoloDatasetFromDirs([soloDir], requested, []);
}

export function loadSoloDataset(requested?: SoloDatasetKey | null): SoloDatasetPayload {
  const studyFile = getSoloBggStudyFile();
  return loadSoloDatasetFromDirs([getDataDir(), getSoloDataDir()], requested, [
    path.join(getDataDir(), 'audience', 'solo-cqr-v3-calibration.json'),
    path.join(getDataDir(), 'audience', 'solo-cqr-v2-calibration.json'),
    path.join(getDataDir(), 'audience', 'solo_phase15_bgg_study.json'),
    studyFile,
    path.join(getDataDir(), 'audience', 'solo_bgg_dual_process_study.json'),
    path.join(path.dirname(studyFile), 'solo_bgg_dual_process_study.json'),
  ]);
}
