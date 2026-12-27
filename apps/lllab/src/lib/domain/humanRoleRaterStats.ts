import {
  computeConsensusCraftBreakdown,
  type ConsensusMatrixItem,
  type DeconfoundedCraftSummary,
} from './humanRoleRaterConsensus';
import {
  RATER_ONTOLOGIES,
  RATER_REGISTERS,
  RATER_SYNTACTIC_FRAMES,
  RATER_WORLD_LAYERS,
  type CalibrationPoolRole,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
} from './humanRoleRaterSchemas';

export type { ConsensusMatrixItem, DeconfoundedCraftSummary };

const round2 = (x: number): number => Math.round(x * 100) / 100;
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const mean = (xs: readonly number[]): number =>
  xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length;

export interface RaterProfileSummary {
  readonly raterSlug: string;
  readonly raterName: string;
  readonly ratingsCount: number;
  readonly meanRating1To5: number;
  readonly sdRating1To5: number;
  readonly anchorOffsetVsGroup: number;
  readonly modelPairwiseAgreementPct: number;
  readonly favoriteTone: string | null;
  readonly lastRatedAt: string;
}

export interface CategoryPpiShift {
  readonly category: string;
  readonly humanSampleCount: number;
  readonly meanNormalizedHuman1To5: number;
  readonly meanModelImplied1To5: number;
  readonly ppiResidualHumanMinusModel: number;
  readonly halfWidth95: number;
}

export interface RoleDisagreementItem {
  readonly roleKey: string;
  readonly cardId: string;
  readonly powers: readonly [string, string];
  readonly flatName: string;
  readonly humanMean1To5: number;
  readonly modelComposite100: number;
  readonly raterCount: number;
}

export interface HumanPpiCalibrationSummary {
  readonly totalRatingsCount: number;
  readonly distinctRatersCount: number;
  readonly distinctRolesRatedCount: number;
  readonly sharedAnchorInterRaterCorrelation: number | null;
  readonly mutualOverlapCount: number;
  readonly mutualOverlapInterRaterCorrelation: number | null;
  readonly mutualOverlapWithinAiPairwisePct: number | null;
  readonly overallHumanModelPairwiseConcordancePct: number | null;
  readonly raters: readonly RaterProfileSummary[];
  readonly ppiByRegister: readonly CategoryPpiShift[];
  readonly ppiByOntology: readonly CategoryPpiShift[];
  readonly ppiByWorldLayer: readonly CategoryPpiShift[];
  readonly ppiBySyntacticFrame: readonly CategoryPpiShift[];
  readonly humanLovedSleepers: readonly RoleDisagreementItem[];
  readonly modelOverratedFalsePositives: readonly RoleDisagreementItem[];
  readonly deconfoundedCraftVsFamiliarity: DeconfoundedCraftSummary | null;
  readonly consensusClassics: readonly ConsensusMatrixItem[];
  readonly consensusAiBreakthroughs: readonly ConsensusMatrixItem[];
  readonly unanimousAiSlop: readonly ConsensusMatrixItem[];
  readonly coldReaderBlindSpots: readonly ConsensusMatrixItem[];
  readonly coldReaderSleepers: readonly ConsensusMatrixItem[];
}

/**
 * Maps `modelComposite100` (`[0, 100]`) onto the equivalent `1..5` human liking scale (`[1.15, 4.85]`)
 * so `PPI++` residuals `Delta = y_human_aligned - y_hat_LLM` are directly interpretable in `1–5` units.
 */
export function mapModelComposite100To1To5(composite100: number): number {
  return round4(clamp(1.15 + 3.7 * clamp((composite100 - 25) / 68, 0, 1), 1.0, 5.0));
}

function pearsonCorr(xs: readonly number[], ys: readonly number[]): number | null {
  if (xs.length < 4 || xs.length !== ys.length) return null;
  const mx = mean(xs);
  const my = mean(ys);
  let num = 0;
  let dx = 0;
  let dy = 0;
  for (let i = 0; i < xs.length; i++) {
    const u = xs[i]! - mx;
    const w = ys[i]! - my;
    num += u * w;
    dx += u * u;
    dy += w * w;
  }
  return dx > 1e-6 && dy > 1e-6 ? round4(num / Math.sqrt(dx * dy)) : null;
}

/**
 * Computes multi-rater anchor-aligned scale calibration + Prediction-Powered Inference (`PPI++`)
 * bias rectifiers across Comedy Tone, Who You Play, World & Setting, and Syntactic Shape,
 * plus top human-loved sleepers and model-overrated false positives.
 */
export function computeHumanPpiCalibrationSummary(params: {
  readonly pool: readonly CalibrationPoolRole[];
  readonly store: HumanRoleRatingsStore;
}): HumanPpiCalibrationSummary {
  const poolByKey = new Map(params.pool.map((p) => [p.roleKey, p]));
  const validRatings = params.store.ratings.filter((r) => poolByKey.has(r.roleKey));

  if (validRatings.length === 0) {
    return {
      totalRatingsCount: 0,
      distinctRatersCount: 0,
      distinctRolesRatedCount: 0,
      sharedAnchorInterRaterCorrelation: null,
      mutualOverlapCount: 0,
      mutualOverlapInterRaterCorrelation: null,
      mutualOverlapWithinAiPairwisePct: null,
      overallHumanModelPairwiseConcordancePct: null,
      raters: [],
      ppiByRegister: [],
      ppiByOntology: [],
      ppiByWorldLayer: [],
      ppiBySyntacticFrame: [],
      humanLovedSleepers: [],
      modelOverratedFalsePositives: [],
      deconfoundedCraftVsFamiliarity: null,
      consensusClassics: [],
      consensusAiBreakthroughs: [],
      unanimousAiSlop: [],
      coldReaderBlindSpots: [],
      coldReaderSleepers: [],
    };
  }

  const byRater = new Map<string, HumanRoleRatingEntry[]>();
  const rawByRoleAndRater = new Map<string, Map<string, number>>();
  for (const r of validRatings) {
    const arr = byRater.get(r.raterSlug) ?? [];
    arr.push(r);
    byRater.set(r.raterSlug, arr);

    const roleMap = rawByRoleAndRater.get(r.roleKey) ?? new Map<string, number>();
    roleMap.set(r.raterSlug, r.rating1To5);
    rawByRoleAndRater.set(r.roleKey, roleMap);
  }

  const mutualRoleKeys = [...rawByRoleAndRater.entries()]
    .filter(([, m]) => m.size >= 2)
    .map(([rk]) => rk);

  // Adaptive scale-alignment reference set:
  // - When raters share >= 16 mutually rated items (e.g. full 120-card passes), align leniency
  //   across ALL mutually rated items so an 8-card anchor subset never biases global offsets.
  // - When raters only did short BIBD subsets (< 16 mutual items), align on the shared anchors.
  const useFullMutualAlignment = mutualRoleKeys.length >= 16;
  const alignmentGroupMean = new Map<string, number>();
  for (const [rk, m] of rawByRoleAndRater.entries()) {
    const item = poolByKey.get(rk);
    if (!item) continue;
    if (useFullMutualAlignment ? m.size >= 2 : item.isSharedAnchor) {
      alignmentGroupMean.set(rk, mean([...m.values()]));
    }
  }

  // Empirical-Bayes shrunk rater intercept offset (`shrink = n_ref / (n_ref + 3)`)
  const raterOffset = new Map<string, number>();
  for (const [slug, list] of byRater.entries()) {
    const diffs: number[] = [];
    for (const r of list) {
      const gm = alignmentGroupMean.get(r.roleKey);
      if (gm !== undefined) diffs.push(r.rating1To5 - gm);
    }
    const shrink = diffs.length / (diffs.length + 3);
    raterOffset.set(slug, diffs.length > 0 ? round4(shrink * mean(diffs)) : 0);
  }

  const raters: RaterProfileSummary[] = [...byRater.entries()]
    .map(([slug, list]) => {
      const latest = list.toSorted((a, b) => b.ratedAt.localeCompare(a.ratedAt))[0]!;
      const vals = list.map((x) => x.rating1To5);
      const m = mean(vals);
      const sd =
        vals.length > 1
          ? Math.sqrt(vals.reduce((acc, val) => acc + (val - m) ** 2, 0) / (vals.length - 1))
          : 0;

      let pwWin = 0;
      let pwTot = 0;
      for (let i = 0; i < list.length; i++) {
        for (let j = i + 1; j < list.length; j++) {
          const ri = list[i]!;
          const rj = list[j]!;
          if (ri.rating1To5 === rj.rating1To5) continue;
          const mi = poolByKey.get(ri.roleKey)!.modelComposite100;
          const mj = poolByKey.get(rj.roleKey)!.modelComposite100;
          if (mi === mj) continue;
          pwTot++;
          if ((ri.rating1To5 - rj.rating1To5) * (mi - mj) > 0) pwWin++;
        }
      }

      const byTone = new Map<string, number[]>();
      for (const r of list) {
        const reg = poolByKey.get(r.roleKey)!.register;
        const arr = byTone.get(reg) ?? [];
        arr.push(r.rating1To5);
        byTone.set(reg, arr);
      }
      const favTone =
        [...byTone.entries()]
          .filter(([, xs]) => xs.length >= 2)
          .toSorted((a, b) => mean(b[1]) - mean(a[1]))[0]?.[0] ?? null;

      return {
        raterSlug: slug,
        raterName: latest.raterName,
        ratingsCount: list.length,
        meanRating1To5: round2(m),
        sdRating1To5: round2(sd),
        anchorOffsetVsGroup: round2(raterOffset.get(slug) ?? 0),
        modelPairwiseAgreementPct: pwTot > 0 ? round2((pwWin / pwTot) * 100) : 50,
        favoriteTone: favTone,
        lastRatedAt: latest.ratedAt,
      };
    })
    .toSorted(
      (a, b) => b.ratingsCount - a.ratingsCount || b.lastRatedAt.localeCompare(a.lastRatedAt),
    );

  // Inter-rater correlations: (a) 8 shared anchors, and (b) all mutually rated items + within-AI pairwise concordance
  let sharedAnchorCorr: number | null = null;
  let mutualOverlapCorr: number | null = null;
  let mutualWithinAiPairwisePct: number | null = null;
  if (byRater.size >= 2) {
    const ancX: number[] = [];
    const ancY: number[] = [];
    const mutX: number[] = [];
    const mutY: number[] = [];
    const aiX: number[] = [];
    const aiY: number[] = [];
    const slugs = [...byRater.keys()];
    for (let a = 0; a < slugs.length; a++) {
      for (let b = a + 1; b < slugs.length; b++) {
        const sA = slugs[a]!;
        const sB = slugs[b]!;
        const mapA = new Map(byRater.get(sA)!.map((r) => [r.roleKey, r.rating1To5]));
        const mapB = new Map(byRater.get(sB)!.map((r) => [r.roleKey, r.rating1To5]));
        for (const [rk, va] of mapA.entries()) {
          const vb = mapB.get(rk);
          if (vb === undefined) continue;
          const item = poolByKey.get(rk);
          if (!item) continue;
          const adjA = va - (raterOffset.get(sA) ?? 0);
          const adjB = vb - (raterOffset.get(sB) ?? 0);
          mutX.push(adjA);
          mutY.push(adjB);
          if (item.isSharedAnchor) {
            ancX.push(adjA);
            ancY.push(adjB);
          }
          if (!item.isCanonicalOriginal) {
            aiX.push(va);
            aiY.push(vb);
          }
        }
      }
    }
    sharedAnchorCorr = pearsonCorr(ancX, ancY);
    mutualOverlapCorr = pearsonCorr(mutX, mutY);
    if (aiX.length >= 6) {
      let aiOk = 0;
      let aiTot = 0;
      for (let i = 0; i < aiX.length; i++) {
        for (let j = i + 1; j < aiX.length; j++) {
          const dA = aiX[i]! - aiX[j]!;
          const dB = aiY[i]! - aiY[j]!;
          if (dA === 0 || dB === 0) continue;
          aiTot++;
          if (dA * dB > 0) aiOk++;
        }
      }
      if (aiTot > 0) mutualWithinAiPairwisePct = round2((100 * aiOk) / aiTot);
    }
  }

  const alignedByRole = new Map<string, number[]>();
  for (const r of validRatings) {
    const aligned = clamp(r.rating1To5 - (raterOffset.get(r.raterSlug) ?? 0), 1, 5);
    const arr = alignedByRole.get(r.roleKey) ?? [];
    arr.push(aligned);
    alignedByRole.set(r.roleKey, arr);
  }

  const ratedEntries = [...alignedByRole.entries()].map(([rk, xs]) => ({
    role: poolByKey.get(rk)!,
    humanMean: mean(xs),
    n: xs.length,
  }));

  let gWin = 0;
  let gTot = 0;
  for (let i = 0; i < ratedEntries.length; i++) {
    for (let j = i + 1; j < ratedEntries.length; j++) {
      const a = ratedEntries[i]!;
      const b = ratedEntries[j]!;
      if (Math.abs(a.humanMean - b.humanMean) < 0.25) continue;
      if (a.role.modelComposite100 === b.role.modelComposite100) continue;
      gTot++;
      if ((a.humanMean - b.humanMean) * (a.role.modelComposite100 - b.role.modelComposite100) > 0) {
        gWin++;
      }
    }
  }

  const buildCategoryPpi = (
    keys: readonly string[],
    pickKey: (p: CalibrationPoolRole) => string,
  ): CategoryPpiShift[] => {
    const allKeys = [...new Set([...keys, ...params.pool.map(pickKey)])];
    return allKeys
      .map((cat) => {
        const obs: { h: number; m: number; diff: number }[] = [];
        for (const r of validRatings) {
          const item = poolByKey.get(r.roleKey)!;
          if (pickKey(item) !== cat) continue;
          const h = clamp(r.rating1To5 - (raterOffset.get(r.raterSlug) ?? 0), 1, 5);
          const m = mapModelComposite100To1To5(item.modelComposite100);
          obs.push({ h, m, diff: h - m });
        }
        if (obs.length === 0) {
          return {
            category: cat,
            humanSampleCount: 0,
            meanNormalizedHuman1To5: 0,
            meanModelImplied1To5: 0,
            ppiResidualHumanMinusModel: 0,
            halfWidth95: 0,
          };
        }
        const mDiff = mean(obs.map((o) => o.diff));
        const sdDiff =
          obs.length > 1
            ? Math.sqrt(obs.reduce((acc, o) => acc + (o.diff - mDiff) ** 2, 0) / (obs.length - 1))
            : 0.75;
        const shrunkDiff = (obs.length / (obs.length + 2)) * mDiff;
        const hw95 = 1.96 * (sdDiff / Math.sqrt(obs.length));
        return {
          category: cat,
          humanSampleCount: obs.length,
          meanNormalizedHuman1To5: round2(mean(obs.map((o) => o.h))),
          meanModelImplied1To5: round2(mean(obs.map((o) => o.m))),
          ppiResidualHumanMinusModel: round2(shrunkDiff),
          halfWidth95: round2(hw95),
        };
      })
      .filter((x) => x.humanSampleCount > 0)
      .toSorted((a, b) => b.ppiResidualHumanMinusModel - a.ppiResidualHumanMinusModel);
  };

  const sleepers: RoleDisagreementItem[] = ratedEntries
    .filter(
      (e) =>
        e.humanMean >= 3.9 &&
        e.humanMean - mapModelComposite100To1To5(e.role.modelComposite100) >= 0.55,
    )
    .toSorted(
      (a, b) =>
        b.humanMean -
        mapModelComposite100To1To5(b.role.modelComposite100) -
        (a.humanMean - mapModelComposite100To1To5(a.role.modelComposite100)),
    )
    .slice(0, 8)
    .map((e) => ({
      roleKey: e.role.roleKey,
      cardId: e.role.cardId,
      powers: e.role.powers,
      flatName: e.role.flatName,
      humanMean1To5: round2(e.humanMean),
      modelComposite100: e.role.modelComposite100,
      raterCount: e.n,
    }));

  const falsePositives: RoleDisagreementItem[] = ratedEntries
    .filter(
      (e) =>
        e.humanMean <= 2.6 &&
        mapModelComposite100To1To5(e.role.modelComposite100) - e.humanMean >= 0.65,
    )
    .toSorted(
      (a, b) =>
        mapModelComposite100To1To5(b.role.modelComposite100) -
        b.humanMean -
        (mapModelComposite100To1To5(a.role.modelComposite100) - a.humanMean),
    )
    .slice(0, 8)
    .map((e) => ({
      roleKey: e.role.roleKey,
      cardId: e.role.cardId,
      powers: e.role.powers,
      flatName: e.role.flatName,
      humanMean1To5: round2(e.humanMean),
      modelComposite100: e.role.modelComposite100,
      raterCount: e.n,
    }));

  const consensus = computeConsensusCraftBreakdown({
    pool: params.pool,
    poolByKey,
    byRater,
    orderedRaterSlugs: raters.map((r) => r.raterSlug),
    rawByRoleAndRater,
    mutualRoleKeys,
  });

  return {
    totalRatingsCount: validRatings.length,
    distinctRatersCount: byRater.size,
    distinctRolesRatedCount: alignedByRole.size,
    sharedAnchorInterRaterCorrelation: sharedAnchorCorr,
    mutualOverlapCount: mutualRoleKeys.length,
    mutualOverlapInterRaterCorrelation: mutualOverlapCorr,
    mutualOverlapWithinAiPairwisePct: mutualWithinAiPairwisePct,
    overallHumanModelPairwiseConcordancePct: gTot > 0 ? round2((gWin / gTot) * 100) : null,
    raters,
    ppiByRegister: buildCategoryPpi(RATER_REGISTERS, (p) => p.register),
    ppiByOntology: buildCategoryPpi(RATER_ONTOLOGIES, (p) => p.ontology),
    ppiByWorldLayer: buildCategoryPpi(RATER_WORLD_LAYERS, (p) => p.worldLayer),
    ppiBySyntacticFrame: buildCategoryPpi(RATER_SYNTACTIC_FRAMES, (p) => p.syntacticFrame),
    humanLovedSleepers: sleepers,
    modelOverratedFalsePositives: falsePositives,
    ...consensus,
  };
}
