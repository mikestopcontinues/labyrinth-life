'use server';

import { copyFile, mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import type {
  EvaluateCustomRoleJob,
  EvaluateCustomRolePayload,
  GenerateRoleIdeasJob,
  RoleJob,
  RoleJobsSnapshot,
} from '~/lib/domain/jobs';
import {
  buildLandscapeIndex,
  computeParetoFrontier,
  findEbPeaks,
  jointScoreValue,
} from '~/lib/domain/landscape';
import { isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { DatasetEpoch, JointConfigDetail } from '~/lib/domain/schemas';
import {
  loadIconCandidatesForPower,
  loadIconStudioData,
  loadOverviewAudienceSummary,
  loadRoleStudioData,
  loadRulesCalibrationStudies,
} from '~/lib/server/audienceLoader';
import { getLoadedCqrRuntimeModel } from '~/lib/server/cqrRuntimeScorer';
import { formatBytes, getDataDir } from '~/lib/server/dataRoot';
import {
  deleteHumanRoleRating,
  loadHumanRoleRaterBundle,
  saveHumanRoleRating,
} from '~/lib/server/humanRoleRaterStore';
import {
  cancelQueuedOrRunningRoleJob,
  enqueueCustomRoleEvaluationJob,
  enqueueQueuedRoleIdeasJob,
  listRoleJobsSnapshot,
} from '~/lib/server/jobWorkerClient';
import {
  enrichUiRecordsWithCqr,
  extractConfigDetail,
  loadConfigDetailsForEpoch,
  loadJointDataset,
  loadTunerNeighborhoodForEpoch,
  selectUiSummaryRecords,
} from '~/lib/server/jointLoader';
import { MAX_CLIENT_SUMMARY_RECORDS } from '~/lib/server/v9SqliteLoader';
import { loadLoops } from '~/lib/server/loopsLoader';
import { loadDynamicPage, loadManifest } from '~/lib/server/manifestLoader';
import {
  enqueuePriorityRequest,
  enqueuePriorityRequestsBatch,
  loadPriorityRequests,
  type EnqueuePriorityInput,
} from '~/lib/server/priorityRequestsStore';
import { loadSweepData, writeSweepConfig } from '~/lib/server/sweepLoader';

export async function fetchManifest() {
  return loadManifest();
}

/**
 * Single shared scatterplot pool builder used by BOTH Top Rulesets (`/rules/top`) and
 * Rule Tuner (`/rules/tuner`) so both pages plot the exact same enriched ruleset sample
 * and identical `2–6P × CQR` Pareto frontiers under every board & lens filter.
 */
function buildSharedRulesScatterPool(
  joint: NonNullable<Awaited<ReturnType<typeof loadJointDataset>>>,
) {
  const rawEnriched = enrichUiRecordsWithCqr(joint.summaryRecords, joint.cqrModelFingerprint);
  const allPassingNonZero = rawEnriched.filter(
    (r) => r.coherent && r.okAll && !isZeroTensionHazard(r.axes.hazards),
  );
  const globalFrontierKeys = new Set(
    computeParetoFrontier(allPassingNonZero, 'cqrBgg').map((r) => r.key),
  );
  const records = rawEnriched.map((r) =>
    r.jointParetoStd === globalFrontierKeys.has(r.key)
      ? r
      : { ...r, jointParetoStd: globalFrontierKeys.has(r.key) },
  );
  const passingRecords = records.filter(
    (r) => r.coherent && r.okAll && !isZeroTensionHazard(r.axes.hazards),
  );
  const frontier = computeParetoFrontier(passingRecords, 'cqrBgg');
  const index = buildLandscapeIndex(records);
  const peaks = findEbPeaks(records, index, 10);

  const w3 =
    records.find(
      (r) =>
        r.coherent &&
        r.okAll &&
        r.tags.includes('W3') &&
        r.axes.board === 'open' &&
        r.axes.hazards === 'physical-only',
    ) ??
    records.find((r) => r.tags.includes('W3') && r.axes.board === 'open') ??
    null;

  const topBgg = records
    .filter((r) => r.coherent && r.okAll)
    .toSorted(
      (a, b) =>
        (b.audience.cqrBgg ?? b.audience.coalition) - (a.audience.cqrBgg ?? a.audience.coalition),
    )
    .slice(0, 15);
  const topBreakout = records
    .filter((r) => r.coherent && r.okAll)
    .toSorted((a, b) => (b.audience.probBgg750 ?? 0) - (a.audience.probBgg750 ?? 0))
    .slice(0, 15);
  const topJoint =
    records
      .filter((r) => r.coherent && r.okAll)
      .toSorted((a, b) => jointScoreValue(b) - jointScoreValue(a))[0] ?? null;

  // Pin every 2–6P × CQR (rating + breakout) Pareto frontier across all boards and each individual board.
  const pinnedKeys = new Set<string>();
  for (const lens of ['cqrBgg', 'probBgg750'] as const) {
    for (const r of computeParetoFrontier(passingRecords, lens)) pinnedKeys.add(r.key);
    for (const boardVal of ['open', 'pm18', 'pm9', 'pm0'] as const) {
      const bPool = passingRecords.filter((r) => r.axes.board === boardVal);
      for (const r of computeParetoFrontier(bPool, lens)) pinnedKeys.add(r.key);
    }
  }
  for (const p of peaks) pinnedKeys.add(p.record.key);
  for (const b of topBgg) pinnedKeys.add(b.key);
  for (const b of topBreakout) pinnedKeys.add(b.key);
  if (topJoint) pinnedKeys.add(topJoint.key);
  if (joint.dataset.bayesianRun?.topConfigKey) {
    pinnedKeys.add(joint.dataset.bayesianRun.topConfigKey);
  }
  if (w3) pinnedKeys.add(w3.key);
  if (records[0]) pinnedKeys.add(records[0].key);

  const uiRecords = selectUiSummaryRecords(records, pinnedKeys, MAX_CLIENT_SUMMARY_RECORDS);
  const enrichedByKey = new Map(uiRecords.map((r) => [r.key, r]));
  const enrichedFrontier = frontier.map((r) => enrichedByKey.get(r.key) ?? r);
  const enrichedPeaks = peaks.map((p) => ({
    ...p,
    record: enrichedByKey.get(p.record.key) ?? p.record,
  }));

  return {
    records,
    uiRecords,
    frontier: enrichedFrontier,
    peaks: enrichedPeaks,
    w3,
    topBgg,
    topJoint,
  };
}

let cachedFrontierPayload: {
  cacheKey: string;
  payload: Awaited<ReturnType<typeof buildFrontierPayload>>;
} | null = null;

async function buildFrontierPayload(
  joint: NonNullable<Awaited<ReturnType<typeof loadJointDataset>>>,
  loops: Awaited<ReturnType<typeof loadLoops>>,
  rulesCalibration: Awaited<ReturnType<typeof loadRulesCalibrationStudies>>,
) {
  const { records, uiRecords, frontier, peaks, w3, topBgg, topJoint } =
    buildSharedRulesScatterPool(joint);

  const initialDetails: Record<string, JointConfigDetail> = {};
  const defaultSelectedKey = frontier.at(-2)?.key ?? frontier[0]?.key ?? uiRecords[0]?.key;
  const preloadDetailKeys = new Set<string>();
  if (defaultSelectedKey) preloadDetailKeys.add(defaultSelectedKey);
  if (w3) preloadDetailKeys.add(w3.key);

  if (joint.isSqlite) {
    Object.assign(
      initialDetails,
      await loadConfigDetailsForEpoch([...preloadDetailKeys], joint.epoch),
    );
  } else {
    for (const k of preloadDetailKeys) {
      const full = joint.byKey.get(k);
      if (full) initialDetails[k] = extractConfigDetail(full);
    }
  }

  const coherentCount =
    joint.totalCoherentConfigs && joint.totalCoherentConfigs > 0
      ? joint.totalCoherentConfigs
      : records.filter((r) => r.coherent).length;
  const passingCount =
    joint.totalPassingConfigs && joint.totalPassingConfigs > 0
      ? joint.totalPassingConfigs
      : records.filter((r) => r.coherent && r.okAll).length;
  const maxAvgN = records.reduce((m, r) => Math.max(m, r.ai.avgN), 0);
  const minAvgN = records.reduce((m, r) => Math.min(m, r.ai.avgN), Infinity);
  const latestLoop = loops?.loops.loops.at(-1) ?? null;

  const topHazardCounts = new Map<string, number>();
  for (const r of topBgg) {
    topHazardCounts.set(r.axes.hazards, (topHazardCounts.get(r.axes.hazards) ?? 0) + 1);
  }
  const topHazardEntry = [...topHazardCounts.entries()].toSorted((a, b) => b[1] - a[1])[0] ?? [
    'physical-only',
    0,
  ];

  const cqrRuntime = getLoadedCqrRuntimeModel();
  const cqrCalibrationSummary = cqrRuntime
    ? {
        corpusSize: cqrRuntime.corpusSize,
        transferCatalogSize: cqrRuntime.transferCatalogSize,
        standaloneCompetitiveCount: cqrRuntime.standaloneCompetitiveCount,
        reviewsCount: cqrRuntime.withinGameReviewModel.totalSubstantiveComments,
        ratingsDemeaned: cqrRuntime.withinGameReviewModel.totalRatingsDemeaned,
        cvPearsonR: cqrRuntime.cvPearsonR,
        cvRSquared: cqrRuntime.cvRSquared,
        oofCoverage80Pct: cqrRuntime.oofCoverage80Pct,
        oofCoverage90Pct: cqrRuntime.oofCoverage90Pct,
        reviewBetas: {
          apDowntime: cqrRuntime.withinGameReviewModel.apDowntimeBeta,
          chaosRandom: cqrRuntime.withinGameReviewModel.chaosRandomBeta,
          ruleClutter: cqrRuntime.withinGameReviewModel.ruleClutterBeta,
          flatToothless: cqrRuntime.withinGameReviewModel.flatToothlessBeta,
          takeThatMean: cqrRuntime.withinGameReviewModel.takeThatMeanBeta,
          visualPraise: cqrRuntime.withinGameReviewModel.visualPraiseBeta,
          agencyCombo: cqrRuntime.withinGameReviewModel.agencyComboBeta,
          goodChaosFun: cqrRuntime.withinGameReviewModel.goodChaosFunBeta,
        },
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
    rulesCalibration,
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
      topJointScore: topJoint ? jointScoreValue(topJoint) : null,
      topJointLabel: topJoint?.label ?? null,
    },
    records: uiRecords,
    frontier,
    peaks,
    initialDetails,
    keyDiscoveries: latestLoop?.keyDiscoveries ?? [],
  };
}

export async function fetchFrontierData(epoch: DatasetEpoch | null = null) {
  const resolvedEpoch = epoch ?? undefined;
  const [joint, loops, rulesCalibration] = await Promise.all([
    loadJointDataset(resolvedEpoch),
    loadLoops(),
    loadRulesCalibrationStudies(),
  ]);

  if (!joint) {
    return {
      ready: false as const,
      epoch: resolvedEpoch ?? 'v7',
      availableEpochs: [] as DatasetEpoch[],
      bayesianRun: null,
      loops: loops?.loops ?? null,
      rulesCalibration,
    };
  }

  const cqrRuntime = getLoadedCqrRuntimeModel();
  const cacheKey = [
    joint.epoch,
    joint.mtimeIso,
    joint.dataset.generatedAt,
    joint.summaryRecords.length,
    loops?.mtimeIso ?? 'none',
    cqrRuntime?.featureSpecHash ?? 'none',
    cqrRuntime?.generatedAt ?? 'none',
    rulesCalibration.cohorts.length,
  ].join('|');

  if (cachedFrontierPayload && cachedFrontierPayload.cacheKey === cacheKey) {
    return cachedFrontierPayload.payload;
  }

  const payload = await buildFrontierPayload(joint, loops, rulesCalibration);
  cachedFrontierPayload = { cacheKey, payload };
  return payload;
}

let cachedTunerPayload: {
  cacheKey: string;
  payload: Awaited<ReturnType<typeof buildTunerPayload>>;
} | null = null;

async function buildTunerPayload(joint: NonNullable<Awaited<ReturnType<typeof loadJointDataset>>>) {
  const { uiRecords, peaks, w3 } = buildSharedRulesScatterPool(joint);
  const topPeakKey = peaks[0]?.record.key ?? null;

  const initialDetails: Record<string, JointConfigDetail> = {};
  const defaultKey =
    joint.dataset.bayesianRun?.topConfigKey ?? w3?.key ?? topPeakKey ?? uiRecords[0]?.key;
  const preloadDetailKeys = new Set<string>();
  if (defaultKey) preloadDetailKeys.add(defaultKey);

  if (joint.isSqlite) {
    Object.assign(
      initialDetails,
      await loadConfigDetailsForEpoch([...preloadDetailKeys], joint.epoch),
    );
  } else {
    for (const k of preloadDetailKeys) {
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
    records: uiRecords,
    topPeakKey,
    initialDetails,
    activeSweepConfig: joint.activeSweepConfig ?? null,
    generatedAt: joint.dataset.generatedAt,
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
      topPeakKey: null as string | null,
      initialDetails: {} as Record<string, JointConfigDetail>,
      activeSweepConfig: null,
      generatedAt: null,
    };
  }
  const cqrRuntime = getLoadedCqrRuntimeModel();
  const cacheKey = [
    joint.epoch,
    joint.mtimeIso,
    joint.dataset.generatedAt,
    joint.summaryRecords.length,
    cqrRuntime?.featureSpecHash ?? 'none',
    cqrRuntime?.generatedAt ?? 'none',
  ].join('|');

  if (cachedTunerPayload && cachedTunerPayload.cacheKey === cacheKey) {
    return cachedTunerPayload.payload;
  }

  const payload = await buildTunerPayload(joint);
  cachedTunerPayload = { cacheKey, payload };
  return payload;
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

export async function fetchPriorityRequests() {
  return loadPriorityRequests();
}

export async function submitPriorityTargetRequest(input: EnqueuePriorityInput) {
  return enqueuePriorityRequest(input);
}

export async function submitPriorityTargetRequests(inputs: readonly EnqueuePriorityInput[]) {
  return enqueuePriorityRequestsBatch(inputs);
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

export async function fetchOverviewData() {
  const priorityReqs = loadPriorityRequests();
  const [joint, sweep, audienceSummary, raterBundle, manifest] = await Promise.all([
    loadJointDataset(),
    loadSweepData(),
    loadOverviewAudienceSummary(),
    loadHumanRoleRaterBundle(),
    loadManifest(),
  ]);

  let ruleset: {
    ready: boolean;
    epoch: DatasetEpoch;
    model: string | null;
    generatedAt: string | null;
    bayesianRun:
      | NonNullable<Awaited<ReturnType<typeof loadJointDataset>>>['dataset']['bayesianRun']
      | null;
    defaultKey: string | null;
    candidates: ReturnType<typeof enrichUiRecordsWithCqr>;
    initialDetails: Record<string, JointConfigDetail>;
  } = {
    ready: false,
    epoch: 'v9',
    model: null,
    generatedAt: null,
    bayesianRun: null,
    defaultKey: null,
    candidates: [],
    initialDetails: {},
  };

  if (joint) {
    const records = enrichUiRecordsWithCqr(joint.summaryRecords, joint.cqrModelFingerprint);
    const passingEligible = records.filter(
      (r) => r.coherent && r.okAll && !isZeroTensionHazard(r.axes.hazards),
    );
    const frontier = computeParetoFrontier(passingEligible, 'cqrBgg');
    const topJoint =
      records
        .filter((r) => r.coherent && r.okAll)
        .toSorted((a, b) => jointScoreValue(b) - jointScoreValue(a))[0] ?? null;
    const defaultKey =
      joint.dataset.bayesianRun?.topConfigKey ??
      topJoint?.key ??
      frontier.at(-2)?.key ??
      frontier[0]?.key ??
      records[0]?.key ??
      null;

    const pinned = new Set<string>();
    if (defaultKey) pinned.add(defaultKey);
    for (const r of frontier.slice(0, 12)) pinned.add(r.key);
    const candidates = selectUiSummaryRecords(records, pinned, 240);

    const initialDetails: Record<string, JointConfigDetail> = {};
    if (defaultKey) {
      if (joint.isSqlite) {
        Object.assign(initialDetails, await loadConfigDetailsForEpoch([defaultKey], joint.epoch));
      } else {
        const full = joint.byKey.get(defaultKey);
        if (full) initialDetails[defaultKey] = extractConfigDetail(full);
      }
    }

    ruleset = {
      ready: true,
      epoch: joint.epoch,
      model: joint.dataset.model ?? null,
      generatedAt: joint.dataset.generatedAt,
      bayesianRun: joint.dataset.bayesianRun ?? null,
      defaultKey,
      candidates,
      initialDetails,
    };
  }

  return {
    ruleset,
    sweep: {
      config: sweep.config,
      status: sweep.status,
      pendingPriorityCount: priorityReqs.length,
    },
    audience: audienceSummary,
    rater: {
      poolSize: raterBundle.pool?.roles.length ?? 0,
      totalRatings: raterBundle.store.ratings.length,
      ratersCount: new Set(raterBundle.store.ratings.map((r) => r.raterSlug)).size,
      updatedAt: raterBundle.store.updatedAt,
    },
    reports: {
      rulesCount: manifest.pages.filter((p) => p.section === 'rules').length,
      audienceCount: manifest.pages.filter((p) => p.section === 'audience').length,
    },
  };
}

export async function fetchRoleStudioData() {
  return loadRoleStudioData();
}

export async function fetchHumanRoleRaterData() {
  return loadHumanRoleRaterBundle();
}

export async function recordHumanRoleRating(input: unknown) {
  return saveHumanRoleRating(input);
}

export async function undoHumanRoleRating(input: unknown) {
  return deleteHumanRoleRating(input);
}

export async function fetchIconStudioData(initialPower: string | null = null) {
  return loadIconStudioData(initialPower ?? undefined);
}

export async function fetchIconCandidatesForPower(power: string) {
  return loadIconCandidatesForPower(power);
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
): Promise<{ ok: true; skippedEmpty?: boolean; skippedClobber?: boolean; path?: string }> {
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

  const incomingChosenCount = Object.keys(chosenOption).length;
  const nonEmptyEntries =
    incomingChosenCount +
    Object.keys(chosenFlatName).length +
    Object.keys(customPrint).length +
    Object.keys(queuedMap).length;
  if (nonEmptyEntries === 0) {
    return { ok: true, skippedEmpty: true };
  }

  const audienceDir = path.join(getDataDir(), 'audience');
  await mkdir(audienceDir, { recursive: true });
  const targetPath = path.join(audienceDir, 'user-role-selections-live.json');

  // Guard against a fresh/empty browser context (e.g. incognito or automated test) clobbering
  // an established live selections file on disk.
  try {
    const existingRaw: unknown = JSON.parse(await readFile(targetPath, 'utf8'));
    if (existingRaw && typeof existingRaw === 'object' && 'chosenOption' in existingRaw) {
      const existingChosen = existingRaw.chosenOption;
      if (existingChosen && typeof existingChosen === 'object' && !Array.isArray(existingChosen)) {
        const existingCount = Object.keys(existingChosen).length;
        if (existingCount >= 6 && incomingChosenCount <= Math.floor(existingCount * 0.3)) {
          return { ok: true, skippedClobber: true, path: targetPath };
        }
      }
    }
    const bakPath = path.join(audienceDir, 'user-role-selections-live.bak.json');
    await copyFile(targetPath, bakPath).catch(() => {});
  } catch {
    // No existing file yet — proceed cleanly
  }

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

export async function listRoleJobs(limit = 40): Promise<RoleJobsSnapshot> {
  return listRoleJobsSnapshot(limit);
}

export async function enqueueEvaluateCustomRole(input: EvaluateCustomRolePayload): Promise<{
  job: EvaluateCustomRoleJob;
  deduplicated: boolean;
}> {
  return enqueueCustomRoleEvaluationJob(input);
}

export async function enqueueGenerateRoleIdeas(input: {
  cardIds: readonly string[];
  ideasPerCard?: number;
  activeFlatNamesByCard?: Record<string, string>;
}): Promise<{
  job: GenerateRoleIdeasJob;
  deduplicated: boolean;
}> {
  return enqueueQueuedRoleIdeasJob(input);
}

export async function cancelRoleJob(jobId: string): Promise<RoleJob | null> {
  return cancelQueuedOrRunningRoleJob(jobId);
}
