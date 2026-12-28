import { describe, expect, it } from 'vitest';
import { computeConsensusCraftBreakdown } from './humanRoleRaterConsensus';
import type { CalibrationPoolRole, HumanRoleRatingEntry } from './humanRoleRaterSchemas';

function makeRole(idx: number, overrides: Partial<CalibrationPoolRole> = {}): CalibrationPoolRole {
  const cardId = `base-${String(idx).padStart(3, '0')}`;
  return {
    roleKey: `${cardId}::role-${idx}`,
    cardId,
    powers: ['charm', 'wit'],
    flatName: `role-${idx}`,
    printName: `role\n${idx}`,
    isCanonicalOriginal: true,
    isWorkingBaselineActive: true,
    stratum: 'd_optimal_tone_world_frame',
    isSharedAnchor: false,
    ontology: 'human_vocational_aspirational',
    worldLayer: 'universal_human_mosaic',
    register: 'sly_and_mischievous',
    humanDomain: 'arts_media_performance',
    comedicDevice: 'lexical_blend_idiom_twist',
    syntacticFrame: 'compact_archetype_np',
    wordCount: 2,
    isPunPlaceCliche: false,
    modelComposite100: 70,
    plackettLuceLogWorth: 0,
    criticSpreadSd10: 0.3,
    ...overrides,
  };
}

function makeRating(
  raterSlug: string,
  role: CalibrationPoolRole,
  rating1To5: number,
): HumanRoleRatingEntry {
  return {
    raterSlug,
    raterName: raterSlug,
    roleKey: role.roleKey,
    cardId: role.cardId,
    flatName: role.flatName,
    rating1To5,
    ratedAt: '2026-12-27T00:00:00Z',
  };
}

describe('computeConsensusCraftBreakdown', () => {
  it('handles empty pools and zero raters cleanly with null craft gaps and empty buckets', () => {
    const res = computeConsensusCraftBreakdown({
      pool: [],
      poolByKey: new Map(),
      byRater: new Map(),
      orderedRaterSlugs: [],
      rawByRoleAndRater: new Map(),
      mutualRoleKeys: [],
    });

    expect(res.deconfoundedCraftVsFamiliarity).toEqual({
      canonicalCount: 0,
      syntheticCount: 0,
      authorRaterSlug: null,
      coldReaderSlug: null,
      authorCanonicalMean1To5: null,
      authorSyntheticMean1To5: null,
      coldReaderCanonicalMean1To5: null,
      coldReaderSyntheticMean1To5: null,
      coldReaderCraftGapStars: null,
      creatorFamiliarityGapStars: null,
      canonicalModelMean100: 0,
      syntheticModelMean100: 0,
      modelSelfPreferencePts: 0,
    });
    expect(res.consensusClassics).toEqual([]);
    expect(res.consensusAiBreakthroughs).toEqual([]);
    expect(res.unanimousAiSlop).toEqual([]);
    expect(res.coldReaderBlindSpots).toEqual([]);
    expect(res.coldReaderSleepers).toEqual([]);
  });

  it('falls back to first ordered rater when mike is absent and handles single-rater subsets', () => {
    const canon = makeRole(1, { isCanonicalOriginal: true, modelComposite100: 62 });
    const pool = [canon];
    const poolByKey = new Map([[canon.roleKey, canon]]);
    const byRater = new Map<string, readonly HumanRoleRatingEntry[]>([
      ['alice', [makeRating('alice', canon, 4)]],
    ]);
    const rawByRoleAndRater = new Map([[canon.roleKey, new Map([['alice', 4]])]]);

    const res = computeConsensusCraftBreakdown({
      pool,
      poolByKey,
      byRater,
      orderedRaterSlugs: ['alice'],
      rawByRoleAndRater,
      mutualRoleKeys: [canon.roleKey],
    });

    expect(res.deconfoundedCraftVsFamiliarity.authorRaterSlug).toBe('alice');
    expect(res.deconfoundedCraftVsFamiliarity.coldReaderSlug).toBeNull();
    expect(res.deconfoundedCraftVsFamiliarity.authorCanonicalMean1To5).toBe(4);
    expect(res.deconfoundedCraftVsFamiliarity.authorSyntheticMean1To5).toBeNull();
    expect(res.deconfoundedCraftVsFamiliarity.coldReaderCraftGapStars).toBeNull();
    expect(res.deconfoundedCraftVsFamiliarity.creatorFamiliarityGapStars).toBeNull();
    expect(res.deconfoundedCraftVsFamiliarity.syntheticModelMean100).toBe(0);
    // Single rater falls back to mean(vals) for blend6040
    expect(res.consensusClassics).toHaveLength(1);
    expect(res.consensusClassics[0]?.blend6040Score1To5).toBe(4);
    expect(res.coldReaderBlindSpots).toEqual([]);
    expect(res.coldReaderSleepers).toEqual([]);
  });

  it('exercises tie-breakers, unanimous slop sorting, blind-spot/sleeper sorting, and 3-rater missing-score fallbacks', () => {
    const c1 = makeRole(1, { isCanonicalOriginal: true, modelComposite100: 60 });
    const c2 = makeRole(2, { isCanonicalOriginal: true, modelComposite100: 65 });
    const c3 = makeRole(3, { isCanonicalOriginal: true, modelComposite100: 70 });
    const c4 = makeRole(4, { isCanonicalOriginal: true, modelComposite100: 72 });
    const s1 = makeRole(5, { isCanonicalOriginal: false, modelComposite100: 88 });
    const s2 = makeRole(6, { isCanonicalOriginal: false, modelComposite100: 85 });
    const s3 = makeRole(7, { isCanonicalOriginal: false, modelComposite100: 91 });
    const s4 = makeRole(8, { isCanonicalOriginal: false, modelComposite100: 79 });
    const s5 = makeRole(9, { isCanonicalOriginal: false, modelComposite100: 82 });
    const s6 = makeRole(10, { isCanonicalOriginal: false, modelComposite100: 66 });
    const s7 = makeRole(11, { isCanonicalOriginal: false, modelComposite100: 74 });
    const s8 = makeRole(12, { isCanonicalOriginal: false, modelComposite100: 75 });

    const pool = [c1, c2, c3, c4, s1, s2, s3, s4, s5, s6, s7, s8];
    const poolByKey = new Map(pool.map((r) => [r.roleKey, r]));

    // Raters: mike (author), alvaro (cold reader), carol (3rd rater)
    // c1 & c2 tie on humanMean=4.5, separated by blend6040 (c1: 5*0.6+4*0.4=4.6 > c2: 4*0.6+5*0.4=4.4)
    // c3 & c4 are blind spots: both cold=1, separated by author (c3: 3 vs c4: 5 -> c3 first)
    // s1 & s2 tie on breakthrough mean=4.0, separated by blend6040 (s1: 5/3 -> 4.2 > s2: 3/5 -> 3.8)
    // s3 has mean 3.5 (5 & 2) -> rejected from breakthroughs because cold=2 < 3
    // s4 & s5 are unanimous slop -> sorted by modelComposite100 desc (s5: 82 > s4: 79)
    // s6 & s7 are cold-reader sleepers: s6 (cold=5, author=1, diff=4) > s7 (cold=4, author=2, diff=2)
    // s8 is rated only by alvaro & carol (missing author score!) -> exercises `??` fallback paths
    const ratingsByRole: readonly (readonly [CalibrationPoolRole, readonly [string, number][]])[] =
      [
        [
          c1,
          [
            ['mike', 5],
            ['alvaro', 4],
          ],
        ],
        [
          c2,
          [
            ['mike', 4],
            ['alvaro', 5],
          ],
        ],
        [
          c3,
          [
            ['mike', 3],
            ['alvaro', 1],
          ],
        ],
        [
          c4,
          [
            ['mike', 5],
            ['alvaro', 1],
          ],
        ],
        [
          s1,
          [
            ['mike', 5],
            ['alvaro', 3],
          ],
        ],
        [
          s2,
          [
            ['mike', 3],
            ['alvaro', 5],
          ],
        ],
        [
          s3,
          [
            ['mike', 5],
            ['alvaro', 2],
          ],
        ],
        [
          s4,
          [
            ['mike', 1],
            ['alvaro', 1],
          ],
        ],
        [
          s5,
          [
            ['mike', 1],
            ['alvaro', 1],
          ],
        ],
        [
          s6,
          [
            ['mike', 1],
            ['alvaro', 5],
          ],
        ],
        [
          s7,
          [
            ['mike', 2],
            ['alvaro', 4],
          ],
        ],
        [
          s8,
          [
            ['alvaro', 4],
            ['carol', 4],
          ],
        ],
      ];

    const byRaterMut = new Map<string, HumanRoleRatingEntry[]>();
    const rawByRoleAndRater = new Map<string, Map<string, number>>();
    for (const [role, entries] of ratingsByRole) {
      const m = new Map<string, number>();
      for (const [slug, val] of entries) {
        m.set(slug, val);
        const list = byRaterMut.get(slug) ?? [];
        list.push(makeRating(slug, role, val));
        byRaterMut.set(slug, list);
      }
      rawByRoleAndRater.set(role.roleKey, m);
    }

    const res = computeConsensusCraftBreakdown({
      pool,
      poolByKey,
      byRater: byRaterMut,
      orderedRaterSlugs: ['mike', 'alvaro', 'carol'],
      rawByRoleAndRater,
      mutualRoleKeys: pool.map((r) => r.roleKey),
    });

    expect(res.consensusClassics.map((x) => x.roleKey)).toEqual([c1.roleKey, c2.roleKey]);
    expect(res.consensusClassics[0]?.blend6040Score1To5).toBe(4.6);
    expect(res.consensusClassics[1]?.blend6040Score1To5).toBe(4.4);

    // s8 has alvaro=4 & carol=4 (mean=4, all >=3) so it qualifies as a breakthrough with mean fallback
    expect(res.consensusAiBreakthroughs.map((x) => x.roleKey)).toEqual([
      s1.roleKey,
      s8.roleKey,
      s2.roleKey,
    ]);
    expect(res.consensusAiBreakthroughs.find((x) => x.roleKey === s3.roleKey)).toBeUndefined();

    expect(res.unanimousAiSlop.map((x) => x.roleKey)).toEqual([s5.roleKey, s4.roleKey]);
    expect(res.coldReaderBlindSpots.map((x) => x.roleKey)).toEqual([c3.roleKey, c4.roleKey]);
    expect(res.coldReaderSleepers.map((x) => x.roleKey)).toEqual([s6.roleKey, s7.roleKey]);
  });

  it('handles missing rater entry in byRater map gracefully when orderedRaterSlugs includes an unpopulated slug', () => {
    const canon = makeRole(1, { isCanonicalOriginal: true, modelComposite100: 55 });
    const res = computeConsensusCraftBreakdown({
      pool: [canon],
      poolByKey: new Map([[canon.roleKey, canon]]),
      byRater: new Map(),
      orderedRaterSlugs: ['ghost-author', 'ghost-cold'],
      rawByRoleAndRater: new Map([[canon.roleKey, new Map()]]),
      mutualRoleKeys: [canon.roleKey],
    });
    expect(res.deconfoundedCraftVsFamiliarity.authorRaterSlug).toBe('ghost-author');
    expect(res.deconfoundedCraftVsFamiliarity.coldReaderSlug).toBe('ghost-cold');
    expect(res.deconfoundedCraftVsFamiliarity.authorCanonicalMean1To5).toBeNull();
    expect(res.consensusClassics).toEqual([]);
  });
});
