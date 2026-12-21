import 'server-only';
import { getAudienceDataDir, getDataDir, readCachedJson, safeResolve } from './dataRoot';

function asRecord(raw: unknown): Record<string, unknown> {
  return raw !== null && typeof raw === 'object' && !Array.isArray(raw) ? { ...raw } : {};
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
    sources,
  };
}

export async function loadRoleStudioData() {
  const [audit, clinic, writersRoom, setGradient, canonicalRoles] = await Promise.all([
    loadAudienceFile('all-120-roles-deck-audit.json'),
    loadAudienceFile('role-satire-clinic-study.json'),
    loadAudienceFile('role-writers-room-32.json'),
    loadAudienceFile('deck-set-gradient-study.json'),
    loadAudienceFile('canonical-roles.json'),
  ]);
  return {
    audit: audit?.data ?? null,
    auditSource: audit?.source ?? 'missing',
    clinic: clinic?.data ?? null,
    writersRoom: writersRoom?.data ?? null,
    writersRoomMtime: writersRoom?.mtimeIso ?? null,
    setGradient: setGradient?.data ?? null,
    canonicalRoles: canonicalRoles?.data ?? null,
  };
}

export async function loadIconStudioData() {
  const [permutations, styleNorm, microRounding, iconAudit] = await Promise.all([
    loadAudienceFile('icon-permutation-study.json'),
    loadAudienceFile('icon-style-normalization-study.json'),
    loadAudienceFile('card-micro-rounding-study.json'),
    loadAudienceFile('icon-system-audit.json'),
  ]);
  return {
    permutations: permutations?.data ?? null,
    permutationsMtime: permutations?.mtimeIso ?? null,
    styleNorm: styleNorm?.data ?? null,
    microRounding: microRounding?.data ?? null,
    iconAudit: iconAudit?.data ?? null,
  };
}
