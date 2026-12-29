import { THEME_CATALOG } from '@lablife/contract';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import * as v from 'valibot';

const BaseRolesSchema = v.object({
  roles: v.array(
    v.object({
      id: v.string(),
      powers: v.tuple([v.string(), v.string()]),
      name: v.string(),
    }),
  ),
});

function writeJsonIfMissing(filePath: string, payload: unknown): void {
  if (existsSync(filePath)) return;
  writeFileSync(filePath, `${JSON.stringify(payload, null, 2)}\n`, 'utf8');
}

function loadBaseRoles(repoRoot: string) {
  const baseRolesPath = path.join(repoRoot, 'data/roles/base.json');
  return v.parse(BaseRolesSchema, JSON.parse(readFileSync(baseRolesPath, 'utf8'))).roles;
}

/**
 * Ensures minimal valid Role Studio, Human Role Rater, Icon Studio, and BGG calibration JSON
 * files exist inside the E2E audience dir when running in a clean CI environment without local
 * `~/.local/share/lablife/audience/` data.
 */
export function ensureSyntheticAudienceFixtures(targetAudienceDir: string, repoRoot: string): void {
  const auditPath = path.join(targetAudienceDir, 'all-120-roles-deck-audit.json');
  const poolPath = path.join(targetAudienceDir, 'human-role-calibration-pool.json');
  const baseRoles = !existsSync(auditPath) || !existsSync(poolPath) ? loadBaseRoles(repoRoot) : [];

  if (!existsSync(auditPath)) {
    const ranked120 = baseRoles.map((role, idx) => {
      const score = Number((92 - idx * 0.25).toFixed(2));
      const raw10 = Number((9.2 - idx * 0.025).toFixed(2));
      const tier =
        idx < 25 ? 'top_classic' : idx < 75 ? 'solid_keeper' : idx < 100 ? 'borderline' : 'iterate';
      return {
        deckRank: idx + 1,
        tier,
        id: role.id,
        blindCode: `CARD_${String(idx + 1).padStart(3, '0')}`,
        powers: role.powers,
        flatName: role.name.replace(/\s*\n\s*/g, ' ').trim(),
        printName: role.name,
        minClearanceMm: 3.2,
        wasInInitial18Clinic: false,
        iterateVotesOutOf4: tier === 'iterate' ? 2 : 0,
        iterateVoters: [],
        deckComposite100: score,
        meanRaw10: raw10,
        meanPunch10: raw10,
        meanAppeal10: raw10,
        raw10: { grok: raw10, fable: raw10, astra: raw10, carbon: raw10, decision2: raw10 },
        punch10: { grok: raw10, fable: raw10, astra: raw10, carbon: raw10, decision2: raw10 },
        appeal10: { grok: raw10, fable: raw10, astra: raw10, carbon: raw10, decision2: raw10 },
        norm100: { grok: score, fable: score, astra: score, carbon: score, decision2: score },
        notes: {
          grok: 'Deterministic CI fixture role note.',
          fable: 'Deterministic CI fixture role note.',
          astra: 'Deterministic CI fixture role note.',
          carbon: 'Deterministic CI fixture role note.',
        },
        ontology: 'human_vocational_or_institutional_role',
        worldLayer: 'universal_human_mosaic',
        register: 'dry_institutional_irony',
        humanDomain: 'civic_or_social_life',
        comedicDevice: 'deadpan_archetype_twist',
        inhabitableAgency10: 8.5,
      };
    });

    writeJsonIfMissing(auditPath, {
      studyId: 'e2e-synthetic-all-120-roles-audit',
      generatedAt: '2026-12-23T08:00:00.000Z',
      summary: {
        topClassicsCount: 25,
        solidKeepersCount: 50,
        borderlinePolishCount: 25,
        consensusIterateCount: 20,
      },
      ranked120,
    });
  }

  if (!existsSync(poolPath)) {
    const roles = baseRoles.slice(0, 24).map((role, idx) => {
      const flatName = role.name.replace(/\s*\n\s*/g, ' ').trim();
      const isSharedAnchor = idx < 4;
      return {
        roleKey: `${role.id}::${flatName.toLowerCase()}`,
        cardId: role.id,
        powers: role.powers,
        flatName,
        printName: role.name,
        isCanonicalOriginal: true,
        isWorkingBaselineActive: true,
        stratum: isSharedAnchor ? 'shared_scale_anchor' : 'd_optimal_tone_world_frame',
        isSharedAnchor,
        ontology: 'human_vocational_aspirational',
        worldLayer: 'universal_human_mosaic',
        register: 'wry_institutional_civic_satire',
        humanDomain: 'civic_or_social_life',
        comedicDevice: 'deadpan_archetype_twist',
        syntacticFrame: 'compact_archetype_np',
        wordCount: flatName.split(/\s+/).filter(Boolean).length,
        isPunPlaceCliche: false,
        modelComposite100: Number((90 - idx * 0.5).toFixed(2)),
        plackettLuceLogWorth: 0,
        criticSpreadSd10: 0.25,
      };
    });
    writeJsonIfMissing(poolPath, {
      poolId: 'e2e-synthetic-calibration-pool',
      generatedAt: '2026-12-23T08:00:00.000Z',
      defaultSessionSize: roles.length,
      sharedAnchorCount: 4,
      totalPoolSize: roles.length,
      roles,
    });
  }

  writeJsonIfMissing(path.join(targetAudienceDir, 'bgg-external-published-decks-backtest.json'), {
    studyId: 'e2e-synthetic-external-backtest',
    generatedAt: '2026-12-23T08:00:00.000Z',
    corpusSummary: {
      publishedGamesEvaluated: 20,
      totalRealBggUserRatingsAnchored: 549048,
    },
    logoAblationComparison: {
      E0_mechanicsOnly_WeightAndPlaytime: {
        logoRmseBggPts: 0.488,
        logoMaeBggPts: 0.4,
        logoPearsonR: 0.706,
        logoSpearmanRho: 0.719,
        jackknifePlus90CoveragePct: 90,
      },
      E1_mechanicsPlusRawPointwiseWit: {
        logoRmseBggPts: 0.442,
        logoMaeBggPts: 0.365,
        logoPearsonR: 0.761,
        logoSpearmanRho: 0.774,
        jackknifePlus90CoveragePct: 90,
      },
      E2_mechanicsPlusFullCalibratedDeckObjective: {
        logoRmseBggPts: 0.391,
        logoMaeBggPts: 0.318,
        logoPearsonR: 0.822,
        logoSpearmanRho: 0.835,
        jackknifePlus90CoveragePct: 95,
      },
    },
  });

  const permPath = path.join(targetAudienceDir, 'icon-permutation-study.json');
  if (!existsSync(permPath)) {
    const mikeWorkingSelection: Record<string, string> = {};
    const iconsByPower: Record<string, string> = {};
    const candidates = THEME_CATALOG.powers.flatMap((power) => {
      const id1 =
        power.id === 'deviance' ? 'deviance__carbon_baseline__00' : `${power.id}__e2e__01`;
      const id2 = `${power.id}__e2e__02`;
      mikeWorkingSelection[power.id] = id1;
      iconsByPower[power.id] = id1;
      return [
        {
          id: id1,
          power: power.id,
          title: `${power.displayName} canonical glyph`,
          svgPathD: power.iconPath,
          balancedSvgPathD: power.iconPath,
          totalScore100: 88.5,
          rankWithinPower: 1,
        },
        {
          id: id2,
          power: power.id,
          title: `${power.displayName} alternate glyph`,
          svgPathD: power.iconPath,
          balancedSvgPathD: power.iconPath,
          totalScore100: 84.2,
          rankWithinPower: 2,
        },
      ];
    });
    writeJsonIfMissing(permPath, {
      generatedAt: '2026-12-23T08:00:00.000Z',
      totalCandidates: candidates.length,
      candidatesPerPower: 2,
      mikeWorkingSelection,
      rankedSets: [
        {
          setId: 'SET_E2E_CANONICAL',
          name: 'E2E Canonical Set',
          strategyTag: 'Consensus',
          description: 'Deterministic CI fixture icon set.',
          rank: 1,
          iconsByPower,
          totalSetScore100: 88.5,
          maxPairwiseRotationalIou: 0.42,
        },
      ],
      candidates,
    });
  }

  writeJsonIfMissing(path.join(targetAudienceDir, 'icon-system-audit.json'), {
    generatedAt: '2026-12-23',
    totalGlyphs: THEME_CATALOG.powers.length,
    maxPairwiseRotationalIou: 0.51,
    maxCvdCollisionPairRotationalIou: 0.44,
    minWcagBlackContrastAcross16Colors: 11.17,
    topClosestPairs: [
      {
        powerA: 'curiosity',
        powerB: 'lust',
        maxRotationalIou: 0.51,
        worstRelativeRotationDeg: 0,
        isRedGreenCvdCollisionPair: false,
      },
    ],
    cvdCollisionPairChecks: [
      {
        powerA: 'deviance',
        powerB: 'stealth',
        maxRotationalIou: 0.44,
        worstRelativeRotationDeg: 180,
        isRedGreenCvdCollisionPair: true,
      },
    ],
  });

  writeJsonIfMissing(path.join(targetAudienceDir, 'visual-legibility-audit.json'), {
    generatedAt: '2026-12-23',
    srgbGamutClippedPowers: [],
    cvdAudits: [
      {
        mode: 'normal',
        minDeltaE2000: 8.1,
        pairsUnder10SmallPatchRisk: 4,
        pairsUnder6Indistinguishable: 0,
      },
    ],
    typographyAudit: {
      table4To6PlayerRedGreenCvdIncidencePct: 26.6,
      powerTitleArcminutesTilted: 5.3,
      roleArcminutesTilted: 5.2,
    },
  });

  writeJsonIfMissing(path.join(targetAudienceDir, 'bgg-cohorts.json'), {
    generatedAt: '2026-12-23',
    cohorts: [
      {
        cohortId: 'C1_combinatorial_power_tacticians',
        label: 'Combinatorial Power-Chaining & Cutthroat Tacticians',
        marketRole: 'core_target',
        userCount: 6200,
        populationShare: 0.25,
      },
      {
        cohortId: 'C2_spatial_mischief_racers',
        label: 'Interactive Spatial & Social-Tactical Mischief Makers',
        marketRole: 'core_target',
        userCount: 5800,
        populationShare: 0.23,
      },
    ],
  });

  writeJsonIfMissing(path.join(targetAudienceDir, 'bgg-confidence-calibration-study.json'), {
    studyId: 'e2e-synthetic-confidence-calibration',
    generatedAt: '2026-12-23T08:00:00.000Z',
    stage1Calibration: {
      corpusSummary: {
        transferCatalogGames: 4373,
        calibrationGamesSelected: 1213,
        clusteredLongitudinalUsers: 96841,
        standaloneInteractiveTop10: [
          {
            id: 266164,
            name: 'Babylonia',
            year: 2019,
            weight: 2.36,
            minutes: 60,
            actualBgg: 7.65,
            voterStddev: 1.23,
            outOfFoldPredBgg: 7.22,
          },
        ],
      },
      groupedCvBenchmarks: [
        {
          modelId: 'M0_Null_GrandMean',
          pearsonR: 0.0,
          rSquared: 0.0,
          mae: 0.44,
          pairwiseAccuracyPct: 50.0,
        },
        {
          modelId: 'M3_CQR_v3_Full_MonotoneGBDT_Stack',
          pearsonR: 0.68,
          rSquared: 0.46,
          mae: 0.31,
          pairwiseAccuracyPct: 74.2,
        },
      ],
      conformalCoverageAudit: [
        {
          sliceId: 'All_Calibration_Games',
          nGames: 1213,
          target80CoveragePct: 80.2,
          mean80WidthPts: 0.78,
          target90CoveragePct: 90.1,
          mean90WidthPts: 1.05,
        },
      ],
    },
    stage2ASensitivity: {
      rankStability: {
        meanWorldToNominalSpearmanRho: 0.94,
      },
    },
  });
}
