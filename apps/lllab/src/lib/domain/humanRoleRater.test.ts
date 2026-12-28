import { describe, expect, it } from 'vitest';
import {
  computeHumanPpiCalibrationSummary,
  emptyHumanRoleRatingsStore,
  humanRaterCategory,
  humanSyntacticFrame,
  normalizeRaterSlug,
  removeHumanRoleRating,
  selectSessionDeckForRater,
  upsertHumanRoleRating,
  type CalibrationPoolRole,
  type HumanRoleRatingsStore,
} from './humanRoleRater';

function mustUpsert(
  store: HumanRoleRatingsStore,
  input: Parameters<typeof upsertHumanRoleRating>[1],
): HumanRoleRatingsStore {
  const res = upsertHumanRoleRating(store, input);
  expect(res.ok).toBe(true);
  if (!res.ok) {
    throw new Error(`Unexpected upsert failure: ${res.error.kind} (${res.error.message})`);
  }
  return res.value;
}

function makeMockPool(count = 48): CalibrationPoolRole[] {
  const registers = [
    'sly_and_mischievous',
    'deadpan_meta_restraint',
    'absurdist_mythic_play',
    'highbrow_intellectual_wit',
    'wry_institutional_civic_satire',
    'aspirational_human_warmth',
    'transgressive_adult_boundary',
  ] as const;
  const frames = [
    'compact_archetype_np',
    'genitive_of_title',
    'participial_or_relative_clause',
    'prepositional_trait_portrait',
  ] as const;
  const out: CalibrationPoolRole[] = [];
  for (let i = 0; i < count; i++) {
    const cardId = `base-${String(i + 1).padStart(3, '0')}`;
    const isSharedAnchor = i < 8;
    out.push({
      roleKey: `${cardId}::role-${i + 1}`,
      cardId,
      powers: ['charm', 'wit'],
      flatName: `role-${i + 1}`,
      printName: `role\n${i + 1}`,
      isCanonicalOriginal: true,
      isWorkingBaselineActive: true,
      stratum: isSharedAnchor ? 'shared_scale_anchor' : 'd_optimal_tone_world_frame',
      isSharedAnchor,
      ontology: i % 3 === 0 ? 'mythic_creature_or_oddity' : 'human_vocational_aspirational',
      worldLayer: i % 2 === 0 ? 'diegetic_labyrinth_lore' : 'universal_human_mosaic',
      register: registers[i % registers.length]!,
      humanDomain: 'arts_media_performance',
      comedicDevice: 'lexical_blend_idiom_twist',
      syntacticFrame: frames[i % frames.length]!,
      wordCount: 3,
      isPunPlaceCliche: false,
      modelComposite100: i === 0 ? 92 : i === 1 ? 30 : 45 + (i % 45),
      plackettLuceLogWorth: 0,
      criticSpreadSd10: 0.35,
    });
  }
  return out;
}

describe('humanRoleRater domain logic', () => {
  it('normalizes rater slugs and upserts/revises/removes ratings immutably', () => {
    expect(normalizeRaterSlug('  Mike D. ')).toBe('mike-d');
    const s0 = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');
    const s1 = mustUpsert(s0, {
      raterName: 'Mike',
      roleKey: 'base-001::role-1',
      cardId: 'base-001',
      flatName: 'role-1',
      rating1To5: 4,
      responseMs: 1234,
      nowIso: '2026-12-22T00:01:00Z',
    });
    expect(s0.ratings).toHaveLength(0);
    expect(s1.ratings).toHaveLength(1);
    expect(s1.ratings[0]?.rating1To5).toBe(4);
    expect(s1.ratings[0]?.responseMs).toBe(1234);

    // Revising in place keeps length 1
    const s2 = mustUpsert(s1, {
      raterName: 'mike ',
      roleKey: 'base-001::role-1',
      cardId: 'base-001',
      flatName: 'role-1',
      rating1To5: 5,
      responseMs: 800,
      nowIso: '2026-12-22T00:02:00Z',
    });
    expect(s2.ratings).toHaveLength(1);
    expect(s2.ratings[0]?.rating1To5).toBe(5);
    expect(s2.ratings[0]?.responseMs).toBe(800);

    const s3 = removeHumanRoleRating(s2, 'Mike', 'base-001::role-1');
    expect(s3.ratings).toHaveLength(0);
  });

  it('returns typed Result errors instead of throwing for invalid rater names or ratings, and sanitizes responseMs', () => {
    const store = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');
    const baseInput = {
      raterName: 'Mike',
      roleKey: 'base-001::role-1',
      cardId: 'base-001',
      flatName: 'role-1',
      rating1To5: 3,
      nowIso: '2026-12-22T00:01:00Z',
    };

    for (const badName of ['', '   ', '\t\n', '---', '!!!']) {
      const res = upsertHumanRoleRating(store, { ...baseInput, raterName: badName });
      expect(res.ok).toBe(false);
      if (!res.ok) {
        expect(res.error.kind).toBe('empty-rater-name');
        expect(res.error.message).toContain('empty');
      }
    }

    for (const badRating of [
      0,
      -3,
      6,
      99,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ]) {
      const res = upsertHumanRoleRating(store, { ...baseInput, rating1To5: badRating });
      expect(res.ok).toBe(false);
      if (!res.ok) {
        expect(res.error.kind).toBe('invalid-rating');
        if (res.error.kind === 'invalid-rating') {
          expect(Object.is(res.error.rating, badRating)).toBe(true);
        }
      }
    }

    // Non-finite responseMs is omitted rather than emitting NaN/Infinity; negative values clamp to 0
    for (const badMs of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      const next = mustUpsert(store, { ...baseInput, responseMs: badMs });
      expect(next.ratings[0]?.responseMs).toBeUndefined();
      expect('responseMs' in (next.ratings[0] ?? {})).toBe(false);
    }

    const negMs = mustUpsert(store, { ...baseInput, responseMs: -42.7 });
    expect(negMs.ratings[0]?.responseMs).toBe(0);

    expect(store.ratings).toHaveLength(0);
  });

  it('formats syntactic frames and handles empty ratings / exhausted decks cleanly', () => {
    expect(humanSyntacticFrame('compact_archetype_np')).toContain('Short title');
    expect(humanSyntacticFrame('unknown_custom_frame')).toBe('unknown custom frame');
    expect(humanRaterCategory('genitive_of_title')).toContain('of');
    expect(humanRaterCategory('sly_and_mischievous')).toBeTruthy();

    const pool = makeMockPool(4);
    const emptyStore = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');
    const emptySummary = computeHumanPpiCalibrationSummary({ pool, store: emptyStore });
    expect(emptySummary.totalRatingsCount).toBe(0);
    expect(emptySummary.deconfoundedCraftVsFamiliarity).toBeNull();

    let filled = emptyStore;
    for (const role of pool) {
      filled = mustUpsert(filled, {
        raterName: 'Mike',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: 4,
      });
    }
    const done = selectSessionDeckForRater({ pool, store: filled, raterName: 'Mike' });
    expect(done.remainingUnratedInPoolCount).toBe(0);
    expect(done.sessionRoles).toEqual([]);
  });

  it('defaults to all unrated roles in one continuous stream with all 8 shared anchors in the front third', () => {
    const pool = makeMockPool(120);
    let store = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');

    const full = selectSessionDeckForRater({ pool, store, raterName: 'Alvaro' });
    expect(full.sessionRoles).toHaveLength(120);
    expect(full.alreadyRatedByThisRaterCount).toBe(0);
    expect(full.remainingUnratedInPoolCount).toBe(120);
    expect(new Set(full.sessionRoles.map((r) => r.roleKey)).size).toBe(120);

    // Every shared scale anchor lands within the front third (first 40 cards) so partial sessions still calibrate scale
    const anchorPositions = full.sessionRoles
      .map((r, idx) => (r.isSharedAnchor ? idx : -1))
      .filter((idx) => idx >= 0);
    expect(anchorPositions).toHaveLength(8);
    expect(Math.max(...anchorPositions)).toBeLessThan(40);

    // If a rater leaves after 45 cards and returns later, they resume with only the remaining 75 unrated roles
    for (const role of full.sessionRoles.slice(0, 45)) {
      store = mustUpsert(store, {
        raterName: 'Alvaro',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: 4,
      });
    }
    const resumed = selectSessionDeckForRater({ pool, store, raterName: 'Alvaro' });
    expect(resumed.alreadyRatedByThisRaterCount).toBe(45);
    expect(resumed.remainingUnratedInPoolCount).toBe(75);
    expect(resumed.sessionRoles).toHaveLength(75);
    const doneSet = new Set(full.sessionRoles.slice(0, 45).map((r) => r.roleKey));
    expect(resumed.sessionRoles.every((r) => !doneSet.has(r.roleKey))).toBe(true);

    // Explicit batchSize still works when requested
    const batch = selectSessionDeckForRater({ pool, store, raterName: 'Guest', batchSize: 20 });
    expect(batch.sessionRoles).toHaveLength(20);
    expect(batch.sessionRoles.filter((r) => r.isSharedAnchor)).toHaveLength(8);
  });

  it('computes PPI++ calibration summary, rater roster, sleepers, and false positives', () => {
    const pool = makeMockPool(20);
    let store = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');
    // Role 0 has modelComposite100=92 (model-implied ~4.8), humans rate 1 => false positive
    // Role 1 has modelComposite100=30 (model-implied ~1.4), humans rate 5 => sleeper
    for (const [name, offset] of [
      ['Mike', 0],
      ['Alvaro', 0],
    ] as const) {
      for (let i = 0; i < 10; i++) {
        const role = pool[i]!;
        const rating =
          i === 0 ? 1 : i === 1 ? 5 : Math.min(5, Math.max(1, 3 + offset + (i % 3) - 1));
        store = mustUpsert(store, {
          raterName: name,
          roleKey: role.roleKey,
          cardId: role.cardId,
          flatName: role.flatName,
          rating1To5: rating,
          nowIso: `2026-12-22T01:0${i}:00Z`,
        });
      }
    }

    const summary = computeHumanPpiCalibrationSummary({ pool, store });
    expect(summary.totalRatingsCount).toBe(20);
    expect(summary.distinctRatersCount).toBe(2);
    expect(summary.distinctRolesRatedCount).toBe(10);
    expect(summary.raters).toHaveLength(2);
    expect(summary.ppiByRegister.length).toBeGreaterThan(0);
    expect(summary.ppiBySyntacticFrame.length).toBeGreaterThan(0);
    expect(summary.humanLovedSleepers.some((s) => s.roleKey === pool[1]!.roleKey)).toBe(true);
    expect(summary.modelOverratedFalsePositives.some((s) => s.roleKey === pool[0]!.roleKey)).toBe(
      true,
    );
  });

  it('switches to full-overlap alignment at >= 16 mutual items and computes deconfounded craft & consensus matrix', () => {
    const basePool = makeMockPool(24);
    // Split into 12 canonical originals (0..11, including 8 shared anchors) and 12 AI candidates (12..23)
    const pool: CalibrationPoolRole[] = basePool.map((r, i) => ({
      ...r,
      isCanonicalOriginal: i < 12,
      modelComposite100: i < 12 ? 60 : 84,
    }));

    let store = emptyHumanRoleRatingsStore('2026-12-24T00:00:00Z');
    // Skew the 8 shared anchors (Mike 5 vs Alvaro 2) while matching global means across all 24 items
    const mikeRatings = [
      // 0..7 anchors (canon): Mike rates high
      5, 5, 5, 5, 4, 4, 4, 3,
      // 8..11 non-anchor canon
      5, 4, 3, 2,
      // 12..23 AI candidates: consensus breakthroughs (12, 13), unanimous slop (14, 15), cold-reader sleeper (16)
      4,
      4, 1, 1, 2, 2, 2, 1, 2, 1, 2, 1,
    ];
    const alvaroRatings = [
      // 0..7 anchors (canon): Alvaro rates lower on 4..7 (blind spots) & high on 0..3 (classics)
      5, 5, 4, 4, 1, 1, 2, 2,
      // 8..11 non-anchor canon
      4, 4, 3, 3,
      // 12..23 AI candidates: agrees on breakthroughs (12, 13) & slop (14, 15), loves 16 (cold-reader sleeper)
      4,
      5, 1, 1, 5, 3, 3, 2, 3, 2, 2, 2,
    ];

    for (let i = 0; i < 24; i++) {
      const role = pool[i]!;
      store = mustUpsert(store, {
        raterName: 'Mike',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: mikeRatings[i]!,
        nowIso: `2026-12-24T01:${String(i).padStart(2, '0')}:00Z`,
      });
      store = mustUpsert(store, {
        raterName: 'Alvaro',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: alvaroRatings[i]!,
        nowIso: `2026-12-24T02:${String(i).padStart(2, '0')}:00Z`,
      });
    }

    const summary = computeHumanPpiCalibrationSummary({ pool, store });
    expect(summary.mutualOverlapCount).toBe(24);
    expect(summary.mutualOverlapInterRaterCorrelation).not.toBeNull();
    expect(summary.mutualOverlapInterRaterCorrelation!).toBeGreaterThan(0.5);
    expect(summary.mutualOverlapWithinAiPairwisePct).not.toBeNull();
    expect(summary.mutualOverlapWithinAiPairwisePct!).toBeGreaterThan(60);

    // Full-overlap alignment keeps both raters near zero offset despite the skewed 8-anchor subset
    const mikeProfile = summary.raters.find((r) => r.raterSlug === 'mike')!;
    const alvaroProfile = summary.raters.find((r) => r.raterSlug === 'alvaro')!;
    expect(Math.abs(mikeProfile.anchorOffsetVsGroup)).toBeLessThan(0.25);
    expect(Math.abs(alvaroProfile.anchorOffsetVsGroup)).toBeLessThan(0.25);

    // De-confounded craft vs familiarity & LLM self-preference
    const craft = summary.deconfoundedCraftVsFamiliarity!;
    expect(craft.canonicalCount).toBe(12);
    expect(craft.syntheticCount).toBe(12);
    expect(craft.authorRaterSlug).toBe('mike');
    expect(craft.coldReaderSlug).toBe('alvaro');
    expect(craft.coldReaderCraftGapStars!).toBeGreaterThan(0);
    expect(craft.creatorFamiliarityGapStars!).toBeGreaterThan(0);
    expect(craft.modelSelfPreferencePts).toBe(24);

    // All 5 consensus matrix buckets populated accurately
    expect(summary.consensusClassics.some((x) => x.roleKey === pool[0]!.roleKey)).toBe(true);
    expect(summary.consensusAiBreakthroughs.some((x) => x.roleKey === pool[12]!.roleKey)).toBe(
      true,
    );
    expect(summary.unanimousAiSlop.some((x) => x.roleKey === pool[14]!.roleKey)).toBe(true);
    expect(summary.coldReaderBlindSpots.some((x) => x.roleKey === pool[4]!.roleKey)).toBe(true);
    expect(summary.coldReaderSleepers.some((x) => x.roleKey === pool[16]!.roleKey)).toBe(true);
  });
});
