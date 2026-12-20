'use server';

import { execFile } from 'node:child_process';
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
import { formatBytes } from '$lib/server/dataRoot';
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
