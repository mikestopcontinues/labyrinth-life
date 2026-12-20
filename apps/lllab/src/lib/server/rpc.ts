'use server';

import { execFile } from 'node:child_process';
import { mkdir, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import {
  buildLandscapeIndex,
  computeParetoFrontier,
  findEbPeaks,
} from '$lib/domain/landscape';
import {
  loadIconStudioData,
  loadRoleStudioData,
  loadSimsBundle,
} from '$lib/server/audienceLoader';
import { formatBytes, getDataDir } from '$lib/server/dataRoot';
import { loadJointDataset } from '$lib/server/jointLoader';
import { loadLoops } from '$lib/server/loopsLoader';
import { loadDynamicPage, loadManifest } from '$lib/server/manifestLoader';

export async function fetchManifest() {
  return loadManifest();
}

export async function fetchFrontierData() {
  const [joint, loops, sims] = await Promise.all([
    loadJointDataset(),
    loadLoops(),
    loadSimsBundle(),
  ]);

  if (!joint) {
    return {
      ready: false as const,
      loops: loops?.loops ?? null,
      backtestSummary: null,
    };
  }

  const records = joint.dataset.records;
  const index = buildLandscapeIndex(records);
  const stdEligible = records.filter(
    (r) => r.axes.board === 'open' && r.coherent && r.okAll,
  );
  const frontier = computeParetoFrontier(stdEligible);
  const peaks = findEbPeaks(records, index, 10);

  const coherentCount = records.filter((r) => r.coherent).length;
  const passingCount = records.filter((r) => r.coherent && r.okAll).length;
  const maxAvgN = records.reduce((m, r) => Math.max(m, r.ai.avgN), 0);
  const minAvgN = records.reduce((m, r) => Math.min(m, r.ai.avgN), Infinity);
  const latestLoop = loops?.loops.loops.at(-1) ?? null;

  const topBgg = [...records]
    .filter((r) => r.coherent && r.okAll)
    .sort((a, b) => b.audience.coalition - a.audience.coalition)
    .slice(0, 15);
  const topHazardCounts = new Map<string, number>();
  for (const r of topBgg) {
    topHazardCounts.set(r.axes.hazards, (topHazardCounts.get(r.axes.hazards) ?? 0) + 1);
  }
  const topHazardEntry = [...topHazardCounts.entries()].sort((a, b) => b[1] - a[1])[0] ?? [
    'physical-only',
    0,
  ];
  const topJoint =
    [...records]
      .filter((r) => r.coherent && r.okAll)
      .sort((a, b) => b.jointScore - a.jointScore)[0] ?? null;

  const bt = sims.backtest?.cohortMatrixValidation as
    | { unseenCohortRatingPearsonR?: number; gamesEvaluated?: number }
    | undefined;

  return {
    ready: true as const,
    meta: {
      generatedAt: joint.dataset.generatedAt,
      totalConfigs: joint.dataset.totalConfigs,
      coherentCount,
      passingCount,
      cumulativeGames: latestLoop?.cumulativeGames ?? 633316,
      minAvgN,
      maxAvgN,
      latestLoopName: latestLoop?.name ?? null,
      latestLoopNumber: latestLoop?.loop ?? 0,
      audienceModelCommit: latestLoop?.audienceModelCommit ?? null,
      leadingHazard: topHazardEntry[0],
      leadingHazardTop15Count: topHazardEntry[1],
      topJointScore: topJoint?.jointScore ?? null,
      topJointLabel: topJoint?.label ?? null,
    },
    backtestSummary: bt
      ? {
          pearsonR: bt.unseenCohortRatingPearsonR ?? 0,
          gamesEvaluated: bt.gamesEvaluated ?? 50,
        }
      : null,
    records,
    frontier,
    peaks,
    keyDiscoveries: latestLoop?.keyDiscoveries ?? [],
  };
}

export async function fetchTunerData() {
  const joint = await loadJointDataset();
  if (!joint) {
    return {
      ready: false as const,
      records: [],
      generatedAt: null,
    };
  }
  return {
    ready: true as const,
    records: joint.dataset.records,
    generatedAt: joint.dataset.generatedAt,
  };
}

export async function fetchLoopsData() {
  const [loops, manifest] = await Promise.all([loadLoops(), loadManifest()]);
  return {
    loops: loops?.loops ?? null,
    loopsMtime: loops?.mtimeIso ?? null,
    datasets: manifest.datasets.map((d) => ({
      ...d,
      sizeLabel: d.size !== null ? formatBytes(d.size) : '—',
    })),
    dataDir: manifest.dataDir,
  };
}

export async function fetchSimsData() {
  const bundle = await loadSimsBundle();
  return { bundle };
}

export async function fetchRoleStudioData() {
  return loadRoleStudioData();
}

export async function fetchIconStudioData() {
  return loadIconStudioData();
}

export async function fetchDynamicPage(slug: string) {
  const spec = await loadDynamicPage(slug);
  return { spec };
}

const execFileAsync = promisify(execFile);
const AUDIENCE_WORKTREE = '/Users/mike/Code/labyrinth-life-audience';
const TSX_BIN = `${AUDIENCE_WORKTREE}/node_modules/.bin/tsx`;
const EVAL_CUSTOM_ROLE_SCRIPT = `${AUDIENCE_WORKTREE}/src/commands/evaluateCustomRole.sh.ts`;

export interface CustomRoleEvaluationResult {
  ok: true;
  dryRun: boolean;
  cardId: string;
  elapsedMs: number;
  formatted: {
    flatName: string;
    printName: string;
    minClearanceMm: number;
    lineCount: number;
    preservedExplicitLineBreaks: boolean;
  };
  savedOption: {
    optionNumber: number;
    isOriginal: boolean;
    isCoordinateAscentOptimal?: boolean;
    isPriorSuggestion?: boolean;
    isUserCustom?: boolean;
    mechanism?: string;
    authorModel?: string;
    flatName: string;
    printName: string;
    minClearanceMm: number;
    composite100: number;
    deltaVsOriginal100: number;
    meanPunch10: number;
    meanAppeal10: number;
    raw10: {
      grok: number;
      fable: number;
      astra: number;
      carbon: number;
      decision2: number;
    };
    notes: {
      grok?: string;
      fable?: string;
      astra?: string;
      carbon?: string;
    };
    punchNote?: string;
  };
  optionCountOnCard: number;
}

export async function evaluateAndAddCustomRole(
  cardId: string,
  customText: string,
): Promise<Pick<CustomRoleEvaluationResult, 'savedOption' | 'formatted' | 'elapsedMs' | 'optionCountOnCard'>> {
  if (!/^base-\d{3}$/.test(cardId)) {
    throw new Error(`Invalid card ID "${cardId}". Expected format base-NNN.`);
  }
  const trimmed = customText.trim();
  if (trimmed.length === 0) {
    throw new Error('Enter custom role text before evaluating.');
  }
  if (trimmed.length > 140) {
    throw new Error(`Custom role text is too long (${trimmed.length}/140 characters).`);
  }

  let stdout = '';
  let stderr = '';
  try {
    const res = await execFileAsync(
      TSX_BIN,
      [EVAL_CUSTOM_ROLE_SCRIPT, '--card', cardId, '--text', trimmed],
      {
        cwd: AUDIENCE_WORKTREE,
        timeout: 150_000,
        maxBuffer: 4 * 1024 * 1024,
      },
    );
    stdout = res.stdout ?? '';
    stderr = res.stderr ?? '';
  } catch (err) {
    const e = err as { stderr?: string; stdout?: string; message?: string };
    const detail = (e.stderr || e.stdout || e.message || 'Unknown error').trim().slice(-400);
    throw new Error(`Evaluation failed: ${detail}`);
  }

  const lines = stdout
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.startsWith('{'));
  const jsonLine = lines.at(-1);
  if (!jsonLine) {
    throw new Error(`Evaluator returned no JSON output.${stderr ? ` ${stderr.trim().slice(-240)}` : ''}`);
  }

  const parsed = JSON.parse(jsonLine) as Partial<CustomRoleEvaluationResult> & { error?: string };
  if (!parsed.ok || !parsed.savedOption || !parsed.formatted) {
    throw new Error(parsed.error ?? 'Evaluator returned an invalid payload.');
  }

  return {
    savedOption: parsed.savedOption,
    formatted: parsed.formatted,
    elapsedMs: parsed.elapsedMs ?? 0,
    optionCountOnCard: parsed.optionCountOnCard ?? 0,
  };
}

export interface RoleExplorerBrowserStateBackup {
  savedAt?: string;
  filter?: string;
  sort?: string;
  query?: string;
  viewMode?: string;
  chosenOption?: Record<string, number>;
  chosenFlatName?: Record<string, string>;
  customPrint?: Record<string, string>;
  queuedMap?: Record<string, boolean>;
}

export async function saveRoleExplorerBrowserState(
  payload: unknown,
): Promise<{ ok: true; skippedEmpty?: boolean; path?: string }> {
  if (!payload || typeof payload !== 'object' || Array.isArray(payload)) {
    throw new Error('Invalid browser state payload.');
  }
  const p = payload as RoleExplorerBrowserStateBackup;
  const chosenOption =
    p.chosenOption && typeof p.chosenOption === 'object' && !Array.isArray(p.chosenOption)
      ? p.chosenOption
      : {};
  const chosenFlatName =
    p.chosenFlatName && typeof p.chosenFlatName === 'object' && !Array.isArray(p.chosenFlatName)
      ? p.chosenFlatName
      : {};
  const customPrint =
    p.customPrint && typeof p.customPrint === 'object' && !Array.isArray(p.customPrint)
      ? p.customPrint
      : {};
  const queuedMap =
    p.queuedMap && typeof p.queuedMap === 'object' && !Array.isArray(p.queuedMap)
      ? p.queuedMap
      : {};

  const nonEmptyEntries =
    Object.keys(chosenOption).length +
    Object.keys(chosenFlatName).length +
    Object.keys(customPrint).length +
    Object.keys(queuedMap).length;
  if (nonEmptyEntries === 0) {
    return { ok: true, skippedEmpty: true };
  }

  const audienceDir = path.join(getDataDir(), 'audience');
  await mkdir(audienceDir, { recursive: true });
  const targetPath = path.join(audienceDir, 'user-role-selections-live.json');
  const tmpPath = `${targetPath}.${process.pid}.${Date.now()}.tmp`;

  const body = JSON.stringify(
    {
      savedAt: new Date().toISOString(),
      filter: typeof p.filter === 'string' ? p.filter : undefined,
      sort: typeof p.sort === 'string' ? p.sort : undefined,
      query: typeof p.query === 'string' ? p.query : undefined,
      viewMode: typeof p.viewMode === 'string' ? p.viewMode : undefined,
      chosenOption,
      chosenFlatName,
      customPrint,
      queuedMap,
    },
    null,
    2,
  );
  await writeFile(tmpPath, `${body}\n`, 'utf8');
  await rename(tmpPath, targetPath);
  return { ok: true, path: targetPath };
}
