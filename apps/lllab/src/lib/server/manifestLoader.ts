import 'server-only';
import { stat } from 'node:fs/promises';
import path from 'node:path';
import * as v from 'valibot';
import {
  DynamicPageSpecSchema,
  ManifestSchema,
  type DynamicPageSpec,
  type ManifestDataset,
  type ManifestPage,
} from '~/lib/domain/schemas';
import { getDataDir, listJsonFiles, readCachedJson, safeResolve } from './dataRoot';
import { V9_SQLITE_FILENAME } from './v9SqliteLoader';

const IGNORED_AUDIENCE_FILES = new Set([
  'user-role-selections-live.json',
  'queued-role-gen-request.json',
  'queued-role-gen-status.json',
]);

export interface ResolvedManifest {
  readonly dataDir: string;
  readonly fingerprint: string;
  readonly rulesFingerprint: string;
  readonly audienceFingerprint: string;
  readonly pagesFingerprint: string;
  readonly updatedAt: string | null;
  readonly datasets: readonly (ManifestDataset & {
    size: number | null;
    mtimeIso: string | null;
  })[];
  readonly pages: readonly ManifestPage[];
  readonly hasManifestFile: boolean;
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

  // Explicitly stat v9-sweep.sqlite + -wal so liveSync detects every WAL commit immediately!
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
      title: 'v9 Live Bayesian SQLite Store (WAL)',
      owner: 'rules',
      kind: 'joint-matrix',
      description: 'Live WAL SQLite store with measured configs, top surrogates, and ridge models.',
      size: sqliteFileStat.size,
      mtimeIso: sqliteFileStat.mtimeIso,
    });
  }

  const pagesMap = new Map<string, ManifestPage>();
  for (const p of manifestRes?.data.pages ?? []) {
    pagesMap.set(p.slug, p);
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
    if (!item) continue;
    pagesMap.set(item.pf.name.replace(/\.json$/, ''), {
      slug: item.spec.slug,
      title: item.spec.title,
      owner: item.spec.owner,
      summary: item.spec.lead,
      specFile: `pages/${item.pf.name}`,
    });
  }

  const rulesParts = [
    ...rootFiles.map((f) => `${f.name}:${f.size}:${Math.floor(f.mtimeMs)}`),
    ...(sqliteFileStat
      ? [`${V9_SQLITE_FILENAME}:${sqliteFileStat.size}:${Math.floor(sqliteFileStat.mtimeMs)}`]
      : []),
  ];
  const audienceParts = audienceFiles.map((f) => `a/${f.name}:${f.size}:${Math.floor(f.mtimeMs)}`);
  const pageParts = pageFiles.map((f) => `p/${f.name}:${f.size}:${Math.floor(f.mtimeMs)}`);
  const rulesFingerprint = rulesParts.join('|') || 'empty';
  const audienceFingerprint = audienceParts.join('|') || 'empty';
  const pagesFingerprint = pageParts.join('|') || 'empty';
  const fingerprint = [...rulesParts, ...audienceParts, ...pageParts].join('|') || 'empty';

  const latestMtime =
    [
      ...rootFiles.map((f) => f.mtimeIso),
      ...(sqliteFileStat ? [sqliteFileStat.mtimeIso] : []),
      ...audienceFiles.map((f) => f.mtimeIso),
      ...pageFiles.map((f) => f.mtimeIso),
    ]
      .toSorted()
      .at(-1) ?? null;

  return {
    dataDir: dir,
    fingerprint,
    rulesFingerprint,
    audienceFingerprint,
    pagesFingerprint,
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
