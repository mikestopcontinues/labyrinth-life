'use server';

import { execFile, spawn } from 'node:child_process';
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import * as v from 'valibot';
import { buildLandscapeIndex, computeParetoFrontier, findEbPeaks } from '~/lib/domain/landscape';
import { isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';
import {
  loadIconStudioData,
  loadRoleStudioData,
  loadSimsBundle,
} from '~/lib/server/audienceLoader';
import { getLoadedCqrRuntimeModel } from '~/lib/server/cqrRuntimeScorer';
import { formatBytes, getAudienceWorktreeDir, getDataDir } from '~/lib/server/dataRoot';
import {
  extractConfigDetail,
  loadConfigDetailsForEpoch,
  loadJointDataset,
  loadTunerNeighborhoodForEpoch,
} from '~/lib/server/jointLoader';
import { loadLoops } from '~/lib/server/loopsLoader';
import { loadDynamicPage, loadManifest } from '~/lib/server/manifestLoader';
import { loadSweepData, writeSweepConfig } from '~/lib/server/sweepLoader';

export async function fetchManifest() {
  return loadManifest();
}

export async function fetchFrontierData(epoch: DatasetEpoch | null = null) {
  const resolvedEpoch = epoch ?? undefined;
  const [joint, loops, sims] = await Promise.all([
    loadJointDataset(resolvedEpoch),
    loadLoops(),
    loadSimsBundle(),
  ]);

  if (!joint) {
    return {
      ready: false as const,
      epoch: resolvedEpoch ?? 'v7',
      availableEpochs: [] as DatasetEpoch[],
      bayesianRun: null,
      loops: loops?.loops ?? null,
      backtestSummary: null,
    };
  }

  const records = joint.summaryRecords;
  const index = buildLandscapeIndex(records);
  const stdEligible = records.filter(
    (r) => r.axes.board === 'open' && r.coherent && r.okAll && !isZeroTensionHazard(r.axes.hazards),
  );
  const frontier = computeParetoFrontier(stdEligible);
  const peaks = findEbPeaks(records, index, 10);

  const initialDetails: Record<string, JointConfigDetail> = {};
  const seedKeys = new Set<string>();
  for (const r of frontier) seedKeys.add(r.key);
  for (const p of peaks.slice(0, 5)) seedKeys.add(p.record.key);
  const w3 = records.find((r) => r.tags.includes('W3') && r.axes.board === 'open');
  if (w3) seedKeys.add(w3.key);
  if (joint.dataset.bayesianRun?.topConfigKey) {
    seedKeys.add(joint.dataset.bayesianRun.topConfigKey);
  }
  if (records[0]) seedKeys.add(records[0].key);
  if (joint.isSqlite) {
    Object.assign(initialDetails, await loadConfigDetailsForEpoch([...seedKeys], joint.epoch));
  } else {
    for (const k of seedKeys) {
      const full = joint.byKey.get(k);
      if (full) initialDetails[k] = extractConfigDetail(full);
    }
  }

  const coherentCount = records.filter((r) => r.coherent).length;
  const passingCount = records.filter((r) => r.coherent && r.okAll).length;
  const maxAvgN = records.reduce((m, r) => Math.max(m, r.ai.avgN), 0);
  const minAvgN = records.reduce((m, r) => Math.min(m, r.ai.avgN), Infinity);
  const latestLoop = loops?.loops.loops.at(-1) ?? null;

  const topBgg = records
    .filter((r) => r.coherent && r.okAll)
    .toSorted((a, b) => b.audience.coalition - a.audience.coalition)
    .slice(0, 15);
  const topHazardCounts = new Map<string, number>();
  for (const r of topBgg) {
    topHazardCounts.set(r.axes.hazards, (topHazardCounts.get(r.axes.hazards) ?? 0) + 1);
  }
  const topHazardEntry = [...topHazardCounts.entries()].toSorted((a, b) => b[1] - a[1])[0] ?? [
    'physical-only',
    0,
  ];
  const topJoint =
    records
      .filter((r) => r.coherent && r.okAll)
      .toSorted((a, b) => b.jointScore - a.jointScore)[0] ?? null;

  const btRaw = sims.backtest?.cohortMatrixValidation;
  const bt =
    btRaw !== null && typeof btRaw === 'object' && !Array.isArray(btRaw)
      ? {
          unseenCohortRatingPearsonR:
            'unseenCohortRatingPearsonR' in btRaw &&
            typeof btRaw.unseenCohortRatingPearsonR === 'number'
              ? btRaw.unseenCohortRatingPearsonR
              : undefined,
          gamesEvaluated:
            'gamesEvaluated' in btRaw && typeof btRaw.gamesEvaluated === 'number'
              ? btRaw.gamesEvaluated
              : undefined,
        }
      : undefined;

  const cqrRuntime = getLoadedCqrRuntimeModel();
  const cqrCalibrationSummary = cqrRuntime
    ? {
        corpusSize: cqrRuntime.corpusSize,
        reviewsCount: cqrRuntime.withinGameReviewModel.totalSubstantiveComments,
        cvPearsonR: cqrRuntime.cvPearsonR,
        cvRSquared: cqrRuntime.cvRSquared,
        oofCoverage80Pct: cqrRuntime.oofCoverage80Pct,
        oofCoverage90Pct: cqrRuntime.oofCoverage90Pct,
      }
    : null;

  return {
    ready: true as const,
    epoch: joint.epoch,
    availableEpochs: joint.availableEpochs,
    bayesianRun: joint.dataset.bayesianRun ?? null,
    model: joint.dataset.model ?? null,
    sourceFile: joint.sourceFile,
    cqrCalibrationSummary,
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
    initialDetails,
    keyDiscoveries: latestLoop?.keyDiscoveries ?? [],
  };
}

export async function fetchTunerData(epoch: DatasetEpoch | null = null) {
  const resolvedEpoch = epoch ?? undefined;
  const joint = await loadJointDataset(resolvedEpoch);
  if (!joint) {
    return {
      ready: false as const,
      epoch: resolvedEpoch ?? 'v7',
      availableEpochs: [] as DatasetEpoch[],
      bayesianRun: null,
      model: null,
      sourceFile: null,
      records: [],
      initialDetails: {} as Record<string, JointConfigDetail>,
      activeSweepConfig: null,
      generatedAt: null,
    };
  }
  const records = joint.summaryRecords;
  const initialDetails: Record<string, JointConfigDetail> = {};
  const w3 = records.find(
    (r) =>
      r.coherent &&
      r.okAll &&
      r.tags.includes('W3') &&
      r.axes.board === 'open' &&
      r.axes.hazards === 'physical-only',
  );
  const seedKeys = new Set<string>();
  if (joint.dataset.bayesianRun?.topConfigKey) {
    seedKeys.add(joint.dataset.bayesianRun.topConfigKey);
  }
  if (w3) seedKeys.add(w3.key);
  if (records[0]) seedKeys.add(records[0].key);
  for (const r of records) {
    if (r.jointParetoStd) seedKeys.add(r.key);
  }
  if (joint.isSqlite) {
    Object.assign(initialDetails, await loadConfigDetailsForEpoch([...seedKeys], joint.epoch));
  } else {
    for (const k of seedKeys) {
      const full = joint.byKey.get(k);
      if (full) initialDetails[k] = extractConfigDetail(full);
    }
  }
  return {
    ready: true as const,
    epoch: joint.epoch,
    availableEpochs: joint.availableEpochs,
    bayesianRun: joint.dataset.bayesianRun ?? null,
    model: joint.dataset.model ?? null,
    sourceFile: joint.sourceFile,
    records,
    initialDetails,
    activeSweepConfig: joint.activeSweepConfig ?? null,
    generatedAt: joint.dataset.generatedAt,
  };
}

export async function fetchConfigDetails(
  keys: readonly string[],
  epoch: DatasetEpoch | null = null,
): Promise<Record<string, JointConfigDetail>> {
  return loadConfigDetailsForEpoch(keys, epoch ?? undefined);
}

export async function fetchTunerNeighborhood(
  focusKeys: readonly string[],
  epoch: DatasetEpoch | null = null,
) {
  return loadTunerNeighborhoodForEpoch(focusKeys, epoch ?? undefined);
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

export async function fetchSweepData() {
  return loadSweepData();
}

export async function saveSweepConfig(config: unknown) {
  return writeSweepConfig(config);
}

const execFileAsync = promisify(execFile);

const CustomRoleEvalResponseSchema = v.object({
  ok: v.optional(v.boolean()),
  error: v.optional(v.string()),
  elapsedMs: v.optional(v.number()),
  optionCountOnCard: v.optional(v.number()),
  formatted: v.optional(
    v.object({
      flatName: v.string(),
      printName: v.string(),
      minClearanceMm: v.number(),
      lineCount: v.number(),
      preservedExplicitLineBreaks: v.boolean(),
    }),
  ),
  savedOption: v.optional(
    v.object({
      optionNumber: v.number(),
      isOriginal: v.boolean(),
      isCoordinateAscentOptimal: v.optional(v.boolean()),
      isPriorSuggestion: v.optional(v.boolean()),
      isUserCustom: v.optional(v.boolean()),
      mechanism: v.optional(v.string()),
      authorModel: v.optional(v.string()),
      flatName: v.string(),
      printName: v.string(),
      minClearanceMm: v.number(),
      composite100: v.number(),
      deltaVsOriginal100: v.number(),
      meanPunch10: v.number(),
      meanAppeal10: v.number(),
      raw10: v.object({
        grok: v.number(),
        fable: v.number(),
        astra: v.number(),
        carbon: v.number(),
        decision2: v.number(),
      }),
      notes: v.object({
        grok: v.optional(v.string()),
        fable: v.optional(v.string()),
        astra: v.optional(v.string()),
        carbon: v.optional(v.string()),
      }),
      punchNote: v.optional(v.string()),
    }),
  ),
});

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
): Promise<
  Pick<CustomRoleEvaluationResult, 'savedOption' | 'formatted' | 'elapsedMs' | 'optionCountOnCard'>
> {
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

  const audienceWorktree = getAudienceWorktreeDir();
  const tsxBin = path.join(audienceWorktree, 'node_modules', '.bin', 'tsx');
  const evalScript = path.join(audienceWorktree, 'src', 'commands', 'evaluateCustomRole.sh.ts');

  let stdout = '';
  let stderr = '';
  try {
    const res = await execFileAsync(tsxBin, [evalScript, '--card', cardId, '--text', trimmed], {
      cwd: audienceWorktree,
      timeout: 150_000,
      maxBuffer: 4 * 1024 * 1024,
    });
    stdout = res.stdout ?? '';
    stderr = res.stderr ?? '';
  } catch (err) {
    const errObj = err !== null && typeof err === 'object' ? err : {};
    const stderrTxt = 'stderr' in errObj && typeof errObj.stderr === 'string' ? errObj.stderr : '';
    const stdoutTxt = 'stdout' in errObj && typeof errObj.stdout === 'string' ? errObj.stdout : '';
    const messageTxt = err instanceof Error ? err.message : '';
    const detail = (stderrTxt || stdoutTxt || messageTxt || 'Unknown error').trim().slice(-400);
    throw new Error(`Evaluation failed: ${detail}`, { cause: err });
  }

  const lines = stdout
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.startsWith('{'));
  const jsonLine = lines.at(-1);
  if (!jsonLine) {
    throw new Error(
      `Evaluator returned no JSON output.${stderr ? ` ${stderr.trim().slice(-240)}` : ''}`,
    );
  }

  const parsedRaw: unknown = JSON.parse(jsonLine);
  const parsed = v.parse(CustomRoleEvalResponseSchema, parsedRaw);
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

const QueuedGenStatusSchema = v.object({
  jobId: v.string(),
  state: v.picklist(['idle', 'running', 'succeeded', 'failed', 'cancelled']),
  pid: v.optional(v.number()),
  startedAt: v.string(),
  updatedAt: v.string(),
  finishedAt: v.optional(v.string()),
  cardIds: v.array(v.string()),
  ideasPerCardTarget: v.number(),
  phase: v.picklist(['starting', 'pitching', 'formatting', 'scoring', 'saving', 'done', 'error']),
  phaseLabel: v.string(),
  completedUnits: v.number(),
  totalUnits: v.number(),
  cardsUpdated: v.optional(v.number()),
  ideasAddedTotal: v.optional(v.number()),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
  error: v.optional(v.string()),
});

export type QueuedGenStatus = v.InferOutput<typeof QueuedGenStatusSchema>;

const StartQueuedGenInputSchema = v.object({
  cardIds: v.pipe(
    v.array(v.pipe(v.string(), v.regex(/^base-\d{3}$/))),
    v.minLength(1),
    v.maxLength(120),
  ),
  ideasPerCard: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12))),
  activeFlatNamesByCard: v.optional(v.record(v.string(), v.string())),
});

function isPidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return (
      err !== null &&
      typeof err === 'object' &&
      'code' in err &&
      (err as { code?: unknown }).code === 'EPERM'
    );
  }
}

async function writeJsonAtomic(targetPath: string, value: unknown): Promise<void> {
  await mkdir(path.dirname(targetPath), { recursive: true });
  const tmpPath = `${targetPath}.${process.pid}.${Date.now()}.tmp`;
  await writeFile(tmpPath, `${JSON.stringify(value, null, 2)}\n`, 'utf8');
  await rename(tmpPath, targetPath);
}

function getQueuedGenPaths(): { audienceDir: string; requestPath: string; statusPath: string } {
  const audienceDir = path.join(getDataDir(), 'audience');
  return {
    audienceDir,
    requestPath: path.join(audienceDir, 'queued-role-gen-request.json'),
    statusPath: path.join(audienceDir, 'queued-role-gen-status.json'),
  };
}

export async function getQueuedRoleGenerationStatus(): Promise<QueuedGenStatus | null> {
  const { statusPath } = getQueuedGenPaths();
  let rawText: string;
  try {
    rawText = await readFile(statusPath, 'utf8');
  } catch {
    return null;
  }

  let parsed: QueuedGenStatus;
  try {
    const raw: unknown = JSON.parse(rawText);
    const res = v.safeParse(QueuedGenStatusSchema, raw);
    if (!res.success) return null;
    parsed = res.output;
  } catch {
    return null;
  }

  if (parsed.state === 'running' && typeof parsed.pid === 'number' && !isPidAlive(parsed.pid)) {
    const now = new Date().toISOString();
    const failed: QueuedGenStatus = {
      ...parsed,
      state: 'failed',
      phase: 'error',
      phaseLabel: 'Generator process exited unexpectedly.',
      error: 'Background generator process exited unexpectedly.',
      updatedAt: now,
      finishedAt: now,
    };
    await writeJsonAtomic(statusPath, failed);
    return failed;
  }

  return parsed;
}

export async function startGenerateQueuedRoleIdeas(input: {
  cardIds: readonly string[];
  ideasPerCard?: number;
  activeFlatNamesByCard?: Record<string, string>;
}): Promise<QueuedGenStatus> {
  const uniqueIds = [...new Set(input.cardIds)];
  const parsedInput = v.parse(StartQueuedGenInputSchema, {
    cardIds: uniqueIds,
    ideasPerCard: input.ideasPerCard,
    activeFlatNamesByCard: input.activeFlatNamesByCard,
  });

  const existing = await getQueuedRoleGenerationStatus();
  if (existing?.state === 'running') {
    return existing;
  }

  const ideasPerCard = parsedInput.ideasPerCard ?? 6;
  const { audienceDir, requestPath, statusPath } = getQueuedGenPaths();
  await mkdir(audienceDir, { recursive: true });

  const now = new Date().toISOString();
  const jobId = `qgen-${Date.now()}`;

  await writeJsonAtomic(requestPath, {
    jobId,
    cardIds: parsedInput.cardIds,
    ideasPerCard,
    activeFlatNamesByCard: parsedInput.activeFlatNamesByCard ?? {},
  });

  const audienceWorktree = getAudienceWorktreeDir();
  const tsxBin = path.join(audienceWorktree, 'node_modules', '.bin', 'tsx');
  const genScript = path.join(audienceWorktree, 'src', 'commands', 'generateQueuedRoleIdeas.sh.ts');

  const child = spawn(tsxBin, [genScript, '--request', requestPath, '--status', statusPath], {
    cwd: audienceWorktree,
    detached: true,
    stdio: 'ignore',
  });
  child.unref();

  const initialStatus: QueuedGenStatus = {
    jobId,
    state: 'running',
    pid: child.pid,
    startedAt: now,
    updatedAt: now,
    cardIds: parsedInput.cardIds,
    ideasPerCardTarget: ideasPerCard,
    phase: 'starting',
    phaseLabel: `Starting 4-writer brainstorm for ${parsedInput.cardIds.length} queued card${parsedInput.cardIds.length === 1 ? '' : 's'}…`,
    completedUnits: 0,
    totalUnits: 10,
  };
  await writeJsonAtomic(statusPath, initialStatus);
  return initialStatus;
}

export async function cancelQueuedRoleIdeaGeneration(): Promise<QueuedGenStatus | null> {
  const { statusPath } = getQueuedGenPaths();
  const current = await getQueuedRoleGenerationStatus();
  if (!current) return null;

  if (current.state === 'running' && typeof current.pid === 'number' && isPidAlive(current.pid)) {
    try {
      process.kill(current.pid, 'SIGTERM');
    } catch {
      // process may have exited between check and signal
    }
  }

  const now = new Date().toISOString();
  const cancelled: QueuedGenStatus = {
    ...current,
    state: 'cancelled',
    phase: 'done',
    phaseLabel: 'Generation cancelled.',
    updatedAt: now,
    finishedAt: now,
  };
  await writeJsonAtomic(statusPath, cancelled);
  return cancelled;
}
