'use server';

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
