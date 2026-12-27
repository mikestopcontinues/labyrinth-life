import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  buildStratifiedHumanCalibrationPool,
  type CalibrationPoolDocument,
  computeHumanPpiCalibrationSummary,
  type HumanRoleRatingsStore,
  removeHumanRoleRating,
  selectSessionDeckForRater,
  upsertHumanRoleRating,
} from './humanRoleRaterCalibration';

function buildFixturePool() {
  const registers = [
    'highbrow_intellectual_wit',
    'wry_institutional_civic_satire',
    'aspirational_human_warmth',
    'sly_and_mischievous',
    'transgressive_adult_boundary',
    'absurdist_mythic_play',
    'deadpan_meta_restraint',
  ] as const;
  const worldLayers = [
    'universal_human_mosaic',
    'diegetic_labyrinth_lore',
    'life_navigation_metaphor',
  ] as const;
  const ontologies = [
    'human_vocational_aspirational',
    'human_relational_persona',
    'mythic_creature_or_oddity',
  ] as const;

  const sampleFlats = [
    'minotaur jackson',
    'a kiss-stealing second grader',
    "the orgy's notary public",
    'the quiet life of the party',
    'the maze pope',
    'one really determined mailman',
    'a monk smuggling doubts into sermons',
    'a stealthy philosopher',
    'a first-class stowaway',
    'the keyhole correspondent',
    'holder of the missionary position',
    'the dodecadent ascetic',
    'unlisted bailiff of fluke parish',
    'a soulmate with an hourly rate',
  ];

  const cands = Array.from({ length: 60 }, (_, idx) => {
    const flat =
      idx < sampleFlats.length ? sampleFlats[idx]! : `candidate archetype number ${String(idx)}`;
    const cardId = `base-${String((idx % 40) + 1).padStart(3, '0')}`;
    const isLowAnchor = flat === 'a stealthy philosopher';
    return {
      cardId,
      powers: ['curiosity', 'stealth'] as const,
      flatName: flat,
      printName: flat,
      isCanonicalOriginal: idx < 8,
      isWorkingBaselineActive: idx < 20,
      isBottom15Slot: idx >= 8 && idx < 18,
      ontology: flat === 'minotaur jackson' ? 'mythic_creature_or_oddity' : ontologies[idx % 3]!,
      worldLayer: flat === 'the maze pope' ? 'diegetic_labyrinth_lore' : worldLayers[idx % 3]!,
      register:
        flat === 'a kiss-stealing second grader'
          ? 'sly_and_mischievous'
          : flat === "the orgy's notary public"
            ? 'transgressive_adult_boundary'
            : flat === 'the quiet life of the party'
              ? 'deadpan_meta_restraint'
              : flat === 'one really determined mailman'
                ? 'aspirational_human_warmth'
                : registers[idx % registers.length]!,
      modelComposite100: isLowAnchor ? 22 : 68 + ((idx * 7) % 26),
      plackettLuceLogWorth: ((idx % 5) - 2) * 0.6,
      raw10: {
        grok: 6 + (idx % 4),
        fable: 7 + (idx % 3),
        astra: 8 - (idx % 3),
        carbon: 7,
        decision2: 7.2,
      },
    };
  });

  return buildStratifiedHumanCalibrationPool(cands, 48);
}

describe('humanRoleRaterCalibration (BIBD Session Selector & Multi-Rater PPI++)', () => {
  it('builds a stratified pool with shared scale anchors and rotates BIBD sessions across named raters without within-person repeats', () => {
    const poolDoc = buildFixturePool();
    expect(poolDoc.totalPoolSize).toBe(48);
    expect(poolDoc.defaultSessionSize).toBe(48);
    expect(poolDoc.sharedAnchorCount).toBeGreaterThanOrEqual(6);

    let store: HumanRoleRatingsStore = {
      version: 1,
      updatedAt: '2026-12-22T15:00:00.000Z',
      ratings: [],
    };

    const fullDefaultDeck = selectSessionDeckForRater({
      pool: poolDoc.roles,
      store,
      raterName: 'AlvaroFull',
    });
    expect(fullDefaultDeck.sessionRoles).toHaveLength(48);

    const mikeDeck1 = selectSessionDeckForRater({
      pool: poolDoc.roles,
      store,
      raterName: 'Mike',
      batchSize: 24,
    });
    expect(mikeDeck1.sessionRoles).toHaveLength(24);
    // All shared anchors must appear in Mike's first session
    const anchorCountInMike1 = mikeDeck1.sessionRoles.filter((r) => r.isSharedAnchor).length;
    expect(anchorCountInMike1).toBe(poolDoc.sharedAnchorCount);

    // Mike rates all 24 cards
    for (const [idx, role] of mikeDeck1.sessionRoles.entries()) {
      store = upsertHumanRoleRating(store, {
        raterName: 'Mike',
        roleKey: role.roleKey,
        cardId: role.cardId,
        flatName: role.flatName,
        rating1To5: (idx % 5) + 1,
        responseMs: 2400,
        nowIso: '2026-12-22T15:02:00.000Z',
      });
    }

    // Mike requests "+20 more" -> zero overlap with Mike's first 24!
    const mikeDeck2 = selectSessionDeckForRater({
      pool: poolDoc.roles,
      store,
      raterName: 'Mike',
      batchSize: 20,
    });
    expect(mikeDeck2.alreadyRatedByThisRaterCount).toBe(24);
    const mike1Keys = new Set(mikeDeck1.sessionRoles.map((r) => r.roleKey));
    expect(mikeDeck2.sessionRoles.some((r) => mike1Keys.has(r.roleKey))).toBe(false);

    // Second named rater ("Alvaro") gets all shared anchors PLUS prioritizes the unrated half of the pool!
    const alvaroDeck1 = selectSessionDeckForRater({
      pool: poolDoc.roles,
      store,
      raterName: 'Alvaro',
      batchSize: 24,
    });
    expect(alvaroDeck1.sessionRoles.filter((r) => r.isSharedAnchor)).toHaveLength(
      poolDoc.sharedAnchorCount,
    );
    const alvaroNonAnchors = alvaroDeck1.sessionRoles.filter((r) => !r.isSharedAnchor);
    // Because 24 of 48 roles have 0 exposure, Alvaro's non-anchors should draw heavily from the unrated roles!
    const freshForAlvaro = alvaroNonAnchors.filter((r) => !mike1Keys.has(r.roleKey)).length;
    expect(freshForAlvaro).toBeGreaterThanOrEqual(14);
  });

  it('normalizes strict vs. generous raters via shared anchors, supports backspace/undo, and surfaces sleepers & LLM false positives', () => {
    const poolDoc = buildFixturePool();
    let store: HumanRoleRatingsStore = {
      version: 1,
      updatedAt: '2026-12-22T15:00:00.000Z',
      ratings: [],
    };

    const anchors = poolDoc.roles.filter((r) => r.isSharedAnchor);
    // Generous rater ("Alice" rates anchors 4..5) vs Tough rater ("Bob" rates exact same anchors 2..3)
    for (const [idx, anc] of anchors.entries()) {
      const base = idx % 2 === 0 ? 3 : 4;
      store = upsertHumanRoleRating(store, {
        raterName: 'Alice',
        roleKey: anc.roleKey,
        cardId: anc.cardId,
        flatName: anc.flatName,
        rating1To5: Math.min(5, base + 1),
        nowIso: '2026-12-22T15:05:00.000Z',
      });
      store = upsertHumanRoleRating(store, {
        raterName: 'Bob',
        roleKey: anc.roleKey,
        cardId: anc.cardId,
        flatName: anc.flatName,
        rating1To5: Math.max(1, base - 1),
        nowIso: '2026-12-22T15:06:00.000Z',
      });
    }

    // Add a sleeper (low model score, high human 5/5) and a false positive (high model score, low human 1/5)
    const nonAnchors = poolDoc.roles.filter((r) => !r.isSharedAnchor);
    const lowModelRole = [...nonAnchors].toSorted(
      (a, b) => a.modelComposite100 - b.modelComposite100,
    )[0]!;
    const highModelRole = [...nonAnchors].toSorted(
      (a, b) => b.modelComposite100 - a.modelComposite100,
    )[0]!;

    store = upsertHumanRoleRating(store, {
      raterName: 'Alice',
      roleKey: lowModelRole.roleKey,
      cardId: lowModelRole.cardId,
      flatName: lowModelRole.flatName,
      rating1To5: 5,
    });
    store = upsertHumanRoleRating(store, {
      raterName: 'Bob',
      roleKey: highModelRole.roleKey,
      cardId: highModelRole.cardId,
      flatName: highModelRole.flatName,
      rating1To5: 1,
    });

    // Test in-place revision and undo removal
    store = upsertHumanRoleRating(store, {
      raterName: 'Bob',
      roleKey: lowModelRole.roleKey,
      cardId: lowModelRole.cardId,
      flatName: lowModelRole.flatName,
      rating1To5: 2,
    });
    store = upsertHumanRoleRating(store, {
      raterName: 'Bob',
      roleKey: lowModelRole.roleKey,
      cardId: lowModelRole.cardId,
      flatName: lowModelRole.flatName,
      rating1To5: 5,
    });

    const summary = computeHumanPpiCalibrationSummary({ pool: poolDoc.roles, store });
    expect(summary.distinctRatersCount).toBe(2);
    const alice = summary.raters.find((r) => r.raterSlug === 'alice')!;
    const bob = summary.raters.find((r) => r.raterSlug === 'bob')!;
    expect(alice.anchorOffsetVsGroup).toBeGreaterThan(0.3);
    expect(bob.anchorOffsetVsGroup).toBeLessThan(-0.3);
    expect(summary.sharedAnchorInterRaterCorrelation).toBeGreaterThan(0.95);
    expect(summary.humanLovedSleepers.some((s) => s.roleKey === lowModelRole.roleKey)).toBe(true);
    expect(
      summary.modelOverratedFalsePositives.some((f) => f.roleKey === highModelRole.roleKey),
    ).toBe(true);

    const afterUndo = removeHumanRoleRating(store, 'Bob', highModelRole.roleKey);
    expect(afterUndo.ratings).toHaveLength(store.ratings.length - 1);

    // Real 240-rating 2-human dataset verification (Mike 120 + Alvaro 120) when local LABLIFE_DATA_DIR is populated
    const dataRoot =
      process.env.LABLIFE_DATA_DIR?.trim() ||
      process.env.LLLAB_DATA_DIR?.trim() ||
      path.join(os.homedir(), '.local', 'share', 'lablife');
    const poolPath = path.join(dataRoot, 'audience', 'human-role-calibration-pool.json');
    const storePath = path.join(dataRoot, 'audience', 'human-role-ratings.json');
    if (fs.existsSync(poolPath) && fs.existsSync(storePath)) {
      const realPool = JSON.parse(fs.readFileSync(poolPath, 'utf8')) as CalibrationPoolDocument;
      const realStore = JSON.parse(fs.readFileSync(storePath, 'utf8')) as HumanRoleRatingsStore;
      const fullSummary = computeHumanPpiCalibrationSummary({
        pool: realPool.roles,
        store: realStore,
      });
      expect(fullSummary.totalRatingsCount).toBe(240);
      expect(fullSummary.mutualOverlapCount).toBe(120);
      expect(fullSummary.mutualOverlapInterRaterCorrelation).toBeGreaterThan(0.25);
      expect(fullSummary.mutualOverlapWithinAiPairwisePct).toBeGreaterThan(68);
      expect(fullSummary.deconfoundedCraftVsFamiliarity?.coldReaderCraftGapStars).toBeCloseTo(
        0.69,
        2,
      );
      expect(fullSummary.consensusClassics.length).toBeGreaterThan(0);
      expect(fullSummary.consensusAiBreakthroughs.length).toBeGreaterThan(0);
      expect(fullSummary.unanimousAiSlop.length).toBeGreaterThan(0);
      expect(fullSummary.coldReaderBlindSpots.length).toBeGreaterThan(0);
      expect(fullSummary.coldReaderSleepers.length).toBeGreaterThan(0);

      const soloSummary = computeHumanPpiCalibrationSummary({
        pool: realPool.roles,
        store: {
          version: 1,
          updatedAt: '2026-12-24T00:00:00.000Z',
          ratings: realStore.ratings.filter((r) => r.raterSlug === 'mike'),
        },
      });
      expect(soloSummary.coldReaderBlindSpots).toHaveLength(0);
      expect(soloSummary.deconfoundedCraftVsFamiliarity?.coldReaderCraftGapStars).toBeNull();
    }

    const emptySummary = computeHumanPpiCalibrationSummary({
      pool: poolDoc.roles,
      store: { version: 1, updatedAt: '2026-12-24T00:00:00.000Z', ratings: [] },
    });
    expect(emptySummary.totalRatingsCount).toBe(0);
    expect(emptySummary.deconfoundedCraftVsFamiliarity).toBeNull();
  });
});
