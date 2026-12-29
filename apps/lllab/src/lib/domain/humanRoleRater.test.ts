import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import {
  emptyHumanRoleRatingsStore,
  humanRaterCategory,
  humanSyntacticFrame,
  normalizeRaterSlug,
  selectSessionDeckForRater,
  type CalibrationPoolRole,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
} from './humanRoleRater';
import { HumanPpiCalibrationSummarySchema } from './humanRoleRaterSchemas';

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

function makeRatingEntry(
  raterName: string,
  role: CalibrationPoolRole,
  rating1To5: number,
): HumanRoleRatingEntry {
  return {
    raterName,
    raterSlug: normalizeRaterSlug(raterName),
    roleKey: role.roleKey,
    cardId: role.cardId,
    flatName: role.flatName,
    rating1To5,
    ratedAt: '2026-12-22T00:01:00Z',
  };
}

describe('humanRoleRater client helpers, deck dealing, and summary schema', () => {
  it('normalizes rater slugs, formats syntactic frames, and handles exhausted decks cleanly', () => {
    expect(normalizeRaterSlug('  Mike D. ')).toBe('mike-d');
    expect(humanSyntacticFrame('compact_archetype_np')).toContain('Short title');
    expect(humanSyntacticFrame('unknown_custom_frame')).toBe('unknown custom frame');
    expect(humanRaterCategory('genitive_of_title')).toContain('of');
    expect(humanRaterCategory('sly_and_mischievous')).toBeTruthy();

    const pool = makeMockPool(4);
    const emptyStore = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');
    expect(emptyStore.ratings).toHaveLength(0);

    const filled: HumanRoleRatingsStore = {
      version: 1,
      updatedAt: '2026-12-22T00:05:00Z',
      ratings: pool.map((role) => makeRatingEntry('Mike', role, 4)),
    };
    const done = selectSessionDeckForRater({ pool, store: filled, raterName: 'Mike' });
    expect(done.remainingUnratedInPoolCount).toBe(0);
    expect(done.sessionRoles).toEqual([]);
  });

  it('defaults to all unrated roles in one continuous stream with all 8 shared anchors in the front third', () => {
    const pool = makeMockPool(120);
    const emptyStore = emptyHumanRoleRatingsStore('2026-12-22T00:00:00Z');

    const full = selectSessionDeckForRater({ pool, store: emptyStore, raterName: 'Alvaro' });
    expect(full.sessionRoles).toHaveLength(120);
    expect(full.alreadyRatedByThisRaterCount).toBe(0);
    expect(full.remainingUnratedInPoolCount).toBe(120);
    expect(new Set(full.sessionRoles.map((r) => r.roleKey)).size).toBe(120);

    const anchorPositions = full.sessionRoles
      .map((r, idx) => (r.isSharedAnchor ? idx : -1))
      .filter((idx) => idx >= 0);
    expect(anchorPositions).toHaveLength(8);
    expect(Math.max(...anchorPositions)).toBeLessThan(40);

    // Resuming after 45 ratings deals only the remaining 75 unrated roles
    const partialStore: HumanRoleRatingsStore = {
      version: 1,
      updatedAt: '2026-12-22T00:10:00Z',
      ratings: full.sessionRoles.slice(0, 45).map((role) => makeRatingEntry('Alvaro', role, 4)),
    };
    const resumed = selectSessionDeckForRater({ pool, store: partialStore, raterName: 'Alvaro' });
    expect(resumed.alreadyRatedByThisRaterCount).toBe(45);
    expect(resumed.remainingUnratedInPoolCount).toBe(75);
    expect(resumed.sessionRoles).toHaveLength(75);
    const doneSet = new Set(full.sessionRoles.slice(0, 45).map((r) => r.roleKey));
    expect(resumed.sessionRoles.every((r) => !doneSet.has(r.roleKey))).toBe(true);

    // Explicit batchSize still works when requested
    const batch = selectSessionDeckForRater({
      pool,
      store: partialStore,
      raterName: 'Guest',
      batchSize: 20,
    });
    expect(batch.sessionRoles).toHaveLength(20);
    expect(batch.sessionRoles.filter((r) => r.isSharedAnchor)).toHaveLength(8);
  });

  it('validates Rust-served HumanPpiCalibrationSummarySchema payloads', () => {
    const parsed = v.parse(HumanPpiCalibrationSummarySchema, {
      totalRatingsCount: 24,
      distinctRatersCount: 2,
      distinctRolesRatedCount: 12,
      sharedAnchorInterRaterCorrelation: 0.72,
      mutualOverlapCount: 12,
      mutualOverlapInterRaterCorrelation: 0.74,
      mutualOverlapWithinAiPairwisePct: 68.5,
      overallHumanModelPairwiseConcordancePct: 71.2,
      raters: [
        {
          raterSlug: 'mike',
          raterName: 'Mike',
          ratingsCount: 12,
          meanRating1To5: 3.6,
          sdRating1To5: 1.1,
          anchorOffsetVsGroup: 0.1,
          modelPairwiseAgreementPct: 70.0,
          favoriteTone: 'sly_and_mischievous',
          lastRatedAt: '2026-12-24T01:00:00Z',
        },
      ],
      ppiByRegister: [
        {
          category: 'sly_and_mischievous',
          humanSampleCount: 4,
          meanNormalizedHuman1To5: 4.1,
          meanModelImplied1To5: 3.5,
          ppiResidualHumanMinusModel: 0.6,
          halfWidth95: 0.3,
        },
      ],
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
    });
    expect(parsed.distinctRatersCount).toBe(2);
    expect(parsed.raters[0]?.raterSlug).toBe('mike');
  });
});
