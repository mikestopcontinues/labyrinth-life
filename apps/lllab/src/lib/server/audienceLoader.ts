import 'server-only';
import { isRecord } from '~/lib/domain/narrow';
import { getAudienceDataDir, getDataDir, readCachedJson, safeResolve } from './dataRoot';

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
    authorModel: c.authorModel,
    slot: c.slot,
    register: c.register,
    title: c.title,
    metaphor: c.metaphor,
    svgPathD: c.svgPathD,
    totalScore100: c.totalScore100,
    rankWithinPower: c.rankWithinPower,
  };
  if (c.balancedSvgPathD !== undefined) projected.balancedSvgPathD = c.balancedSvgPathD;
  const printPhysics = pickSubRecord(c, 'printPhysics', ['inkCoverageRatio']);
  if (printPhysics) projected.printPhysics = printPhysics;
  const opticalBalance = pickSubRecord(c, 'opticalBalance', [
    'balancedOpticalMass',
    'p90InkDepth',
    'solidityDiagnosis',
  ]);
  if (opticalBalance) projected.opticalBalance = opticalBalance;
  const empiricalPlayerModel = pickSubRecord(c, 'empiricalPlayerModel', [
    'empiricalPlayerScore100',
  ]);
  if (empiricalPlayerModel) projected.empiricalPlayerModel = empiricalPlayerModel;
  const decisionEval = pickSubRecord(c, 'decisionEval', ['meanTruePowerPosterior', 'top1Power120']);
  if (decisionEval) projected.decisionEval = decisionEval;
  const astraJury = pickSubRecord(c, 'astraJury', ['compositeRaw10']);
  if (astraJury) projected.astraJury = astraJury;
  const fableJury = pickSubRecord(c, 'fableJury', ['compositeRaw10']);
  if (fableJury) projected.fableJury = fableJury;
  const carbonJury = pickSubRecord(c, 'carbonJury', ['compositeRaw10']);
  if (carbonJury) projected.carbonJury = carbonJury;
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

const SIMS_ROLE_ITEM_FIELDS = [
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
  'meanPunch10',
  'meanAppeal10',
  'raw10',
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

function projectRoleAuditForSims(raw: Record<string, unknown>): Record<string, unknown> {
  const rankedRaw = Array.isArray(raw.ranked120) ? raw.ranked120 : [];
  const ranked120 = rankedRaw.filter(isRecord).map((r) => pickFields(r, SIMS_ROLE_ITEM_FIELDS));
  return {
    generatedAt: raw.generatedAt,
    summary: raw.summary,
    tierCounts: raw.tierCounts,
    ranked120,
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

export async function loadBacktestSummary(): Promise<{
  pearsonR: number;
  gamesEvaluated: number;
} | null> {
  const loaded = await loadAudienceFile('bgg-backtest-report.json');
  const btRaw = loaded?.data.cohortMatrixValidation;
  if (!isRecord(btRaw)) return null;
  return {
    pearsonR:
      typeof btRaw.unseenCohortRatingPearsonR === 'number' ? btRaw.unseenCohortRatingPearsonR : 0,
    gamesEvaluated: typeof btRaw.gamesEvaluated === 'number' ? btRaw.gamesEvaluated : 50,
  };
}

export interface SimsBundle {
  readonly backtest: Record<string, unknown> | null;
  readonly avatarCohorts: Record<string, unknown> | null;
  readonly bggCohorts: Record<string, unknown> | null;
  readonly bggTop50: Record<string, unknown> | null;
  readonly iconAudit: Record<string, unknown> | null;
  readonly microRounding: Record<string, unknown> | null;
  readonly roleDeckAudit: Record<string, unknown> | null;
  readonly editionPortfolio: Record<string, unknown> | null;
  readonly legibilityAudit: Record<string, unknown> | null;
  readonly confidenceStudy: Record<string, unknown> | null;
  readonly sources: readonly {
    file: string;
    source: 'drop' | 'sims-worktree' | 'missing';
    mtimeIso: string | null;
  }[];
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

export async function loadSimsBundle(): Promise<SimsBundle> {
  const files = [
    ['backtest', 'bgg-backtest-report.json'],
    ['avatarCohorts', 'avatar-cohorts.json'],
    ['bggCohorts', 'bgg-cohorts.json'],
    ['bggTop50', 'bgg-top50.json'],
    ['iconAudit', 'icon-system-audit.json'],
    ['microRounding', 'card-micro-rounding-study.json'],
    ['roleDeckAudit', 'all-120-roles-deck-audit.json'],
    ['editionPortfolio', 'edition-portfolio-study.json'],
    ['legibilityAudit', 'visual-legibility-audit.json'],
    ['confidenceStudy', 'bgg-confidence-calibration-study.json'],
  ] as const;

  const entries = await Promise.all(
    files.map(async ([key, filename]) => ({
      key,
      filename,
      loaded: await loadAudienceFile(filename),
    })),
  );

  const map = new Map<string, Record<string, unknown> | null>();
  const sources: {
    file: string;
    source: 'drop' | 'sims-worktree' | 'missing';
    mtimeIso: string | null;
  }[] = [];

  for (const e of entries) {
    const val =
      e.key === 'roleDeckAudit' && e.loaded
        ? projectRoleAuditForSims(e.loaded.data)
        : (e.loaded?.data ?? null);
    map.set(e.key, val);
    sources.push({
      file: e.filename,
      source: e.loaded?.source ?? 'missing',
      mtimeIso: e.loaded?.mtimeIso ?? null,
    });
  }

  return {
    backtest: map.get('backtest') ?? null,
    avatarCohorts: map.get('avatarCohorts') ?? null,
    bggCohorts: map.get('bggCohorts') ?? null,
    bggTop50: map.get('bggTop50') ?? null,
    iconAudit: map.get('iconAudit') ?? null,
    microRounding: map.get('microRounding') ?? null,
    roleDeckAudit: map.get('roleDeckAudit') ?? null,
    editionPortfolio: map.get('editionPortfolio') ?? null,
    legibilityAudit: map.get('legibilityAudit') ?? null,
    confidenceStudy: map.get('confidenceStudy') ?? null,
    sources,
  };
}

export async function loadRoleStudioData() {
  const [audit, writersRoom, setGradient, workingBaselineAudit] = await Promise.all([
    loadAudienceFile('all-120-roles-deck-audit.json'),
    loadAudienceFile('role-writers-room-32.json'),
    loadAudienceFile('deck-set-gradient-study.json'),
    loadAudienceFile('working-baseline-v1-audit.json'),
  ]);

  const cacheKey = [
    audit?.mtimeIso ?? 'none',
    writersRoom?.mtimeIso ?? 'none',
    setGradient?.mtimeIso ?? 'none',
    workingBaselineAudit?.mtimeIso ?? 'none',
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
  };
  cachedRoleStudio = { key: cacheKey, value };
  return value;
}

export async function loadIconStudioData(initialPower?: string) {
  const idx = await getCachedIconIndex();
  if (!idx) {
    return {
      permutations: null,
      permutationsMtime: null,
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
