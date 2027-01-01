import { page } from '$app/state';
import { untrack } from 'svelte';
import * as v from 'valibot';
import { evaluateTargetOverrides, fetchTunerNeighborhood } from '~/lib/client/api';
import { useConfigDetails } from '~/lib/client/configDetails.svelte';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { usePriorityGpuQueue } from '~/lib/client/priorityQueue.svelte';
import { rulesQuerySpec, useQuery } from '~/lib/client/queries.svelte';
import {
  readRulesViewPrefs,
  writeRulesViewPrefs,
  type BoardFilterValue,
} from '~/lib/client/rulesViewPrefs';
import {
  buildUpdatedSearchHref,
  parseRulesSearch,
  updateSearchParams,
} from '~/lib/client/searchParams';
import {
  buildDialLadder,
  buildLandscapeIndex,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import type { DatasetEpoch, JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  getRecordTargetOpt,
  parseTargetsParam,
  serializeTargetsParam,
  toWireTargetOverrides,
  type AppliedTargetOverrides,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import {
  buildMonotonicTargetOverrides,
  computeBestAiTarget,
  computeBestAudienceTarget,
  computeBestTradeoffTarget,
  extractSweepExtraDomains,
  isEditableTarget,
  mergeNeighborhoodRecords,
  pickDefaultConfigKey,
  resolveRulesHydrationState,
  RULES_STORAGE_KEY,
  RulesStorageSchema,
} from './rulesLandscapeHelpers';

function hrefForKey(nextKey: string): string {
  return buildUpdatedSearchHref(page.url, { key: nextKey, targets: undefined });
}

export function createRulesLandscapeState() {
  const searchParams = $derived(parseRulesSearch(page.url.searchParams));
  const requestedEpoch = $derived<DatasetEpoch | null>(searchParams.epoch ?? null);
  const query = useQuery(() => rulesQuerySpec(requestedEpoch));

  let requireCoherent = $state(DEFAULT_ELIGIBILITY.requireCoherent);
  let requireGatePass = $state(DEFAULT_ELIGIBILITY.requireGatePass);
  let hydrated = $state(false);
  let fallbackBoard = $state<BoardFilterValue | null>(null);
  let fallbackKey = $state<string | null>(null);
  let fallbackBase = $state<string | null>(null);
  let fallbackDelta = $state<DeltaMetricKey | null>(null);
  let fallbackHazardMove = $state<'stop' | 'ricochet' | null>(null);
  let fallbackMinN = $state<string | null>(null);

  let stepBackDepth = $state(0);
  let previousRecord = $state.raw<JointRecord | null>(null);
  let neighborhoodRecords = $state.raw<readonly JointRecord[]>([]);
  let neighborhoodDetails = $state.raw<Record<string, JointConfigDetail>>({});
  let neighborhoodError = $state<string | null>(null);
  let neighborhoodPending = $state(false);
  let detailRetrySeq = $state(0);
  let overrideEval = $state.raw<{
    readonly key: string;
    readonly wireSig: string;
    readonly applied: AppliedTargetOverrides;
  } | null>(null);

  const data = $derived(query.data ?? null);
  const urlKey = $derived(searchParams.key && searchParams.key.length > 0 ? searchParams.key : '');
  const baselineKey = $derived<string | null>(
    searchParams.base && searchParams.base.length > 0 ? searchParams.base : fallbackBase,
  );
  const deltaMetric = $derived<DeltaMetricKey>(searchParams.delta ?? fallbackDelta ?? 'eb5');
  const boardFilter = $derived<BoardFilterValue>(searchParams.board ?? fallbackBoard ?? 'all');
  const hazardMoveFilter = $derived(searchParams.hazardMove ?? fallbackHazardMove ?? 'all');
  const minNParam = $derived(searchParams.minN ?? fallbackMinN);
  const targetOverrides = $derived<TargetOverrideMap>(parseTargetsParam(searchParams.targets));

  const filter = $derived.by<EligibilityFilter>(() => {
    const parsedMinN = minNParam ? Number(minNParam) : 0;
    return {
      requireCoherent,
      requireGatePass,
      maxDeadEndDodge: null,
      boardFilter,
      hazardMoveFilter,
      minAvgN: Number.isFinite(parsedMinN) && parsedMinN > 0 ? parsedMinN : 0,
    };
  });

  const sweepExtraDomains = $derived(extractSweepExtraDomains(data?.activeSweepConfig));

  const baseRecordsByKey = $derived.by(() => {
    const map = new Map<string, JointRecord>();
    for (const r of data?.records ?? []) map.set(r.key, r);
    return map;
  });

  const mergedRecords = $derived<readonly JointRecord[]>(
    mergeNeighborhoodRecords(data?.records ?? [], baseRecordsByKey, neighborhoodRecords),
  );

  const index = $derived(buildLandscapeIndex(mergedRecords, sweepExtraDomains));

  const defaultKey = $derived(
    pickDefaultConfigKey(
      data?.records ?? [],
      index,
      data?.bayesianRun?.topConfigKey,
      data?.topPeakKey,
    ),
  );

  function isResolvableKey(k: string): boolean {
    if (!k) return false;
    const isSqliteMp = data?.sourceFile === 'mp-sweep.sqlite';
    const segs = k.split('|').length;
    return index.byKey.has(k) || (isSqliteMp && segs === 15);
  }

  function stepBack(): void {
    if (stepBackDepth <= 0 || typeof window === 'undefined') return;
    window.history.back();
  }

  function onPopState(): void {
    stepBackDepth = Math.max(0, stepBackDepth - 1);
  }

  function onKeyDown(ev: KeyboardEvent): void {
    if (
      ev.key === 'Backspace' &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      !ev.altKey &&
      !isEditableTarget(ev.target)
    ) {
      if (stepBackDepth > 0) {
        ev.preventDefault();
        stepBack();
      }
    }
  }

  let didInitHydrate = false;
  $effect(() => {
    if (!data || didInitHydrate) return;
    didInitHydrate = true;
    untrack(() => {
      const sharedPrefs = readRulesViewPrefs();
      const saved = readStorage(RULES_STORAGE_KEY, v.nullable(RulesStorageSchema), null);
      const hydratedState = resolveRulesHydrationState({
        searchParams,
        sharedBoardFilter: sharedPrefs.boardFilter,
        saved,
        isResolvableKey,
      });
      if (hydratedState.requireCoherent !== undefined) {
        requireCoherent = hydratedState.requireCoherent;
      }
      if (hydratedState.requireGatePass !== undefined) {
        requireGatePass = hydratedState.requireGatePass;
      }
      if (hydratedState.urlPatch) {
        const p = hydratedState.urlPatch;
        if (p.board) fallbackBoard = p.board;
        if (p.key) fallbackKey = p.key;
        if (p.base) fallbackBase = p.base;
        if (p.delta) fallbackDelta = p.delta;
        if (p.hazardMove) fallbackHazardMove = p.hazardMove;
        if (p.minN) fallbackMinN = p.minN;
      }
      hydrated = true;
    });
  });

  $effect(() => {
    if (typeof window === 'undefined') return undefined;
    window.addEventListener('popstate', onPopState);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('popstate', onPopState);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  const activeKey = $derived.by(() => {
    if (urlKey && isResolvableKey(urlKey)) return urlKey;
    if (fallbackKey && isResolvableKey(fallbackKey)) return fallbackKey;
    return defaultKey;
  });

  const selectedRecord = $derived(index.byKey.get(activeKey) ?? data?.records[0] ?? null);
  const baselineRecord = $derived(baselineKey ? (index.byKey.get(baselineKey) ?? null) : null);

  $effect(() => {
    if (!hydrated) return;
    const bf = boardFilter;
    const f = filter;
    const nextSaved = {
      selectedKey: activeKey,
      baselineKey,
      deltaMetric,
      filter: {
        requireCoherent: f.requireCoherent,
        requireGatePass: f.requireGatePass,
        maxDeadEndDodge: f.maxDeadEndDodge,
        hazardMoveFilter: f.hazardMoveFilter,
        minAvgN: f.minAvgN,
      },
    };
    untrack(() => {
      writeRulesViewPrefs({ boardFilter: bf });
      writeStorage(RULES_STORAGE_KEY, nextSaved);
    });
  });

  let neighborhoodSeq = 0;
  let lastNeighborhoodDatasetSig = '';
  const fetchedFocusKeys = new Set<string>();
  const settledMissingKeys = new Set<string>();

  function needsNeighborhoodFetch(key: string): boolean {
    return (
      typeof window !== 'undefined' &&
      Boolean(data?.ready) &&
      data?.sourceFile === 'mp-sweep.sqlite' &&
      key.length > 0 &&
      !fetchedFocusKeys.has(key) &&
      !settledMissingKeys.has(key)
    );
  }

  const datasetVersion = $derived(data?.snapshotVersion ?? data?.generatedAt ?? null);

  $effect(() => {
    const ready = Boolean(data?.ready);
    const sourceFile = data?.sourceFile ?? '';
    const epoch = data?.epoch;
    const ver = datasetVersion;
    const ak = activeKey;
    const bk = baselineKey;
    const retryTick = detailRetrySeq;

    const datasetSig = `${epoch ?? ''}:${ver ?? ''}:${retryTick >= 0 ? 'ok' : ''}`;
    if (datasetSig !== lastNeighborhoodDatasetSig) {
      lastNeighborhoodDatasetSig = datasetSig;
      neighborhoodSeq += 1;
      fetchedFocusKeys.clear();
      settledMissingKeys.clear();
      untrack(() => {
        neighborhoodRecords = [];
        neighborhoodDetails = {};
        neighborhoodError = null;
        neighborhoodPending = false;
      });
    }
    if (typeof window === 'undefined' || !ready || sourceFile !== 'mp-sweep.sqlite') {
      neighborhoodSeq += 1;
      untrack(() => {
        neighborhoodPending = false;
      });
      return;
    }
    const missingFocus: string[] = [];
    for (const k of [ak, bk]) {
      if (
        k &&
        k.length > 0 &&
        !fetchedFocusKeys.has(k) &&
        !settledMissingKeys.has(k) &&
        !missingFocus.includes(k)
      ) {
        missingFocus.push(k);
      }
    }
    if (missingFocus.length === 0) {
      neighborhoodSeq += 1;
      untrack(() => {
        neighborhoodError = null;
        neighborhoodPending = false;
      });
      return;
    }
    const seq = ++neighborhoodSeq;
    untrack(() => {
      neighborhoodError = null;
      neighborhoodPending = true;
    });
    void fetchTunerNeighborhood(missingFocus, epoch)
      .then((res) => {
        if (seq !== neighborhoodSeq || datasetSig !== lastNeighborhoodDatasetSig) return;
        for (const k of missingFocus) {
          if (Object.hasOwn(res.details, k) && res.details[k] !== undefined) {
            fetchedFocusKeys.add(k);
            settledMissingKeys.delete(k);
          } else {
            settledMissingKeys.add(k);
          }
        }
        neighborhoodError = null;
        if (res.records.length > 0) {
          const baseByKey = untrack(() => baseRecordsByKey);
          const prev = untrack(() => neighborhoodRecords);
          const byKey = new Map<string, JointRecord>();
          for (const r of prev) byKey.set(r.key, r);
          let changed = false;
          for (const r of res.records) {
            const baseRec = baseByKey.get(r.key);
            if (
              baseRec &&
              !(baseRec.bayes?.source === 'surrogate' && r.bayes?.source === 'measured')
            ) {
              continue;
            }
            const existing = byKey.get(r.key);
            if (
              !existing ||
              existing.bayes?.source === 'surrogate' ||
              r.bayes?.source === 'measured'
            ) {
              byKey.set(r.key, r);
              changed = true;
            }
          }
          if (changed) neighborhoodRecords = [...byKey.values()];
        }
        const detailEntries = Object.entries(res.details);
        if (detailEntries.length > 0) {
          const prev = untrack(() => neighborhoodDetails);
          let changed = false;
          for (const [k] of detailEntries) {
            if (!Object.hasOwn(prev, k)) {
              changed = true;
              break;
            }
          }
          if (changed) neighborhoodDetails = { ...prev, ...res.details };
        }
        neighborhoodPending = false;
      })
      .catch((err: unknown) => {
        if (seq !== neighborhoodSeq || datasetSig !== lastNeighborhoodDatasetSig) return;
        neighborhoodError =
          err instanceof Error ? err.message : 'Failed to load ruleset neighborhood details.';
        neighborhoodPending = false;
      });
  });

  const combinedInitialDetails = $derived({
    ...neighborhoodDetails,
    ...data?.initialDetails,
  });

  const detailFor = useConfigDetails(
    () => combinedInitialDetails,
    () =>
      data?.sourceFile === 'mp-sweep.sqlite' ? [] : [selectedRecord?.key, baselineRecord?.key],
    () => data?.epoch,
    () => (detailRetrySeq > 0 ? `${datasetVersion ?? ''}:r${detailRetrySeq}` : datasetVersion),
  );

  const selectedDetailPending = $derived.by(() => {
    const rec = selectedRecord;
    if (!rec) return false;
    if (detailFor(rec.key)?.key === rec.key) return false;
    return data?.sourceFile === 'mp-sweep.sqlite'
      ? neighborhoodPending
      : detailFor.isPending(rec.key);
  });

  const detailLoadError = $derived(neighborhoodError ?? detailFor.lastError);

  function handleRetryDetailLoad(): void {
    for (const k of [activeKey, baselineKey]) {
      if (k) fetchedFocusKeys.delete(k);
    }
    settledMissingKeys.clear();
    neighborhoodError = null;
    detailFor.clearError();
    detailRetrySeq += 1;
  }

  const gpuQueue = usePriorityGpuQueue(() => ({
    ready: Boolean(data?.ready),
    genAt: datasetVersion,
  }));

  let overrideSeq = 0;
  $effect(() => {
    const rec = selectedRecord;
    const ov = targetOverrides;
    const ver = datasetVersion;
    const wire = toWireTargetOverrides(ov);
    const wireEntries = Object.entries(wire).toSorted(([a], [b]) => a.localeCompare(b));
    if (!rec || wireEntries.length === 0 || ver === null || typeof window === 'undefined') {
      overrideSeq += 1;
      untrack(() => {
        overrideEval = null;
      });
      return;
    }
    const wireSig = wireEntries.map(([k, val]) => `${k}:${val}`).join(',');
    const seq = ++overrideSeq;
    void evaluateTargetOverrides(rec.key, wire)
      .then((applied) => {
        if (seq === overrideSeq) {
          overrideEval = { key: rec.key, wireSig, applied };
        }
      })
      .catch(() => {
        if (seq === overrideSeq) {
          overrideEval = null;
        }
      });
  });

  const effectiveSelected = $derived.by<AppliedTargetOverrides | null>(() => {
    const rec = selectedRecord;
    if (!rec) return null;
    const wire = toWireTargetOverrides(targetOverrides);
    const wireEntries = Object.entries(wire).toSorted(([a], [b]) => a.localeCompare(b));
    if (wireEntries.length > 0) {
      const wireSig = wireEntries.map(([k, val]) => `${k}:${val}`).join(',');
      if (overrideEval && overrideEval.key === rec.key && overrideEval.wireSig === wireSig) {
        return overrideEval.applied;
      }
    }
    const det = detailFor(rec.key) ?? null;
    const opt = getRecordTargetOpt(rec, det);
    return {
      record: rec,
      detail: det,
      isOverridden: false,
      activeTargets: opt ? [opt.optimal[0], opt.optimal[1], opt.optimal[2], opt.optimal[3]] : null,
      overrideSummary: null,
    };
  });

  function patchSearch(
    patch: Readonly<Record<string, string | null | undefined>>,
    options?: { readonly replace?: boolean; readonly reset?: boolean },
  ): void {
    if ('board' in patch) fallbackBoard = null;
    if ('key' in patch) fallbackKey = null;
    if ('base' in patch) fallbackBase = null;
    if ('delta' in patch) fallbackDelta = null;
    if ('hazardMove' in patch) fallbackHazardMove = null;
    if ('minN' in patch) fallbackMinN = null;
    void updateSearchParams(page.url, patch, options);
  }

  function updateTargetOverrides(next: TargetOverrideMap): void {
    const rec = selectedRecord;
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    const serialized = serializeTargetsParam(next, opt?.optimal);
    patchSearch({ targets: serialized }, { replace: true, reset: false });
  }

  function handleChangeTarget(players: number, target: number): void {
    const rec = selectedRecord;
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    const pIdx = players - 2;
    const optTarget = opt?.optimal[pIdx];
    const next: TargetOverrideMap = { ...targetOverrides };
    if (optTarget !== undefined && optTarget === target) {
      delete next[players];
    } else {
      next[players] = target;
    }
    updateTargetOverrides(next);
  }

  function handleApplyMonotonic(): void {
    const rec = selectedRecord;
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    if (!opt) return;
    updateTargetOverrides(buildMonotonicTargetOverrides(opt));
  }

  function handleResetTargets(): void {
    patchSearch({ targets: undefined }, { replace: true, reset: false });
  }

  async function handleRequestGpuTest(
    players: number,
    target: number,
    cellKey?: string,
  ): Promise<void> {
    const rec = selectedRecord;
    if (!rec) return;
    await gpuQueue.requestGpuTest(rec.axes, players, target, cellKey);
  }

  async function handleRequestAllGpuTests(
    cells: readonly {
      readonly players: number;
      readonly target: number;
      readonly cellKey?: string;
    }[],
  ): Promise<void> {
    const rec = selectedRecord;
    if (!rec) return;
    await gpuQueue.requestGpuTestsBatch(rec.axes, cells);
  }

  const eligibleRecords = $derived(
    (data?.records ?? []).filter((r) => !classifyEligibility(r, filter).excluded),
  );
  const frontier = $derived(computeParetoFrontier(eligibleRecords));
  const hasDecoupledTargets = $derived(frontier.some((r) => Boolean(r.bayes?.targetOpt)));
  const ladder = $derived(
    selectedRecord ? buildDialLadder(index, selectedRecord, deltaMetric) : [],
  );

  const bestAiTarget = $derived(computeBestAiTarget(eligibleRecords));
  const bestAudienceTarget = $derived(computeBestAudienceTarget(eligibleRecords));
  const bestTradeoffTarget = $derived(computeBestTradeoffTarget(frontier, eligibleRecords));

  function selectKey(next: string): void {
    if (!next || next === activeKey || !isResolvableKey(next)) return;
    previousRecord = selectedRecord;
    neighborhoodPending = needsNeighborhoodFetch(next);
    stepBackDepth += 1;
    patchSearch({ key: next, targets: undefined }, { replace: false, reset: false });
  }

  function togglePin(): void {
    const rec = selectedRecord;
    if (!rec) return;
    patchSearch({ base: baselineKey === rec.key ? undefined : rec.key }, { replace: true });
  }

  return {
    get query() {
      return query;
    },
    get data() {
      return data;
    },
    patchSearch,
    get deltaMetric() {
      return deltaMetric;
    },
    get targetOverrides() {
      return targetOverrides;
    },
    toggleCoherent() {
      requireCoherent = !requireCoherent;
    },
    toggleGatePass() {
      requireGatePass = !requireGatePass;
    },
    get stepBackDepth() {
      return stepBackDepth;
    },
    get neighborhoodPending() {
      return neighborhoodPending;
    },
    get selectedDetailPending() {
      return selectedDetailPending;
    },
    get filter() {
      return filter;
    },
    get index() {
      return index;
    },
    get selectedRecord() {
      return selectedRecord;
    },
    get previousRecord() {
      return previousRecord;
    },
    get baselineRecord() {
      return baselineRecord;
    },
    detailFor,
    get detailLoadError() {
      return detailLoadError;
    },
    handleRetryDetailLoad,
    gpuQueue,
    get effectiveSelected() {
      return effectiveSelected;
    },
    handleChangeTarget,
    handleApplyMonotonic,
    handleResetTargets,
    handleRequestGpuTest,
    handleRequestAllGpuTests,
    get eligibleRecords() {
      return eligibleRecords;
    },
    get frontier() {
      return frontier;
    },
    get hasDecoupledTargets() {
      return hasDecoupledTargets;
    },
    get ladder() {
      return ladder;
    },
    get bestAiTarget() {
      return bestAiTarget;
    },
    get bestAudienceTarget() {
      return bestAudienceTarget;
    },
    get bestTradeoffTarget() {
      return bestTradeoffTarget;
    },
    selectKey,
    stepBack,
    togglePin,
    jumpGlobalBest() {
      if (bestAiTarget.key) selectKey(bestAiTarget.key);
    },
    jumpBestAudience() {
      if (bestAudienceTarget.key) selectKey(bestAudienceTarget.key);
    },
    jumpBestPareto() {
      if (bestTradeoffTarget.key) selectKey(bestTradeoffTarget.key);
    },
    hrefForKey,
  };
}
