import 'server-only';
import { isRecord } from '~/lib/domain/narrow';
import { getAudienceDataDir, getDataDir, readCachedJson, safeResolve } from './dataRoot';

function asRecord(raw: unknown): Record<string, unknown> {
  return isRecord(raw) ? { ...raw } : {};
}

function pickSubRecord(
  obj: Record<string, unknown>,
  key: string,
  fields: readonly string[],
): Record<string, unknown> | undefined {
  const val = obj[key];
  if (!isRecord(val)) return undefined;
  const out: Record<string, unknown> = {};
  let found = false;
  for (const f of fields) {
    if (val[f] !== undefined) {
      out[f] = val[f];
      found = true;
    }
  }
  return found ? out : undefined;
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
    map.set(e.key, e.loaded?.data ?? null);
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
  return {
    audit: audit?.data ?? null,
    auditSource: audit?.source ?? 'missing',
    writersRoom: writersRoom?.data ?? null,
    writersRoomMtime: writersRoom?.mtimeIso ?? null,
    setGradient: setGradient?.data ?? null,
    workingBaselineAudit: workingBaselineAudit?.data ?? null,
  };
}

export async function loadIconStudioData() {
  const permutations = await loadAudienceFile('icon-permutation-study.json');
  return {
    permutations: permutations ? projectIconPermutations(permutations.data) : null,
    permutationsMtime: permutations?.mtimeIso ?? null,
  };
}
