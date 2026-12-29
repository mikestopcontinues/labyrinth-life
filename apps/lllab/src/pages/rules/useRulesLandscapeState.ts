import { useSearchParams } from '@solidjs/router';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  onSettled,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { evaluateTargetOverrides, fetchTunerNeighborhood } from '~/lib/client/api';
import { useConfigDetails } from '~/lib/client/configDetails';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { usePriorityGpuQueue } from '~/lib/client/priorityQueue';
import { getRulesQuery } from '~/lib/client/queries';
import {
  readRulesViewPrefs,
  writeRulesViewPrefs,
  type BoardFilterValue,
} from '~/lib/client/rulesViewPrefs';
import type { JumpTargetMeta } from '~/lib/components/RulesetSentence';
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
import { paths } from '~/router';
import {
  buildInspectGlobalBestPatch,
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

export function useRulesLandscapeState() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getRulesQuery(requestedEpoch()));

  const urlKey = createMemo(() => {
    const k = searchParams.key;
    return typeof k === 'string' && k.length > 0 ? k : '';
  });
  const baselineKey = createMemo<string | null>(() => {
    const b = searchParams.base;
    return typeof b === 'string' && b.length > 0 ? b : null;
  });
  const deltaMetric = createMemo<DeltaMetricKey>(() => searchParams.delta ?? 'eb5');
  const boardFilter = createMemo<BoardFilterValue>(() => searchParams.board ?? 'all');
  const targetOverrides = createMemo<TargetOverrideMap>(() =>
    parseTargetsParam(searchParams.targets),
  );

  const [requireCoherent, setRequireCoherent] = createSignal(DEFAULT_ELIGIBILITY.requireCoherent);
  const [requireGatePass, setRequireGatePass] = createSignal(DEFAULT_ELIGIBILITY.requireGatePass);
  const [hydrated, setHydrated] = createSignal(false);
  const [stepBackDepth, setStepBackDepth] = createSignal(0);
  const [neighborhoodRecords, setNeighborhoodRecords] = createSignal<readonly JointRecord[]>([]);
  const [neighborhoodDetails, setNeighborhoodDetails] = createSignal<
    Record<string, JointConfigDetail>
  >({});
  const [neighborhoodError, setNeighborhoodError] = createSignal<string | null>(null);
  const [neighborhoodPending, setNeighborhoodPending] = createSignal(false);
  const [detailRetrySeq, setDetailRetrySeq] = createSignal(0);

  const filter = createMemo<EligibilityFilter>(() => {
    const parsedMinN = searchParams.minN ? Number(searchParams.minN) : 0;
    return {
      requireCoherent: requireCoherent(),
      requireGatePass: requireGatePass(),
      maxDeadEndDodge: null,
      boardFilter: boardFilter(),
      turnOrderFilter: searchParams.turn ?? 'all',
      minAvgN: Number.isFinite(parsedMinN) && parsedMinN > 0 ? parsedMinN : 0,
    };
  });

  const sweepExtraDomains = createMemo(() => extractSweepExtraDomains(data().activeSweepConfig));

  const baseRecordsByKey = createMemo(() => {
    const map = new Map<string, JointRecord>();
    for (const r of data().records) map.set(r.key, r);
    return map;
  });

  const mergedRecords = createMemo<readonly JointRecord[]>(() =>
    mergeNeighborhoodRecords(data().records, baseRecordsByKey(), neighborhoodRecords()),
  );

  const index = createMemo(() => buildLandscapeIndex(mergedRecords(), sweepExtraDomains()));

  const defaultKey = createMemo(() =>
    pickDefaultConfigKey(
      data().records,
      index(),
      data().bayesianRun?.topConfigKey,
      data().topPeakKey,
    ),
  );

  function isResolvableKey(k: string): boolean {
    if (!k) return false;
    const isSqliteMp = data().sourceFile === 'mp-sweep.sqlite';
    const segs = k.split('|').length;
    return index().byKey.has(k) || (isSqliteMp && segs === 25);
  }

  function onPopState() {
    setStepBackDepth((d) => Math.max(0, d - 1));
  }

  function onKeyDown(ev: KeyboardEvent) {
    if (
      ev.key === 'Backspace' &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      !ev.altKey &&
      !isEditableTarget(ev.target)
    ) {
      if (stepBackDepth() > 0) {
        ev.preventDefault();
        stepBack();
      }
    }
  }

  onSettled(() => {
    const sharedPrefs = readRulesViewPrefs();
    const saved = readStorage(RULES_STORAGE_KEY, v.nullable(RulesStorageSchema), null);
    const hydratedState = resolveRulesHydrationState({
      searchParams,
      sharedBoardFilter: sharedPrefs.boardFilter,
      saved,
      isResolvableKey,
    });
    if (hydratedState.requireCoherent !== undefined) {
      setRequireCoherent(hydratedState.requireCoherent);
    }
    if (hydratedState.requireGatePass !== undefined) {
      setRequireGatePass(hydratedState.requireGatePass);
    }
    if (hydratedState.urlPatch) {
      setSearchParams(hydratedState.urlPatch, { replace: true, scroll: false });
    }
    setHydrated(true);

    window.addEventListener('popstate', onPopState);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('popstate', onPopState);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  const activeKey = createMemo(() => {
    const k = urlKey();
    if (k && isResolvableKey(k)) return k;
    return defaultKey();
  });

  const selectedRecord = createMemo(
    () => index().byKey.get(activeKey()) ?? data().records[0] ?? null,
  );
  const baselineRecord = createMemo(() => {
    const bk = baselineKey();
    return bk ? (index().byKey.get(bk) ?? null) : null;
  });

  createEffect(
    () => ({
      h: hydrated(),
      selectedKey: activeKey(),
      baselineKey: baselineKey(),
      deltaMetric: deltaMetric(),
      boardFilter: boardFilter(),
      filter: filter(),
    }),
    ({ h, boardFilter: bf, filter: f, ...rest }) => {
      if (!h) return;
      writeRulesViewPrefs({ boardFilter: bf });
      writeStorage(RULES_STORAGE_KEY, {
        ...rest,
        filter: {
          requireCoherent: f.requireCoherent,
          requireGatePass: f.requireGatePass,
          maxDeadEndDodge: f.maxDeadEndDodge,
          turnOrderFilter: f.turnOrderFilter,
          minAvgN: f.minAvgN,
        },
      });
    },
  );

  let neighborhoodSeq = 0;
  let lastNeighborhoodDatasetSig = '';
  const fetchedFocusKeys = new Set<string>();
  const settledMissingKeys = new Set<string>();

  function needsNeighborhoodFetch(key: string): boolean {
    return (
      typeof window !== 'undefined' &&
      data().ready &&
      data().sourceFile === 'mp-sweep.sqlite' &&
      key.length > 0 &&
      !fetchedFocusKeys.has(key) &&
      !settledMissingKeys.has(key)
    );
  }

  const datasetVersion = createMemo(() => data().snapshotVersion ?? data().generatedAt ?? null);

  createEffect(
    () => ({
      ready: data().ready,
      sourceFile: data().sourceFile,
      epoch: data().epoch,
      ver: datasetVersion(),
      ak: activeKey(),
      bk: baselineKey(),
      retrySeq: detailRetrySeq(),
    }),
    ({ ready, sourceFile, epoch, ver, ak, bk }) => {
      const datasetSig = `${epoch ?? ''}:${ver ?? ''}`;
      if (datasetSig !== lastNeighborhoodDatasetSig) {
        lastNeighborhoodDatasetSig = datasetSig;
        neighborhoodSeq += 1;
        fetchedFocusKeys.clear();
        settledMissingKeys.clear();
        setNeighborhoodRecords([]);
        setNeighborhoodDetails({});
        setNeighborhoodError(null);
        setNeighborhoodPending(false);
      }
      if (typeof window === 'undefined' || !ready || sourceFile !== 'mp-sweep.sqlite') {
        neighborhoodSeq += 1;
        setNeighborhoodPending(false);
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
        setNeighborhoodError(null);
        setNeighborhoodPending(false);
        return;
      }
      const seq = ++neighborhoodSeq;
      setNeighborhoodError(null);
      setNeighborhoodPending(true);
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
          setNeighborhoodError(null);
          if (res.records.length > 0) {
            const baseByKey = untrack(baseRecordsByKey);
            setNeighborhoodRecords((prev) => {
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
              return changed ? [...byKey.values()] : prev;
            });
          }
          const detailEntries = Object.entries(res.details);
          if (detailEntries.length > 0) {
            setNeighborhoodDetails((prev) => {
              let changed = false;
              for (const [k] of detailEntries) {
                if (!Object.hasOwn(prev, k)) {
                  changed = true;
                  break;
                }
              }
              return changed ? { ...prev, ...res.details } : prev;
            });
          }
          setNeighborhoodPending(false);
        })
        .catch((err: unknown) => {
          if (seq !== neighborhoodSeq || datasetSig !== lastNeighborhoodDatasetSig) return;
          setNeighborhoodError(
            err instanceof Error ? err.message : 'Failed to load ruleset neighborhood details.',
          );
          setNeighborhoodPending(false);
        });
    },
  );

  const combinedInitialDetails = createMemo(() => ({
    ...neighborhoodDetails(),
    ...data().initialDetails,
  }));

  const detailFor = useConfigDetails(
    combinedInitialDetails,
    () =>
      data().sourceFile === 'mp-sweep.sqlite' ? [] : [selectedRecord()?.key, baselineRecord()?.key],
    () => data().epoch,
    () => {
      const ver = datasetVersion();
      return detailRetrySeq() > 0 ? `${ver ?? ''}:r${detailRetrySeq()}` : ver;
    },
  );

  const selectedDetailPending = createMemo(() => {
    const rec = selectedRecord();
    if (!rec) return false;
    if (detailFor(rec.key)?.key === rec.key) return false;
    return data().sourceFile === 'mp-sweep.sqlite'
      ? neighborhoodPending()
      : detailFor.isPending(rec.key);
  });

  const detailLoadError = createMemo(() => neighborhoodError() ?? detailFor.lastError());

  function handleRetryDetailLoad() {
    for (const k of [activeKey(), baselineKey()]) {
      if (k) fetchedFocusKeys.delete(k);
    }
    settledMissingKeys.clear();
    setNeighborhoodError(null);
    detailFor.clearError();
    setDetailRetrySeq((n) => n + 1);
  }

  const gpuQueue = usePriorityGpuQueue(() => ({
    ready: data().ready,
    genAt: datasetVersion(),
  }));

  const [overrideEval, setOverrideEval] = createSignal<{
    readonly key: string;
    readonly wireSig: string;
    readonly applied: AppliedTargetOverrides;
  } | null>(null);

  let overrideSeq = 0;
  createEffect(
    () => ({
      rec: selectedRecord(),
      ov: targetOverrides(),
      ver: datasetVersion(),
    }),
    ({ rec, ov }) => {
      const wire = toWireTargetOverrides(ov);
      const wireEntries = Object.entries(wire).toSorted(([a], [b]) => a.localeCompare(b));
      if (!rec || wireEntries.length === 0 || typeof window === 'undefined') {
        overrideSeq += 1;
        setOverrideEval(null);
        return;
      }
      const wireSig = wireEntries.map(([k, val]) => `${k}:${val}`).join(',');
      const seq = ++overrideSeq;
      void evaluateTargetOverrides(rec.key, wire)
        .then((applied) => {
          if (seq === overrideSeq) {
            setOverrideEval({ key: rec.key, wireSig, applied });
          }
        })
        .catch(() => {
          if (seq === overrideSeq) {
            setOverrideEval(null);
          }
        });
    },
  );

  const effectiveSelected = createMemo<AppliedTargetOverrides | null>(() => {
    const rec = selectedRecord();
    if (!rec) return null;
    const wire = toWireTargetOverrides(targetOverrides());
    const wireEntries = Object.entries(wire).toSorted(([a], [b]) => a.localeCompare(b));
    if (wireEntries.length > 0) {
      const wireSig = wireEntries.map(([k, val]) => `${k}:${val}`).join(',');
      const cached = overrideEval();
      if (cached && cached.key === rec.key && cached.wireSig === wireSig) {
        return cached.applied;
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

  function updateTargetOverrides(next: TargetOverrideMap) {
    const rec = selectedRecord();
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    const serialized = serializeTargetsParam(next, opt?.optimal);
    setSearchParams({ targets: serialized }, { replace: true, scroll: false });
  }

  function handleChangeTarget(players: number, target: number) {
    const rec = selectedRecord();
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    const pIdx = players - 2;
    const optTarget = opt?.optimal[pIdx];
    const next: TargetOverrideMap = { ...targetOverrides() };
    if (optTarget !== undefined && optTarget === target) {
      delete next[players];
    } else {
      next[players] = target;
    }
    updateTargetOverrides(next);
  }

  function handleApplyMonotonic() {
    const rec = selectedRecord();
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    if (!opt) return;
    updateTargetOverrides(buildMonotonicTargetOverrides(opt));
  }

  function handleResetTargets() {
    setSearchParams({ targets: undefined }, { replace: true, scroll: false });
  }

  async function handleRequestGpuTest(players: number, target: number, cellKey?: string) {
    const rec = selectedRecord();
    if (!rec) return;
    await gpuQueue.requestGpuTest(rec.axes, players, target, cellKey);
  }

  async function handleRequestAllGpuTests(
    cells: readonly {
      readonly players: number;
      readonly target: number;
      readonly cellKey?: string;
    }[],
  ) {
    const rec = selectedRecord();
    if (!rec) return;
    await gpuQueue.requestGpuTestsBatch(rec.axes, cells);
  }

  const eligibleRecords = createMemo(() =>
    data().records.filter((r) => !classifyEligibility(r, filter()).excluded),
  );

  const frontier = createMemo(() => computeParetoFrontier(eligibleRecords()));
  const hasDecoupledTargets = createMemo(() => frontier().some((r) => Boolean(r.bayes?.targetOpt)));

  const ladder = createMemo(() => {
    const rec = selectedRecord();
    return rec ? buildDialLadder(index(), rec, deltaMetric()) : [];
  });

  const bestAiTarget = createMemo<JumpTargetMeta>(() => computeBestAiTarget(eligibleRecords()));
  const bestAudienceTarget = createMemo<JumpTargetMeta>(() =>
    computeBestAudienceTarget(eligibleRecords()),
  );
  const bestTradeoffTarget = createMemo<JumpTargetMeta>(() =>
    computeBestTradeoffTarget(frontier(), eligibleRecords()),
  );

  function selectKey(next: string) {
    const cur = activeKey();
    if (!next || next === cur || !isResolvableKey(next)) return;
    setNeighborhoodPending(needsNeighborhoodFetch(next));
    setStepBackDepth((d) => d + 1);
    setSearchParams({ key: next, targets: undefined }, { replace: false, scroll: false });
  }

  function handleInspectGlobalBest(topKey: string) {
    if (!topKey || !isResolvableKey(topKey)) return;
    const patch = buildInspectGlobalBestPatch(topKey, index().byKey.get(topKey), filter());
    if (topKey !== activeKey()) {
      setNeighborhoodPending(needsNeighborhoodFetch(topKey));
      setStepBackDepth((d) => d + 1);
      setSearchParams(patch, { replace: false, scroll: false });
    } else if (Object.keys(patch).length > 2) {
      setSearchParams(patch, { replace: true, scroll: false });
    }
  }

  function stepBack() {
    if (stepBackDepth() <= 0 || typeof window === 'undefined') return;
    window.history.back();
  }

  function togglePin() {
    const rec = selectedRecord();
    if (!rec) return;
    const nextBase = baselineKey() === rec.key ? undefined : rec.key;
    setSearchParams({ base: nextBase }, { replace: true, scroll: false });
  }

  function jumpGlobalBest() {
    const key = bestAiTarget().key;
    if (key) selectKey(key);
  }

  function jumpBestAudience() {
    const key = bestAudienceTarget().key;
    if (key) selectKey(key);
  }

  function jumpBestPareto() {
    const key = bestTradeoffTarget().key;
    if (key) selectKey(key);
  }

  function hrefForKey(nextKey: string): string {
    return paths.rules({
      key: nextKey,
      base: searchParams.base,
      epoch: searchParams.epoch,
      delta: searchParams.delta,
      board: searchParams.board,
      turn: searchParams.turn,
      minN: searchParams.minN,
    });
  }

  return {
    data,
    setSearchParams,
    deltaMetric,
    targetOverrides,
    setRequireCoherent,
    setRequireGatePass,
    stepBackDepth,
    neighborhoodPending,
    selectedDetailPending,
    filter,
    index,
    selectedRecord,
    baselineRecord,
    detailFor,
    detailLoadError,
    handleRetryDetailLoad,
    gpuQueue,
    effectiveSelected,
    handleChangeTarget,
    handleApplyMonotonic,
    handleResetTargets,
    handleRequestGpuTest,
    handleRequestAllGpuTests,
    eligibleRecords,
    frontier,
    hasDecoupledTargets,
    ladder,
    bestAiTarget,
    bestAudienceTarget,
    bestTradeoffTarget,
    selectKey,
    handleInspectGlobalBest,
    stepBack,
    togglePin,
    jumpGlobalBest,
    jumpBestAudience,
    jumpBestPareto,
    hrefForKey,
  };
}
