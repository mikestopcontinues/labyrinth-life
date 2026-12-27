import type { CalibrationPoolRole, HumanRoleRatingEntry } from './humanRoleRaterSchemas';

const round2 = (x: number): number => Math.round(x * 100) / 100;
const mean = (xs: readonly number[]): number =>
  xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length;

export interface ConsensusMatrixItem {
  readonly roleKey: string;
  readonly cardId: string;
  readonly powers: readonly [string, string];
  readonly flatName: string;
  readonly isCanonicalOriginal: boolean;
  readonly register: string;
  readonly raterScores: Readonly<Record<string, number>>;
  readonly humanMean1To5: number;
  readonly blend6040Score1To5: number;
  readonly modelComposite100: number;
}

export interface DeconfoundedCraftSummary {
  readonly canonicalCount: number;
  readonly syntheticCount: number;
  readonly authorRaterSlug: string | null;
  readonly coldReaderSlug: string | null;
  readonly authorCanonicalMean1To5: number | null;
  readonly authorSyntheticMean1To5: number | null;
  readonly coldReaderCanonicalMean1To5: number | null;
  readonly coldReaderSyntheticMean1To5: number | null;
  readonly coldReaderCraftGapStars: number | null;
  readonly creatorFamiliarityGapStars: number | null;
  readonly canonicalModelMean100: number;
  readonly syntheticModelMean100: number;
  readonly modelSelfPreferencePts: number;
}

export interface ConsensusCraftBreakdown {
  readonly deconfoundedCraftVsFamiliarity: DeconfoundedCraftSummary;
  readonly consensusClassics: readonly ConsensusMatrixItem[];
  readonly consensusAiBreakthroughs: readonly ConsensusMatrixItem[];
  readonly unanimousAiSlop: readonly ConsensusMatrixItem[];
  readonly coldReaderBlindSpots: readonly ConsensusMatrixItem[];
  readonly coldReaderSleepers: readonly ConsensusMatrixItem[];
}

/**
 * Computes De-confounded Craft vs. Creator Familiarity and the 5 multi-rater consensus matrix
 * buckets (`consensusClassics`, `consensusAiBreakthroughs`, `unanimousAiSlop`,
 * `coldReaderBlindSpots`, `coldReaderSleepers`).
 */
export function computeConsensusCraftBreakdown(params: {
  readonly pool: readonly CalibrationPoolRole[];
  readonly poolByKey: ReadonlyMap<string, CalibrationPoolRole>;
  readonly byRater: ReadonlyMap<string, readonly HumanRoleRatingEntry[]>;
  readonly orderedRaterSlugs: readonly string[];
  readonly rawByRoleAndRater: ReadonlyMap<string, ReadonlyMap<string, number>>;
  readonly mutualRoleKeys: readonly string[];
}): ConsensusCraftBreakdown {
  const { pool, poolByKey, byRater, orderedRaterSlugs, rawByRoleAndRater, mutualRoleKeys } = params;

  const canonPool = pool.filter((p) => p.isCanonicalOriginal);
  const synthPool = pool.filter((p) => !p.isCanonicalOriginal);
  const canonModelMean =
    canonPool.length > 0 ? round2(mean(canonPool.map((p) => p.modelComposite100))) : 0;
  const synthModelMean =
    synthPool.length > 0 ? round2(mean(synthPool.map((p) => p.modelComposite100))) : 0;

  const authorSlug = byRater.has('mike') ? 'mike' : (orderedRaterSlugs[0] ?? null);
  const coldSlug = orderedRaterSlugs.find((slug) => slug !== authorSlug) ?? null;

  const meanForRaterSubset = (slug: string | null, isCanon: boolean): number | null => {
    if (!slug) return null;
    const list = (byRater.get(slug) ?? []).filter(
      (r) => poolByKey.get(r.roleKey)?.isCanonicalOriginal === isCanon,
    );
    return list.length > 0 ? round2(mean(list.map((r) => r.rating1To5))) : null;
  };

  const authCanon = meanForRaterSubset(authorSlug, true);
  const authSynth = meanForRaterSubset(authorSlug, false);
  const coldCanon = meanForRaterSubset(coldSlug, true);
  const coldSynth = meanForRaterSubset(coldSlug, false);
  const coldCraftGap =
    coldCanon !== null && coldSynth !== null ? round2(coldCanon - coldSynth) : null;
  const authGap = authCanon !== null && authSynth !== null ? round2(authCanon - authSynth) : null;
  const creatorFamGap =
    authGap !== null && coldCraftGap !== null ? round2(authGap - coldCraftGap) : null;

  const deconfoundedCraftVsFamiliarity: DeconfoundedCraftSummary = {
    canonicalCount: canonPool.length,
    syntheticCount: synthPool.length,
    authorRaterSlug: authorSlug,
    coldReaderSlug: coldSlug,
    authorCanonicalMean1To5: authCanon,
    authorSyntheticMean1To5: authSynth,
    coldReaderCanonicalMean1To5: coldCanon,
    coldReaderSyntheticMean1To5: coldSynth,
    coldReaderCraftGapStars: coldCraftGap,
    creatorFamiliarityGapStars: creatorFamGap,
    canonicalModelMean100: canonModelMean,
    syntheticModelMean100: synthModelMean,
    modelSelfPreferencePts: round2(synthModelMean - canonModelMean),
  };

  const mutualMatrixItems: ConsensusMatrixItem[] = mutualRoleKeys.map((rk) => {
    const role = poolByKey.get(rk)!;
    const rMap = rawByRoleAndRater.get(rk)!;
    const scoresObj: Record<string, number> = {};
    for (const [s, ratingVal] of rMap.entries()) scoresObj[s] = ratingVal;
    const vals = [...rMap.values()];
    const aScore = authorSlug !== null ? rMap.get(authorSlug) : undefined;
    const cScore = coldSlug !== null ? rMap.get(coldSlug) : undefined;
    const blend6040 =
      aScore !== undefined && cScore !== undefined
        ? round2(0.6 * aScore + 0.4 * cScore)
        : round2(mean(vals));
    return {
      roleKey: rk,
      cardId: role.cardId,
      powers: role.powers,
      flatName: role.flatName,
      isCanonicalOriginal: role.isCanonicalOriginal,
      register: role.register,
      raterScores: scoresObj,
      humanMean1To5: round2(mean(vals)),
      blend6040Score1To5: blend6040,
      modelComposite100: role.modelComposite100,
    };
  });

  const consensusClassics = mutualMatrixItems
    .filter((x) => x.isCanonicalOriginal && x.humanMean1To5 >= 4.0)
    .toSorted(
      (a, b) => b.humanMean1To5 - a.humanMean1To5 || b.blend6040Score1To5 - a.blend6040Score1To5,
    )
    .slice(0, 12);

  const consensusAiBreakthroughs = mutualMatrixItems
    .filter(
      (x) =>
        !x.isCanonicalOriginal &&
        x.humanMean1To5 >= 3.5 &&
        Object.values(x.raterScores).every((ratingVal) => ratingVal >= 3),
    )
    .toSorted(
      (a, b) => b.humanMean1To5 - a.humanMean1To5 || b.blend6040Score1To5 - a.blend6040Score1To5,
    )
    .slice(0, 10);

  const unanimousAiSlop = mutualMatrixItems
    .filter(
      (x) =>
        !x.isCanonicalOriginal &&
        Object.values(x.raterScores).every((ratingVal) => ratingVal === 1),
    )
    .toSorted((a, b) => b.modelComposite100 - a.modelComposite100)
    .slice(0, 12);

  const coldReaderBlindSpots =
    authorSlug !== null && coldSlug !== null
      ? mutualMatrixItems
          .filter(
            (x) =>
              x.isCanonicalOriginal &&
              (x.raterScores[authorSlug] ?? 0) >= 3 &&
              (x.raterScores[coldSlug] ?? 5) <= 2,
          )
          .toSorted(
            (a, b) =>
              (a.raterScores[coldSlug] ?? 5) - (b.raterScores[coldSlug] ?? 5) ||
              (a.raterScores[authorSlug] ?? 5) - (b.raterScores[authorSlug] ?? 5),
          )
          .slice(0, 12)
      : [];

  const coldReaderSleepers =
    authorSlug !== null && coldSlug !== null
      ? mutualMatrixItems
          .filter(
            (x) => (x.raterScores[coldSlug] ?? 0) >= 4 && (x.raterScores[authorSlug] ?? 5) <= 2,
          )
          .toSorted(
            (a, b) =>
              (b.raterScores[coldSlug] ?? 0) -
              (b.raterScores[authorSlug] ?? 0) -
              ((a.raterScores[coldSlug] ?? 0) - (a.raterScores[authorSlug] ?? 0)),
          )
          .slice(0, 10)
      : [];

  return {
    deconfoundedCraftVsFamiliarity,
    consensusClassics,
    consensusAiBreakthroughs,
    unanimousAiSlop,
    coldReaderBlindSpots,
    coldReaderSleepers,
  };
}
