import 'server-only';
import { stat } from 'node:fs/promises';
import path from 'node:path';
import * as v from 'valibot';
import {
  DynamicPageSpecSchema,
  ManifestSchema,
  resolveReportSection,
  type DynamicPageSpec,
  type ManifestDataset,
  type ManifestPage,
} from '~/lib/domain/schemas';
import type { ScreenFingerprints } from '~/lib/domain/syncRouting';
import { getLoadedCqrRuntimeModel } from './cqrRuntimeScorer';
import { getDataDir, listJsonFiles, readCachedJson, safeResolve } from './dataRoot';
import {
  getSoloFingerprint,
  loadSoloRulesReport,
  SOLO_RULES_REPORT_FILENAME,
} from './soloSqliteLoader';
import { V9_SQLITE_FILENAME } from './v9SqliteLoader';

const IGNORED_AUDIENCE_FILES = new Set([
  'user-role-selections-live.json',
  'user-role-selections-live.bak.json',
  'human-role-ratings.bak.json',
  'queued-role-gen-request.json',
  'queued-role-gen-status.json',
]);

const ROLE_STUDIO_FILES = new Set([
  'all-120-roles-deck-audit.json',
  'role-writers-room-32.json',
  'deck-set-gradient-study.json',
  'working-baseline-v1-audit.json',
  'bgg-external-published-decks-backtest.json',
  'longitudinal-5game-fatigue-study.json',
  'role-card-ranking-calibration-study.json',
  'role-category-calibration-study.json',
]);

const ROLE_RATE_FILES = new Set(['human-role-calibration-pool.json', 'human-role-ratings.json']);

const ICON_STUDIO_FILES = new Set([
  'icon-permutation-study.json',
  'icon-system-audit.json',
  'visual-legibility-audit.json',
]);

const FRONTIER_AUDIENCE_FILES = new Set([
  'bgg-cqr-runtime-model.json',
  'bgg-confidence-calibration-study.json',
  'bgg-cohorts.json',
  'avatar-cohorts.json',
  'role-category-calibration-study.json',
]);

const TUNER_AUDIENCE_FILES = new Set(['bgg-cqr-runtime-model.json']);

const OVERVIEW_AUDIENCE_FILES = new Set([
  'bgg-cqr-runtime-model.json',
  'all-120-roles-deck-audit.json',
  'working-baseline-v1-audit.json',
  'human-role-calibration-pool.json',
  'human-role-ratings.json',
  'icon-permutation-study.json',
]);

export interface ResolvedManifest {
  readonly dataDir: string;
  readonly fingerprint: string;
  readonly screens: ScreenFingerprints;
  readonly updatedAt: string | null;
  readonly datasets: readonly (ManifestDataset & {
    size: number | null;
    mtimeIso: string | null;
  })[];
  readonly pages: readonly ManifestPage[];
  readonly hasManifestFile: boolean;
}

function statPart(prefix: string, f: { name: string; size: number; mtimeMs: number }): string {
  return `${prefix}${f.name}:${f.size}:${Math.floor(f.mtimeMs)}`;
}

export async function loadManifest(): Promise<ResolvedManifest> {
  const dir = getDataDir();
  const rootFiles = (await listJsonFiles(dir)).filter((f) => !f.name.endsWith('.metadata.json'));
  const audienceFiles = (await listJsonFiles(path.join(dir, 'audience'))).filter(
    (f) => !IGNORED_AUDIENCE_FILES.has(f.name) && !f.name.endsWith('.metadata.json'),
  );
  const pageFiles = (await listJsonFiles(path.join(dir, 'pages'))).filter(
    (f) => !f.name.endsWith('.metadata.json'),
  );
  const ablationFiles = (await listJsonFiles(path.join(dir, 'ablations'))).filter(
    (f) => !f.name.endsWith('.metadata.json'),
  );

  let sqliteFileStat: { size: number; mtimeMs: number; mtimeIso: string } | null = null;
  const sqlitePath = safeResolve(dir, V9_SQLITE_FILENAME);
  if (sqlitePath) {
    try {
      const dbSt = await stat(sqlitePath);
      let size = dbSt.size;
      let mtimeMs = dbSt.mtimeMs;
      try {
        const walSt = await stat(`${sqlitePath}-wal`);
        size += walSt.size;
        if (walSt.mtimeMs > mtimeMs) mtimeMs = walSt.mtimeMs;
      } catch {
        // -wal may be absent right after TRUNCATE checkpoint
      }
      sqliteFileStat = {
        size,
        mtimeMs,
        mtimeIso: new Date(mtimeMs).toISOString(),
      };
    } catch {
      sqliteFileStat = null;
    }
  }

  const manifestPath = safeResolve(dir, 'manifest.json');
  const manifestRes = manifestPath
    ? await readCachedJson(manifestPath, (raw) => v.parse(ManifestSchema, raw))
    : null;

  const fileIndex = new Map(rootFiles.map((f) => [f.name, f]));

  const datasetsMap = new Map<
    string,
    ManifestDataset & { size: number | null; mtimeIso: string | null }
  >();

  for (const d of manifestRes?.data.datasets ?? []) {
    const fi = fileIndex.get(d.file);
    datasetsMap.set(d.file, {
      ...d,
      size: fi?.size ?? null,
      mtimeIso: fi?.mtimeIso ?? d.updatedAt ?? null,
    });
  }

  for (const fi of rootFiles) {
    if (fi.name === 'manifest.json') continue;
    if (datasetsMap.has(fi.name)) continue;
    const isJoint = fi.name === 'v7-joint-rules-audience.json';
    const isLoops = fi.name === 'loops.json';
    datasetsMap.set(fi.name, {
      id: fi.name.replace(/\.json$/, ''),
      file: fi.name,
      title: isJoint
        ? 'v7 Joint Rules × BGG Audience Matrix'
        : isLoops
          ? 'Discovery Loops Chronicle'
          : fi.name.replace(/\.json$/, '').replaceAll('-', ' '),
      owner: isJoint || isLoops ? 'rules' : 'peer',
      kind: isJoint ? 'joint-matrix' : isLoops ? 'loops' : 'dataset',
      description: isJoint
        ? '3,385 exact CRN configs scored by AlphaZero v7 and BGG telemetryBridge.'
        : isLoops
          ? 'Loop-by-loop baseline discoveries and queued next hypotheses.'
          : 'Auto-discovered JSON dataset in lllab-data/.',
      size: fi.size,
      mtimeIso: fi.mtimeIso,
    });
  }

  if (sqliteFileStat && !datasetsMap.has(V9_SQLITE_FILENAME)) {
    datasetsMap.set(V9_SQLITE_FILENAME, {
      id: 'v9-sweep-sqlite',
      file: V9_SQLITE_FILENAME,
      title: 'Live Bayesian SQLite Store (WAL)',
      owner: 'rules',
      kind: 'joint-matrix',
      description: 'Live WAL SQLite store with measured configs, target curves, and ridge models.',
      size: sqliteFileStat.size,
      mtimeIso: sqliteFileStat.mtimeIso,
    });
  }

  const pagesMap = new Map<string, ManifestPage>();
  for (const p of manifestRes?.data.pages ?? []) {
    if (p.supersededBy) continue;
    pagesMap.set(p.slug, {
      ...p,
      section: resolveReportSection(p),
    });
  }
  const missingPageFiles = pageFiles.filter((pf) => !pagesMap.has(pf.name.replace(/\.json$/, '')));
  const loadedPages = await Promise.all(
    missingPageFiles.map(async (pf) => {
      const full = safeResolve(path.join(dir, 'pages'), pf.name);
      if (!full) return null;
      const loaded = await readCachedJson(full, (raw) => v.parse(DynamicPageSpecSchema, raw));
      return loaded ? { pf, spec: loaded.data } : null;
    }),
  );
  for (const item of loadedPages) {
    if (!item || item.spec.supersededBy) continue;
    pagesMap.set(item.pf.name.replace(/\.json$/, ''), {
      slug: item.spec.slug,
      title: item.spec.title,
      section: resolveReportSection(item.spec),
      subsection: item.spec.subsection,
      owner: item.spec.owner,
      summary: item.spec.summary ?? item.spec.lead,
      generatedAt: item.spec.generatedAt ?? item.spec.updatedAt,
      specFile: `pages/${item.pf.name}`,
    });
  }

  const hasCalibrationReportData =
    Boolean(getLoadedCqrRuntimeModel()) ||
    audienceFiles.some((f) => FRONTIER_AUDIENCE_FILES.has(f.name));
  if (hasCalibrationReportData && !pagesMap.has('audience-calibration')) {
    pagesMap.set('audience-calibration', {
      slug: 'audience-calibration',
      title: 'Audience Calibration & Market Comparables',
      section: 'rules',
      owner: 'audience',
    });
  }

  const soloRulesReport = loadSoloRulesReport();
  if (soloRulesReport && !pagesMap.has('solo-rules')) {
    pagesMap.set('solo-rules', {
      slug: 'solo-rules',
      title: soloRulesReport.title,
      section: 'rules',
      owner: 'rules',
      generatedAt: soloRulesReport.updatedAt || undefined,
    });
  }

  const sqlitePart = sqliteFileStat
    ? `${V9_SQLITE_FILENAME}:${sqliteFileStat.size}:${Math.floor(sqliteFileStat.mtimeMs)}`
    : null;

  const pickRoot = (names: ReadonlySet<string>) =>
    rootFiles.filter((f) => names.has(f.name)).map((f) => statPart('', f));
  const pickAudience = (names: ReadonlySet<string>) =>
    audienceFiles.filter((f) => names.has(f.name)).map((f) => statPart('a/', f));

  const overviewParts = [
    ...(sqlitePart ? [sqlitePart] : []),
    ...pickRoot(
      new Set([
        'v7-joint-rules-audience.json',
        'sweep-status.json',
        'sweep-config.json',
        'priority-requests.json',
      ]),
    ),
    ...pickAudience(OVERVIEW_AUDIENCE_FILES),
  ];
  const rulesParts = [
    ...(sqlitePart ? [sqlitePart] : []),
    ...pickRoot(
      new Set(['v7-joint-rules-audience.json', 'sweep-status.json', 'priority-requests.json']),
    ),
    ...pickAudience(TUNER_AUDIENCE_FILES),
  ];
  const progressParts = [
    ...(sqlitePart ? [sqlitePart] : []),
    ...pickRoot(new Set(['loops.json', 'sweep-status.json', 'sweep-config.json'])),
  ];
  const ablationsParts = ablationFiles.map((f) => statPart('ab/', f));
  const rolesParts = pickAudience(ROLE_STUDIO_FILES);
  const roleRateParts = pickAudience(ROLE_RATE_FILES);
  const iconsParts = pickAudience(ICON_STUDIO_FILES);
  const manifestParts = [
    ...pickRoot(new Set(['manifest.json', SOLO_RULES_REPORT_FILENAME])),
    ...pageFiles.map((f) => statPart('p/', f)),
  ];

  const screens: ScreenFingerprints = {
    overview: overviewParts.join('|') || 'empty',
    rules: rulesParts.join('|') || 'empty',
    progress: progressParts.join('|') || 'empty',
    ablations: ablationsParts.join('|') || 'empty',
    solo: getSoloFingerprint(),
    roles: rolesParts.join('|') || 'empty',
    roleRate: roleRateParts.join('|') || 'empty',
    icons: iconsParts.join('|') || 'empty',
    manifest: manifestParts.join('|') || 'empty',
  };

  const fingerprint =
    [
      ...rootFiles.map((f) => statPart('', f)),
      ...(sqlitePart ? [sqlitePart] : []),
      ...audienceFiles.map((f) => statPart('a/', f)),
      ...ablationFiles.map((f) => statPart('ab/', f)),
      ...pageFiles.map((f) => statPart('p/', f)),
    ].join('|') || 'empty';

  const latestMtime =
    [
      ...rootFiles.map((f) => f.mtimeIso),
      ...(sqliteFileStat ? [sqliteFileStat.mtimeIso] : []),
      ...audienceFiles.map((f) => f.mtimeIso),
      ...ablationFiles.map((f) => f.mtimeIso),
      ...pageFiles.map((f) => f.mtimeIso),
    ]
      .toSorted()
      .at(-1) ?? null;

  return {
    dataDir: dir,
    fingerprint,
    screens,
    updatedAt: manifestRes?.data.updatedAt ?? latestMtime,
    datasets: [...datasetsMap.values()],
    pages: [...pagesMap.values()],
    hasManifestFile: manifestRes !== null,
  };
}

export async function loadDynamicPage(slug: string): Promise<DynamicPageSpec | null> {
  if (!/^[a-z0-9-]+$/i.test(slug)) return null;
  const manifest = await loadManifest();
  const entry = manifest.pages.find((p) => p.slug === slug);
  const relFile = entry?.specFile ?? `pages/${slug}.json`;
  const full = safeResolve(getDataDir(), relFile);
  if (!full) return null;
  const loaded = await readCachedJson(full, (raw) => v.parse(DynamicPageSpecSchema, raw));
  return loaded?.data ?? null;
}
