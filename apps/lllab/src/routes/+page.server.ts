import {
  buildLandscapeIndex,
  computeParetoFrontier,
  findEbPeaks,
} from '$lib/domain/landscape';
import { loadJointDataset } from '$lib/server/jointLoader';
import { loadLoops } from '$lib/server/loopsLoader';
import { loadSimsBundle } from '$lib/server/audienceLoader';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ depends }) => {
  depends('lllab:data');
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
  const topJoint = [...records]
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
};
