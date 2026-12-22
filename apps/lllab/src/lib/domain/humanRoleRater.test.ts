import { describe, expect, it } from 'vitest';
import {
  computeHumanPpiCalibrationSummary,
  emptyHumanRoleRatingsStore,
  normalizeRaterSlug,
  removeHumanRoleRating,
  selectSessionDeckForRater,
  upsertHumanRoleRating,
  type CalibrationPoolRole,
} from './humanRoleRater';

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
    const s1 = upsertHumanRoleRating(s0, {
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

    // Revising in place keeps length 1
    const s2 = upsertHumanRoleRating(s1, {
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

    const s3 = removeHumanRoleRating(s2, 'Mike', 'base-001::role-1');
    expect(s3.ratings).toHaveLength(0);
  });

  it('deals 36 unique cards including all 8 unrated shared anchors and respects prior exposure', () => {
    const pool = makeMockPool(50);
    let store = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');

    const first = selectSessionDeckForRater({ pool, store, raterName: 'Mike', batchSize: 36 });
    expect(first.sessionRoles).toHaveLength(36);
    expect(first.alreadyRatedByThisRaterCount).toBe(0);
    expect(first.remainingUnratedInPoolCount).toBe(50);
    const anchorCount = first.sessionRoles.filter((r) => r.isSharedAnchor).length;
    expect(anchorCount).toBe(8);
    expect(new Set(first.sessionRoles.map((r) => r.roleKey)).size).toBe(36);

    // Record Mike's 36 ratings and deal +20 continuation -> remaining 14 unrated roles
    for (const role of first.sessionRoles) {
      store = upsertHumanRoleRating(store, {
        raterName: 'Mike',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: 4,
      });
    }
    const next20 = selectSessionDeckForRater({ pool, store, raterName: 'Mike', batchSize: 20 });
    expect(next20.alreadyRatedByThisRaterCount).toBe(36);
    expect(next20.remainingUnratedInPoolCount).toBe(14);
    expect(next20.sessionRoles).toHaveLength(14);
    const prevSet = new Set(first.sessionRoles.map((r) => r.roleKey));
    expect(next20.sessionRoles.every((r) => !prevSet.has(r.roleKey))).toBe(true);

    // Second rater still receives all 8 shared anchors and prefers unexposed roles
    const alvaro = selectSessionDeckForRater({ pool, store, raterName: 'Alvaro', batchSize: 36 });
    expect(alvaro.sessionRoles.filter((r) => r.isSharedAnchor)).toHaveLength(8);
    const unexposedCount = alvaro.sessionRoles.filter((r) => !prevSet.has(r.roleKey)).length;
    expect(unexposedCount).toBe(14);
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
        store = upsertHumanRoleRating(store, {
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
});
