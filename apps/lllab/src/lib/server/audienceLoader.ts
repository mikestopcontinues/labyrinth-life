import 'server-only';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isRecord } from '~/lib/domain/narrow';
import { getAudienceDataDir, getDataDir, readCachedJson, safeResolve } from './dataRoot';

const serverDir = path.dirname(fileURLToPath(import.meta.url));
const repoTrackedAudienceDir = path.resolve(serverDir, '../../../../../data/audience');

function asRecord(raw: unknown): Record<string, unknown> {
  return isRecord(raw) ? { ...raw } : {};
}

function pickFields(
  obj: Record<string, unknown>,
  fields: readonly string[],
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const f of fields) {
    if (obj[f] !== undefined) out[f] = obj[f];
  }
  return out;
}

function pickSubRecord(
  obj: Record<string, unknown>,
  key: string,
  fields: readonly string[],
): Record<string, unknown> | undefined {
  const val = obj[key];
  if (!isRecord(val)) return undefined;
  const out = pickFields(val, fields);
  return Object.keys(out).length > 0 ? out : undefined;
}

function projectIconCandidate(raw: unknown): Record<string, unknown> | null {
  if (!isRecord(raw)) return null;
  const c = raw;
  const projected: Record<string, unknown> = {
    id: c.id,
    power: c.power,
    title: c.title,
    svgPathD: c.svgPathD,
    totalScore100: c.totalScore100,
    rankWithinPower: c.rankWithinPower,
  };
  if (c.balancedSvgPathD !== undefined) projected.balancedSvgPathD = c.balancedSvgPathD;
  return projected;
}

function projectIconPermutations(raw: Record<string, unknown>): Record<string, unknown> {
  const candidatesRaw = Array.isArray(raw.candidates) ? raw.candidates : [];
  const candidates = candidatesRaw
    .map(projectIconCandidate)
    .filter((c): c is Record<string, unknown> => c !== null);
  return {
    generatedAt: raw.generatedAt,
    totalCandidates: raw.totalCandidates,
    candidatesPerPower: raw.candidatesPerPower,
    mikeWorkingSelection: raw.mikeWorkingSelection,
    rankedSets: raw.rankedSets,
    candidates,
  };
}

const ROLE_AUDIT_ITEM_FIELDS = [
  'deckRank',
  'id',
  'powers',
  'flatName',
  'printName',
  'tier',
  'minClearanceMm',
  'wasInInitial18Clinic',
  'iterateVotesOutOf4',
  'deckComposite100',
  'meanRaw10',
  'meanPunch10',
  'meanAppeal10',
  'raw10',
  'notes',
  'ontology',
  'worldLayer',
  'register',
  'humanDomain',
  'comedicDevice',
  'inhabitableAgency10',
  'cahShock10',
] as const;

const WRITERS_ROOM_OPTION_FIELDS = [
  'optionNumber',
  'isOriginal',
  'isCoordinateAscentOptimal',
  'isPriorSuggestion',
  'priorSourceLabel',
  'isUserCustom',
  'mechanism',
  'authorModel',
  'flatName',
  'printName',
  'minClearanceMm',
  'ontology',
  'worldLayer',
  'register',
  'humanDomain',
  'comedicDevice',
  'inhabitableAgency10',
  'cahShock10',
  'composite100',
  'deltaVsOriginal100',
  'meanPunch10',
  'meanAppeal10',
  'raw10',
  'notes',
] as const;

function projectIdOnlyArray(raw: unknown): { id: string }[] {
  if (!Array.isArray(raw)) return [];
  const out: { id: string }[] = [];
  for (const item of raw) {
    if (isRecord(item) && typeof item.id === 'string') {
      out.push({ id: item.id });
    }
  }
  return out;
}

function projectRoleAuditForStudio(raw: Record<string, unknown>): Record<string, unknown> {
  const rankedRaw = Array.isArray(raw.ranked120) ? raw.ranked120 : [];
  const ranked120 = rankedRaw.filter(isRecord).map((r) => pickFields(r, ROLE_AUDIT_ITEM_FIELDS));
  return {
    generatedAt: raw.generatedAt,
    summary: raw.summary,
    tierCounts: raw.tierCounts,
    ranked120,
    newlySurfacedOutsideInitial18: projectIdOnlyArray(raw.newlySurfacedOutsideInitial18),
    initial18VindicatedInFullDeck: projectIdOnlyArray(raw.initial18VindicatedInFullDeck),
  };
}

function trimCardOptions(
  rawOptions: unknown,
  recommendedOptionNumber: unknown,
  maxNonPinned = 14,
): Record<string, unknown>[] {
  if (!Array.isArray(rawOptions)) return [];
  const opts = rawOptions.filter(isRecord).map((o) => pickFields(o, WRITERS_ROOM_OPTION_FIELDS));
  if (opts.length <= maxNonPinned + 2) return opts;

  const pinned: Record<string, unknown>[] = [];
  const rest: Record<string, unknown>[] = [];
  for (const o of opts) {
    const isPinned =
      o.isOriginal === true ||
      o.isUserCustom === true ||
      o.isCoordinateAscentOptimal === true ||
      (recommendedOptionNumber !== undefined && o.optionNumber === recommendedOptionNumber);
    if (isPinned) pinned.push(o);
    else rest.push(o);
  }
  rest.sort((a, b) => {
    const sa = typeof a.composite100 === 'number' ? a.composite100 : -Infinity;
    const sb = typeof b.composite100 === 'number' ? b.composite100 : -Infinity;
    return sb - sa;
  });
  return [...pinned, ...rest.slice(0, maxNonPinned)];
}

function projectWritersRoomCard(raw: unknown): Record<string, unknown> | null {
  if (!isRecord(raw)) return null;
  const out = pickFields(raw, [
    'id',
    'deckRank',
    'originalDeckComposite100',
    'recommendedOptionNumber',
    'bestNewComposite100',
    'bestDeltaVsOriginal100',
  ]);
  out.options = trimCardOptions(raw.options, raw.recommendedOptionNumber, 12);
  if (Array.isArray(raw.priorOptions) && raw.priorOptions.length > 0) {
    out.priorOptions = trimCardOptions(raw.priorOptions, raw.recommendedOptionNumber, 4);
  }
  return out;
}

function projectWritersRoomForStudio(raw: Record<string, unknown>): Record<string, unknown> {
  const cards = Array.isArray(raw.cards)
    ? raw.cards.map(projectWritersRoomCard).filter((c): c is Record<string, unknown> => c !== null)
    : [];
  const priorClinicCards = Array.isArray(raw.priorClinicCards)
    ? raw.priorClinicCards
        .map(projectWritersRoomCard)
        .filter((c): c is Record<string, unknown> => c !== null)
    : [];
  return {
    generatedAt: raw.generatedAt,
    cards,
    priorClinicCards,
    ...(raw.setOptimization !== undefined ? { setOptimization: raw.setOptimization } : {}),
  };
}

async function loadAudienceFile(filename: string): Promise<{
  data: Record<string, unknown>;
  source: 'drop' | 'sims-worktree';
  mtimeIso: string;
} | null> {
  const repoPath = safeResolve(repoTrackedAudienceDir, filename);
  if (repoPath) {
    const repoHit = await readCachedJson(repoPath, asRecord);
    if (repoHit) return { data: repoHit.data, source: 'drop', mtimeIso: repoHit.mtimeIso };
  }
  const dropCandidates = [`audience/${filename}`, filename]
    .map((rel) => safeResolve(getDataDir(), rel))
    .filter((p): p is string => p !== null);
  const dropResults = await Promise.all(dropCandidates.map((p) => readCachedJson(p, asRecord)));
  const dropHit = dropResults.find((res) => res !== null);
  if (dropHit) {
    return { data: dropHit.data, source: 'drop', mtimeIso: dropHit.mtimeIso };
  }
  const simsPath = safeResolve(getAudienceDataDir(), filename);
  if (simsPath) {
    const sims = await readCachedJson(simsPath, asRecord);
    if (sims) return { data: sims.data, source: 'sims-worktree', mtimeIso: sims.mtimeIso };
  }
  return null;
}

export function projectRulesCalibration(
  confidenceRaw: Record<string, unknown> | null,
  cohortsRaw: Record<string, unknown> | null,
  categoryRaw: Record<string, unknown> | null,
) {
  const stage1 =
    confidenceRaw && isRecord(confidenceRaw.stage1Calibration)
      ? confidenceRaw.stage1Calibration
      : null;
  const stage2A =
    confidenceRaw && isRecord(confidenceRaw.stage2ASensitivity)
      ? confidenceRaw.stage2ASensitivity
      : null;
  const corpusSummary =
    stage1 && isRecord(stage1.corpusSummary)
      ? pickFields(stage1.corpusSummary, [
          'totalCatalogRows',
          'transferCatalogGames',
          'calibrationGamesSelected',
          'targetGamesWithEmpiricalComments',
          'clusteredLongitudinalUsers',
          'standaloneCompetitiveGames',
          'distinctFranchises',
          'actualMedian',
          'actualP90',
          'actualP98',
          'standaloneInteractiveTop10',
        ])
      : null;

  const groupedCvBenchmarksRaw =
    stage1 && Array.isArray(stage1.groupedCvBenchmarks)
      ? stage1.groupedCvBenchmarks
          .filter(isRecord)
          .map((row) =>
            pickFields(row, [
              'modelId',
              'description',
              'nGames',
              'pearsonR',
              'spearmanRho',
              'rSquared',
              'mae',
              'rmse',
              'pairwiseAccuracyPct',
            ]),
          )
      : [];
  const oracleBench =
    stage1 && isRecord(stage1.postLaunchReviewResidualOracle)
      ? pickFields(stage1.postLaunchReviewResidualOracle, [
          'modelId',
          'description',
          'nGames',
          'pearsonR',
          'spearmanRho',
          'rSquared',
          'mae',
          'rmse',
          'pairwiseAccuracyPct',
        ])
      : null;
  const groupedCvBenchmarks = oracleBench
    ? [...groupedCvBenchmarksRaw, oracleBench]
    : groupedCvBenchmarksRaw;

  const conformalCoverageAudit =
    stage1 && Array.isArray(stage1.conformalCoverageAudit)
      ? stage1.conformalCoverageAudit
          .filter(isRecord)
          .map((row) =>
            pickFields(row, [
              'sliceId',
              'conditioningBasis',
              'nGames',
              'target80CoveragePct',
              'lower10MissPct',
              'upper90MissPct',
              'mean80WidthPts',
              'target90CoveragePct',
              'lower05MissPct',
              'upper95MissPct',
              'mean90WidthPts',
            ]),
          )
      : [];

  const rankStability =
    stage2A && isRecord(stage2A.rankStability)
      ? pickFields(stage2A.rankStability, [
          'legacyVsRecalibratedSpearmanRho',
          'meanWorldToNominalSpearmanRho',
          'minWorldToNominalSpearmanRho',
          'legacyTop15OverlapWithRecalibratedTop15',
        ])
      : null;

  const cohorts =
    cohortsRaw && Array.isArray(cohortsRaw.cohorts)
      ? cohortsRaw.cohorts
          .filter(isRecord)
          .map((c) =>
            pickFields(c, [
              'cohortId',
              'label',
              'marketRole',
              'userCount',
              'populationShare',
              'meanUserBaseline',
            ]),
          )
      : [];

  const methodology =
    categoryRaw && isRecord(categoryRaw.methodology) ? categoryRaw.methodology : null;
  const coalitionWeights =
    methodology && isRecord(methodology.coalitionWeights)
      ? pickFields(methodology.coalitionWeights, [
          'rawPopulationWeights',
          'realizedBoxBuyerWeights',
          'live4PlayerTableSeatWeights',
          'cohortExpectedRatings',
        ])
      : null;
  const bggEmpiricalCorpus =
    methodology && isRecord(methodology.bggEmpiricalCorpus)
      ? pickFields(methodology.bggEmpiricalCorpus, [
          'totalRatingsScanned',
          'totalSubstantiveCommentsScanned',
          'longitudinalUsersAssignedToCohorts',
        ])
      : null;

  return {
    corpusSummary,
    groupedCvBenchmarks,
    conformalCoverageAudit,
    rankStability,
    cohorts,
    coalitionWeights,
    bggEmpiricalCorpus,
  };
}

export async function loadRulesCalibrationStudies() {
  const [confidence, cohorts, category] = await Promise.all([
    loadAudienceFile('bgg-confidence-calibration-study.json'),
    loadAudienceFile('bgg-cohorts.json'),
    loadAudienceFile('role-category-calibration-study.json'),
  ]);
  return projectRulesCalibration(
    confidence?.data ?? null,
    cohorts?.data ?? null,
    category?.data ?? null,
  );
}

function projectRoleStudies(
  externalRaw: Record<string, unknown> | null,
  fatigueRaw: Record<string, unknown> | null,
  rankingRaw: Record<string, unknown> | null,
  categoryRaw: Record<string, unknown> | null,
) {
  const externalBacktest = externalRaw
    ? {
        generatedAt: externalRaw.generatedAt,
        corpusSummary: isRecord(externalRaw.corpusSummary) ? externalRaw.corpusSummary : null,
        logoAblationComparison: isRecord(externalRaw.logoAblationComparison)
          ? externalRaw.logoAblationComparison
          : null,
        externalConstructValidityTests: isRecord(externalRaw.externalConstructValidityTests)
          ? externalRaw.externalConstructValidityTests
          : null,
        perGameLogoResults: Array.isArray(externalRaw.perGameLogoResults)
          ? externalRaw.perGameLogoResults
              .filter(isRecord)
              .map((g) =>
                pickFields(g, [
                  'name',
                  'usersRated',
                  'bggWeight',
                  'actualBayesBgg10',
                  'mechOnlyLogoPred',
                  'fullObjLogoPred',
                  'deckObjective100',
                  'meanRawWit100',
                ]),
              )
          : [],
      }
    : null;

  const longitudinalFatigue = fatigueRaw
    ? {
        generatedAt: fatigueRaw.generatedAt,
        campaignDesign: isRecord(fatigueRaw.campaignDesign) ? fatigueRaw.campaignDesign : null,
        rankedRegimesByGame5Bgg10: Array.isArray(fatigueRaw.rankedRegimesByGame5Bgg10)
          ? fatigueRaw.rankedRegimesByGame5Bgg10
              .filter(isRecord)
              .map((r) =>
                pickFields(r, [
                  'regimeId',
                  'label',
                  'tableWeightedGame1Bgg10',
                  'tableWeightedGame5Bgg10',
                  'fatigueSlopeGame5MinusGame1',
                  'tableGame5BounceProb',
                  'tableGame5EvergreenProb',
                ]),
              )
          : [],
      }
    : null;

  const cardRanking = rankingRaw
    ? {
        generatedAt: rankingRaw.generatedAt,
        splitHygieneAudit: isRecord(rankingRaw.splitHygieneAudit)
          ? rankingRaw.splitHygieneAudit
          : null,
        ablationLadderLoco: isRecord(rankingRaw.ablationLadderLoco)
          ? rankingRaw.ablationLadderLoco
          : null,
        perCriticPointwiseVsTournamentPairwisePct: isRecord(
          rankingRaw.perCriticPointwiseVsTournamentPairwisePct,
        )
          ? rankingRaw.perCriticPointwiseVsTournamentPairwisePct
          : null,
      }
    : null;

  const categoryCalibration = categoryRaw
    ? {
        generatedAt: categoryRaw.generatedAt,
        backtestAndSycophancyAudit: isRecord(categoryRaw.backtestAndSycophancyAudit)
          ? categoryRaw.backtestAndSycophancyAudit
          : null,
        reliability: pickSubRecord(categoryRaw, 'fullCorpus1163SevenToneReliability', [
          'totalUniqueRolesClassified',
          'fleissKappa',
          'pairwiseAgreementPct',
        ]),
        slyMischievousCrnDoseResponse: Array.isArray(categoryRaw.slyMischievousCrnDoseResponse)
          ? categoryRaw.slyMischievousCrnDoseResponse.filter(isRecord)
          : [],
      }
    : null;

  return {
    externalBacktest,
    longitudinalFatigue,
    cardRanking,
    categoryCalibration,
  };
}

function projectIconStudies(
  iconAuditRaw: Record<string, unknown> | null,
  legibilityRaw: Record<string, unknown> | null,
) {
  const iconAudit = iconAuditRaw
    ? pickFields(iconAuditRaw, [
        'generatedAt',
        'visualBaseline',
        'totalGlyphs',
        'totalPairsEvaluated',
        'maxPairwiseRotationalIou',
        'maxCvdCollisionPairRotationalIou',
        'pairsAbovePoint60Threshold',
        'minWcagBlackContrastAcross16Colors',
        'passedPreAttentiveOrthogonality',
        'topClosestPairs',
        'cvdCollisionPairChecks',
      ])
    : null;

  const legibilityAudit = legibilityRaw
    ? pickFields(legibilityRaw, [
        'generatedAt',
        'srgbGamutClippedPowers',
        'cvdAudits',
        'typographyAudit',
      ])
    : null;

  return {
    iconAudit,
    legibilityAudit,
  };
}

let cachedRoleStudio: {
  key: string;
  value: {
    audit: Record<string, unknown> | null;
    auditSource: 'drop' | 'sims-worktree' | 'missing';
    writersRoom: Record<string, unknown> | null;
    writersRoomMtime: string | null;
    setGradient: Record<string, unknown> | null;
    workingBaselineAudit: Record<string, unknown> | null;
    roleStudies: ReturnType<typeof projectRoleStudies>;
  };
} | null = null;

interface CachedIconIndex {
  readonly mtimeIso: string;
  readonly meta: {
    readonly generatedAt: unknown;
    readonly totalCandidates: unknown;
    readonly candidatesPerPower: unknown;
    readonly mikeWorkingSelection: unknown;
    readonly rankedSets: unknown;
  };
  readonly byPower: ReadonlyMap<string, readonly Record<string, unknown>[]>;
  readonly setReferenced: readonly Record<string, unknown>[];
}

let cachedIconIndex: CachedIconIndex | null = null;

async function getCachedIconIndex(): Promise<CachedIconIndex | null> {
  const permutations = await loadAudienceFile('icon-permutation-study.json');
  if (!permutations) return null;
  if (cachedIconIndex && cachedIconIndex.mtimeIso === permutations.mtimeIso) {
    return cachedIconIndex;
  }

  const projected = projectIconPermutations(permutations.data);
  const allCandidates = Array.isArray(projected.candidates)
    ? projected.candidates.filter(isRecord)
    : [];

  const byPower = new Map<string, Record<string, unknown>[]>();
  const byId = new Map<string, Record<string, unknown>>();
  for (const c of allCandidates) {
    if (typeof c.id === 'string') byId.set(c.id, c);
    if (typeof c.power === 'string') {
      const bucket = byPower.get(c.power);
      if (bucket) bucket.push(c);
      else byPower.set(c.power, [c]);
    }
  }

  const refIds = new Set<string>();
  if (isRecord(projected.mikeWorkingSelection)) {
    for (const id of Object.values(projected.mikeWorkingSelection)) {
      if (typeof id === 'string') refIds.add(id);
    }
  }
  if (Array.isArray(projected.rankedSets)) {
    for (const s of projected.rankedSets) {
      if (isRecord(s) && isRecord(s.iconsByPower)) {
        for (const id of Object.values(s.iconsByPower)) {
          if (typeof id === 'string') refIds.add(id);
        }
      }
    }
  }

  const setReferenced: Record<string, unknown>[] = [];
  for (const id of refIds) {
    const hit = byId.get(id);
    if (hit) setReferenced.push(hit);
  }

  cachedIconIndex = {
    mtimeIso: permutations.mtimeIso,
    meta: {
      generatedAt: projected.generatedAt,
      totalCandidates: projected.totalCandidates,
      candidatesPerPower: projected.candidatesPerPower,
      mikeWorkingSelection: projected.mikeWorkingSelection,
      rankedSets: projected.rankedSets,
    },
    byPower,
    setReferenced,
  };
  return cachedIconIndex;
}

export async function loadRoleStudioData() {
  const [
    audit,
    writersRoom,
    setGradient,
    workingBaselineAudit,
    externalBacktest,
    longitudinalFatigue,
    cardRanking,
    categoryCalibration,
  ] = await Promise.all([
    loadAudienceFile('all-120-roles-deck-audit.json'),
    loadAudienceFile('role-writers-room-32.json'),
    loadAudienceFile('deck-set-gradient-study.json'),
    loadAudienceFile('working-baseline-v1-audit.json'),
    loadAudienceFile('bgg-external-published-decks-backtest.json'),
    loadAudienceFile('longitudinal-5game-fatigue-study.json'),
    loadAudienceFile('role-card-ranking-calibration-study.json'),
    loadAudienceFile('role-category-calibration-study.json'),
  ]);

  const cacheKey = [
    audit?.mtimeIso ?? 'none',
    writersRoom?.mtimeIso ?? 'none',
    setGradient?.mtimeIso ?? 'none',
    workingBaselineAudit?.mtimeIso ?? 'none',
    externalBacktest?.mtimeIso ?? 'none',
    longitudinalFatigue?.mtimeIso ?? 'none',
    cardRanking?.mtimeIso ?? 'none',
    categoryCalibration?.mtimeIso ?? 'none',
  ].join('|');

  if (cachedRoleStudio && cachedRoleStudio.key === cacheKey) {
    return cachedRoleStudio.value;
  }

  const value = {
    audit: audit ? projectRoleAuditForStudio(audit.data) : null,
    auditSource: audit?.source ?? ('missing' as const),
    writersRoom: writersRoom ? projectWritersRoomForStudio(writersRoom.data) : null,
    writersRoomMtime: writersRoom?.mtimeIso ?? null,
    setGradient: setGradient?.data ?? null,
    workingBaselineAudit: workingBaselineAudit?.data ?? null,
    roleStudies: projectRoleStudies(
      externalBacktest?.data ?? null,
      longitudinalFatigue?.data ?? null,
      cardRanking?.data ?? null,
      categoryCalibration?.data ?? null,
    ),
  };
  cachedRoleStudio = { key: cacheKey, value };
  return value;
}

export async function loadIconStudioData(initialPower?: string) {
  const [idx, iconAudit, legibilityAudit] = await Promise.all([
    getCachedIconIndex(),
    loadAudienceFile('icon-system-audit.json'),
    loadAudienceFile('visual-legibility-audit.json'),
  ]);

  const iconStudies = projectIconStudies(iconAudit?.data ?? null, legibilityAudit?.data ?? null);

  if (!idx) {
    return {
      permutations: null,
      permutationsMtime: null,
      iconStudies,
    };
  }
  const activePower =
    initialPower && idx.byPower.has(initialPower)
      ? initialPower
      : idx.byPower.has('lust')
        ? 'lust'
        : ([...idx.byPower.keys()][0] ?? 'lust');

  const seen = new Set<string>();
  const candidates: Record<string, unknown>[] = [];
  const pushUnique = (list: readonly Record<string, unknown>[]) => {
    for (const c of list) {
      const id = typeof c.id === 'string' ? c.id : '';
      if (!id || seen.has(id)) continue;
      seen.add(id);
      candidates.push(c);
    }
  };
  pushUnique(idx.setReferenced);
  pushUnique(idx.byPower.get(activePower) ?? []);

  return {
    permutations: {
      ...idx.meta,
      loadedPowers: [activePower],
      candidates,
    },
    permutationsMtime: idx.mtimeIso,
    iconStudies,
  };
}

export async function loadIconCandidatesForPower(power: string): Promise<{
  readonly power: string;
  readonly candidates: readonly Record<string, unknown>[];
}> {
  const idx = await getCachedIconIndex();
  return {
    power,
    candidates: idx?.byPower.get(power) ?? [],
  };
}

export async function loadOverviewAudienceSummary() {
  const [audit, workingBaseline, userBackup, iconIdx] = await Promise.all([
    loadAudienceFile('all-120-roles-deck-audit.json'),
    loadAudienceFile('working-baseline-v1-audit.json'),
    loadAudienceFile('user-role-selections-live.json'),
    getCachedIconIndex(),
  ]);

  const auditData = audit?.data ?? null;
  const rankedRaw = auditData && Array.isArray(auditData.ranked120) ? auditData.ranked120 : [];
  const scores = rankedRaw
    .filter(isRecord)
    .map((r) => (typeof r.deckComposite100 === 'number' ? r.deckComposite100 : null))
    .filter((n): n is number => n !== null);
  const meanScore =
    scores.length > 0 ? scores.reduce((acc, v) => acc + v, 0) / scores.length : null;

  const backupData = userBackup?.data ?? null;
  const backupEditedCount =
    backupData && isRecord(backupData.chosenOption)
      ? Object.values(backupData.chosenOption).filter((v) => typeof v === 'number' && v > 0).length
      : 0;
  const backupQueuedCount =
    backupData && isRecord(backupData.queuedMap)
      ? Object.values(backupData.queuedMap).filter((v) => v === true).length
      : 0;
  const backupCustomCount =
    backupData && isRecord(backupData.customPrint) ? Object.keys(backupData.customPrint).length : 0;

  const workingBaselineObjective =
    workingBaseline?.data &&
    isRecord(workingBaseline.data.summary) &&
    typeof workingBaseline.data.summary.totalDeckObjective100 === 'number'
      ? workingBaseline.data.summary.totalDeckObjective100
      : null;

  const tierCounts: Record<string, number> | null = (() => {
    if (!auditData || !isRecord(auditData.tierCounts)) return null;
    const out: Record<string, number> = {};
    for (const [k, val] of Object.entries(auditData.tierCounts)) {
      if (typeof val === 'number' && Number.isFinite(val)) out[k] = val;
    }
    return out;
  })();

  return {
    roles: {
      totalCards: rankedRaw.length || 120,
      meanScore,
      tierCounts,
      workingBaselineObjective,
      backupEditedCount,
      backupCustomCount,
      backupQueuedCount,
      backupSavedAt:
        backupData && typeof backupData.savedAt === 'string' ? backupData.savedAt : null,
    },
    icons: iconIdx
      ? {
          totalCandidates:
            typeof iconIdx.meta.totalCandidates === 'number' ? iconIdx.meta.totalCandidates : null,
          mikeWorkingSelection: iconIdx.meta.mikeWorkingSelection,
          rankedSets: iconIdx.meta.rankedSets,
          setReferenced: iconIdx.setReferenced,
        }
      : null,
  };
}
