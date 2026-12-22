import { useSearchParams } from '@solidjs/router';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getTunerQuery } from '~/lib/client/queries';
import { BayesianRunBanner } from '~/lib/components/BayesianRunBanner';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { DialLadder } from '~/lib/components/DialLadder';
import { NeighborhoodTable } from '~/lib/components/NeighborhoodTable';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { RulesetSentence } from '~/lib/components/RulesetSentence';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  buildDialLadder,
  buildLandscapeIndex,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  getOneEditNeighbors,
  jointScoreForMode,
  type AiMetricMode,
  type AudienceLensKey,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import type { EditableAxisKey } from '~/lib/domain/ruleset';
import type {
  DatasetEpoch,
  JointConfigDetail,
  JointRecord,
  PriorityRequest,
} from '~/lib/domain/schemas';
import {
  applyTargetOverrides,
  getRecordTargetOpt,
  parseTargetsParam,
  semanticPriorityCellKey,
  serializeTargetsParam,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import {
  fetchPriorityRequests,
  fetchTunerNeighborhood,
  submitPriorityTargetRequest,
} from '~/lib/server/rpc';
import { paths } from '~/router';
import styles from './TunerPage.module.css';

const STORAGE_KEY = 'lllab-tuner-state-v1';

const AudienceLensSchema = v.picklist([
  'coalition',
  'cqrBgg',
  'probBgg750',
  'coreBgg',
  'strategy24p',
  'social46p',
  'buyerBgg',
  'negChurn',
]);

const BoardSearchSchema = v.picklist(['open', 'pm18', 'pm9', 'pm0']);
const TurnSearchSchema = v.picklist(['choice', 'play-move-power', 'play-then-move', 'move-first']);

const TunerStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
  history: v.optional(v.array(v.string())),
  deltaMetric: v.optional(
    v.picklist(['eb246', 'eb5', 'raw', 'coalition', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore']),
  ),
  audienceLens: v.optional(AudienceLensSchema),
  aiMode: v.optional(v.picklist(['eb246', 'eb5', 'raw'])),
  filter: v.optional(
    v.object({
      requireCoherent: v.optional(v.boolean()),
      requireGatePass: v.optional(v.boolean()),
      maxDeadEndDodge: v.optional(v.nullable(v.number())),
      boardFilter: v.optional(v.string()),
      turnOrderFilter: v.optional(v.string()),
      minAvgN: v.optional(v.number()),
    }),
  ),
});

const DELTA_OPTIONS: readonly { key: DeltaMetricKey; label: string }[] = [
  { key: 'eb246', label: 'Δ AI (2·4·6P)' },
  { key: 'eb5', label: 'Δ AI (2–6P)' },
  { key: 'coalition', label: 'Δ BGG' },
  { key: 'cqrBgg', label: 'Δ CQR BGG' },
  { key: 'lossPct', label: 'Δ Setbacks' },
  { key: 'teachMin', label: 'Δ Teach' },
  { key: 'raw', label: 'Δ Raw' },
];

function scrollToTargetCurves() {
  if (typeof document === 'undefined') return;
  document.getElementById('tuner-target-curves')?.scrollIntoView({
    behavior: 'smooth',
    block: 'start',
  });
}

export default function TunerPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.tuner);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getTunerQuery(requestedEpoch()));

  const initialKey = createMemo(() => {
    const k = searchParams.key;
    return typeof k === 'string' && k.length > 0 ? k : null;
  });

  const [selectedKey, setSelectedKey] = createSignal(untrack(() => searchParams.key ?? ''));
  const [baselineKey, setBaselineKey] = createSignal<string | null>(
    untrack(() => searchParams.base ?? null),
  );
  const [history, setHistory] = createSignal<string[]>([]);
  const [deltaMetric, setDeltaMetric] = createSignal<DeltaMetricKey>(
    untrack(() => searchParams.delta ?? 'eb246'),
  );
  const [audienceLens, setAudienceLens] = createSignal<AudienceLensKey>(
    untrack(() => searchParams.lens ?? 'coalition'),
  );
  const [aiMode, setAiMode] = createSignal<AiMetricMode>(untrack(() => searchParams.ai ?? 'eb246'));
  const [filter, setFilter] = createSignal<EligibilityFilter>({ ...DEFAULT_ELIGIBILITY });
  const [hydrated, setHydrated] = createSignal(false);
  const [neighborhoodRecords, setNeighborhoodRecords] = createSignal<readonly JointRecord[]>([]);
  const [neighborhoodDetails, setNeighborhoodDetails] = createSignal<
    Record<string, JointConfigDetail>
  >({});
  const [targetOverrides, setTargetOverrides] = createSignal<TargetOverrideMap>(
    untrack(() => parseTargetsParam(searchParams.targets)),
  );
  const [priorityRequests, setPriorityRequests] = createSignal<readonly PriorityRequest[]>([]);
  const [requestingCellKey, setRequestingCellKey] = createSignal<string | null>(null);

  const sweepExtraDomains = createMemo<Partial<Record<EditableAxisKey, readonly string[]>>>(() => {
    const cfg = data().activeSweepConfig;
    if (!cfg) return {};
    const isV2Dataset = data().records.some((r) => r.key.endsWith('|opt'));
    const targetVals: string[] = [];
    if (
      !isV2Dataset &&
      cfg.targetLadders &&
      cfg.axes.target_ladders &&
      cfg.axes.target_ladders.length > 0
    ) {
      const ladderMap = new Map(cfg.targetLadders.map((l) => [l.id, l]));
      for (const lid of cfg.axes.target_ladders) {
        const ladder = ladderMap.get(lid);
        if (!ladder) continue;
        targetVals.push(
          ladder.mode === 'fixed' ? ladder.id : String(Math.round(ladder.autoOffset ?? 0)),
        );
      }
    } else {
      targetVals.push('opt');
    }
    return {
      board: cfg.axes.board,
      turn_order: cfg.axes.turn_order,
      hazards: cfg.axes.hazards,
      void_rule: cfg.axes.void_rule,
      hazard_move: cfg.axes.hazard_move,
      luck: cfg.axes.luck,
      sanctuary_slot: cfg.axes.sanctuary_slot,
      sanctuary_mode: cfg.axes.sanctuary_mode,
      know_how_override: cfg.axes.know_how_override,
      command: cfg.axes.command,
      deck_exhaustion: cfg.axes.deck_exhaustion,
      target_offset: targetVals,
    };
  });

  const mergedRecords = createMemo<readonly JointRecord[]>(() => {
    const base = data().records;
    const extra = neighborhoodRecords();
    if (extra.length === 0) return base;
    const byKey = new Map<string, JointRecord>();
    for (const r of base) byKey.set(r.key, r);
    for (const r of extra) {
      const existing = byKey.get(r.key);
      // Prefer freshly loaded neighborhood record when missing or when both are same source/newer
      if (!existing || existing.bayes?.source === 'surrogate' || r.bayes?.source === 'measured') {
        byKey.set(r.key, r);
      }
    }
    return [...byKey.values()];
  });

  const index = createMemo(() => buildLandscapeIndex(mergedRecords(), sweepExtraDomains()));

  const defaultKey = createMemo(() => {
    const ik = initialKey();
    const idx = index();
    if (ik && (idx.byKey.has(ik) || data().sourceFile === 'v9-sweep.sqlite')) return ik;
    const topBayesKey = data().bayesianRun?.topConfigKey;
    if (topBayesKey && idx.byKey.has(topBayesKey)) return topBayesKey;
    const records = data().records;
    const w3 = records.find(
      (r) =>
        r.coherent &&
        r.okAll &&
        r.tags.includes('W3') &&
        r.axes.board === 'open' &&
        r.axes.hazards === 'physical-only',
    );
    return w3?.key ?? data().topPeakKey ?? records[0]?.key ?? '';
  });

  onSettled(() => {
    const idx = index();
    const isSqliteV9 = data().sourceFile === 'v9-sweep.sqlite';
    const isResolvableKey = (k: string) => {
      const segs = k.split('|').length;
      return idx.byKey.has(k) || (isSqliteV9 && (segs === 12 || segs === 16));
    };
    const saved = readStorage(STORAGE_KEY, v.nullable(TunerStorageSchema), null);
    if (saved) {
      if (!initialKey() && saved.selectedKey && isResolvableKey(saved.selectedKey)) {
        setSelectedKey(saved.selectedKey);
      }
      if (saved.baselineKey && isResolvableKey(saved.baselineKey)) {
        setBaselineKey(saved.baselineKey);
      }
      if (saved.history) {
        setHistory(saved.history.filter((k) => isResolvableKey(k)));
      }
      if (saved.deltaMetric) setDeltaMetric(saved.deltaMetric);
      if (saved.audienceLens) setAudienceLens(saved.audienceLens);
      if (saved.aiMode) setAiMode(saved.aiMode);
      if (saved.filter) setFilter({ ...DEFAULT_ELIGIBILITY, ...saved.filter });
    }
    if (searchParams.key && isResolvableKey(searchParams.key)) {
      setSelectedKey(searchParams.key);
      const linked = idx.byKey.get(searchParams.key);
      if (linked) {
        setFilter((prev) => ({
          ...prev,
          boardFilter:
            !searchParams.board &&
            prev.boardFilter !== 'all' &&
            prev.boardFilter !== linked.axes.board
              ? 'all'
              : prev.boardFilter,
          turnOrderFilter:
            !searchParams.turn &&
            prev.turnOrderFilter !== 'all' &&
            prev.turnOrderFilter !== linked.axes.turn_order
              ? 'all'
              : prev.turnOrderFilter,
          minAvgN: !searchParams.minN && prev.minAvgN > linked.ai.avgN ? 0 : prev.minAvgN,
        }));
      }
    }
    if (searchParams.base && isResolvableKey(searchParams.base)) {
      setBaselineKey(searchParams.base);
    }
    if (searchParams.lens) setAudienceLens(searchParams.lens);
    if (searchParams.ai) setAiMode(searchParams.ai);
    if (searchParams.delta) setDeltaMetric(searchParams.delta);
    if (searchParams.board || searchParams.turn || searchParams.minN) {
      const parsedMinN = searchParams.minN ? Number(searchParams.minN) : Number.NaN;
      setFilter((prev) => ({
        ...prev,
        boardFilter: searchParams.board ?? prev.boardFilter,
        turnOrderFilter: searchParams.turn ?? prev.turnOrderFilter,
        minAvgN: Number.isFinite(parsedMinN) && parsedMinN >= 0 ? parsedMinN : prev.minAvgN,
      }));
    }
    setHydrated(true);
  });

  const activeKey = createMemo(() => selectedKey() || defaultKey());
  const selectedRecord = createMemo(
    () => index().byKey.get(activeKey()) ?? data().records[0] ?? null,
  );
  const baselineRecord = createMemo(() => {
    const bk = baselineKey();
    return bk ? (index().byKey.get(bk) ?? null) : null;
  });

  // Lazily fetch materialized + on-demand ridge-scored 1-edit neighbors for SQLite v9
  // (refreshes cleanly when data().generatedAt bumps on liveSync without teleporting selection).
  let neighborhoodSeq = 0;
  createEffect(
    () => ({
      ready: data().ready,
      sourceFile: data().sourceFile,
      epoch: data().epoch,
      genAt: data().generatedAt,
      ak: activeKey(),
      bk: baselineKey(),
    }),
    ({ ready, sourceFile, epoch, ak, bk }) => {
      if (typeof window === 'undefined' || !ready || sourceFile !== 'v9-sweep.sqlite') return;
      const focus = [ak, bk].filter((k): k is string => Boolean(k && k.length > 0));
      if (focus.length === 0) return;
      const seq = ++neighborhoodSeq;
      void fetchTunerNeighborhood(focus, epoch)
        .then((res) => {
          if (seq !== neighborhoodSeq) return;
          if (res.records.length > 0) setNeighborhoodRecords(res.records);
          if (Object.keys(res.details).length > 0) {
            setNeighborhoodDetails((prev) => ({ ...prev, ...res.details }));
          }
        })
        .catch(() => {});
    },
  );

  const combinedInitialDetails = createMemo(() => ({
    ...data().initialDetails,
    ...neighborhoodDetails(),
  }));

  const detailFor = useConfigDetails(
    combinedInitialDetails,
    () => [selectedRecord()?.key, baselineRecord()?.key],
    () => data().epoch,
  );

  // Sync pending priority GPU requests whenever data refreshes
  createEffect(
    () => ({ ready: data().ready, genAt: data().generatedAt }),
    ({ ready }) => {
      if (typeof window === 'undefined' || !ready) return;
      void fetchPriorityRequests()
        .then((reqs) => setPriorityRequests(reqs))
        .catch(() => {});
    },
  );

  const pendingPriorityKeys = createMemo(() => {
    const out = new Set<string>();
    for (const r of priorityRequests()) {
      out.add(semanticPriorityCellKey(r.axes, r.players, r.target));
    }
    return out;
  });

  const effectiveSelected = createMemo(() => {
    const rec = selectedRecord();
    if (!rec) return null;
    return applyTargetOverrides(rec, detailFor(rec.key), targetOverrides());
  });

  function handleChangeTarget(players: number, target: number) {
    const rec = selectedRecord();
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    const pIdx = players - 2;
    const optTarget = opt?.optimal[pIdx];
    setTargetOverrides((prev) => {
      const next = { ...prev };
      if (optTarget !== undefined && optTarget === target) {
        delete next[players];
      } else {
        next[players] = target;
      }
      return next;
    });
  }

  function handleApplyMonotonic() {
    const rec = selectedRecord();
    const opt = getRecordTargetOpt(rec, rec ? detailFor(rec.key) : null);
    if (!opt) return;
    const next: TargetOverrideMap = {};
    for (let i = 0; i < 5; i++) {
      const p = i + 2;
      const monoT = opt.monotonic[i]!;
      if (monoT !== opt.optimal[i]) next[p] = monoT;
    }
    setTargetOverrides(next);
  }

  function handleResetTargets() {
    setTargetOverrides({});
  }

  async function handleRequestGpuTest(players: number, target: number) {
    const rec = selectedRecord();
    if (!rec) return;
    const cellKey = semanticPriorityCellKey(rec.axes, players, target);
    setRequestingCellKey(cellKey);
    try {
      const res = await submitPriorityTargetRequest({
        axes: rec.axes,
        players,
        target,
        minGames: 16,
      });
      setPriorityRequests((prev) => [
        ...prev.filter((r) => semanticPriorityCellKey(r.axes, r.players, r.target) !== cellKey),
        res.request,
      ]);
    } catch {
      // ignore transient write errors
    } finally {
      setRequestingCellKey((cur) => (cur === cellKey ? null : cur));
    }
  }

  function handleSelectEpoch(nextEpoch: DatasetEpoch) {
    setSelectedKey('');
    setBaselineKey(null);
    setHistory([]);
    setTargetOverrides({});
    setNeighborhoodRecords([]);
    setNeighborhoodDetails({});
    setSearchParams(
      { epoch: nextEpoch, key: undefined, base: undefined, targets: undefined },
      { replace: true, scroll: false },
    );
  }

  createEffect(
    () => ({
      h: hydrated(),
      selectedKey: activeKey(),
      baselineKey: baselineKey(),
      history: history(),
      deltaMetric: deltaMetric(),
      audienceLens: audienceLens(),
      aiMode: aiMode(),
      filter: filter(),
      overrides: targetOverrides(),
      optTargets: getRecordTargetOpt(
        selectedRecord(),
        selectedRecord() ? detailFor(selectedRecord()!.key) : null,
      )?.optimal,
    }),
    ({ h, overrides, optTargets, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
      const nextKey = state.selectedKey || undefined;
      const nextBase = state.baselineKey || undefined;
      const nextLens = state.audienceLens === 'coalition' ? undefined : state.audienceLens;
      const nextAi = state.aiMode === 'eb246' ? undefined : state.aiMode;
      const nextDelta = state.deltaMetric === 'eb246' ? undefined : state.deltaMetric;
      const parsedBoard = v.safeParse(BoardSearchSchema, state.filter.boardFilter);
      const nextBoard = parsedBoard.success ? parsedBoard.output : undefined;
      const parsedTurn = v.safeParse(TurnSearchSchema, state.filter.turnOrderFilter);
      const nextTurn = parsedTurn.success ? parsedTurn.output : undefined;
      const nextMinN = state.filter.minAvgN > 0 ? String(state.filter.minAvgN) : undefined;
      const nextTargets = serializeTargetsParam(overrides, optTargets);
      const cur = untrack(() => ({
        key: searchParams.key,
        base: searchParams.base,
        lens: searchParams.lens,
        ai: searchParams.ai,
        delta: searchParams.delta,
        board: searchParams.board,
        turn: searchParams.turn,
        minN: searchParams.minN,
        targets: searchParams.targets,
      }));
      if (
        cur.key !== nextKey ||
        cur.base !== nextBase ||
        cur.lens !== nextLens ||
        cur.ai !== nextAi ||
        cur.delta !== nextDelta ||
        cur.board !== nextBoard ||
        cur.turn !== nextTurn ||
        cur.minN !== nextMinN ||
        cur.targets !== nextTargets
      ) {
        setSearchParams(
          {
            key: nextKey,
            base: nextBase,
            lens: nextLens,
            ai: nextAi,
            delta: nextDelta,
            board: nextBoard,
            turn: nextTurn,
            minN: nextMinN,
            targets: nextTargets,
          },
          { replace: true, scroll: false },
        );
      }
    },
  );

  const eligibleRecords = createMemo(() =>
    data().records.filter((r) => !classifyEligibility(r, filter()).excluded),
  );
  const frontier = createMemo(() =>
    computeParetoFrontier(eligibleRecords(), audienceLens(), aiMode()),
  );
  const neighbors = createMemo(() => {
    const rec = selectedRecord();
    return rec ? getOneEditNeighbors(index(), rec) : [];
  });
  const ladder = createMemo(() => {
    const rec = selectedRecord();
    return rec ? buildDialLadder(index(), rec, deltaMetric()) : [];
  });

  function selectKey(next: string) {
    const cur = activeKey();
    const isSqliteV9 = data().sourceFile === 'v9-sweep.sqlite';
    const segs = next.split('|').length;
    const valid = index().byKey.has(next) || (isSqliteV9 && (segs === 12 || segs === 16));
    if (!next || next === cur || !valid) return;
    setHistory((prev) => [...prev.slice(-30), cur]);
    setTargetOverrides({});
    setSelectedKey(next);
  }

  function stepBack() {
    const h = history();
    if (h.length === 0) return;
    const prev = h.at(-1)!;
    setHistory(h.slice(0, -1));
    setTargetOverrides({});
    setSelectedKey(prev);
  }

  function togglePin() {
    const rec = selectedRecord();
    if (!rec) return;
    setBaselineKey(baselineKey() === rec.key ? null : rec.key);
  }

  function jumpGlobalBest() {
    const mode = aiMode();
    const best = eligibleRecords().toSorted(
      (a, b) => aiMetricValue(b, mode) - aiMetricValue(a, mode),
    )[0];
    if (best) selectKey(best.key);
  }

  function jumpTopPeak() {
    const topKey = data().topPeakKey;
    if (topKey) selectKey(topKey);
  }

  function jumpBestPareto() {
    const mode = aiMode();
    const best = frontier().toSorted(
      (a, b) => jointScoreForMode(b, mode) - jointScoreForMode(a, mode),
    )[0];
    if (best) selectKey(best.key);
  }

  function handleKeydown(ev: KeyboardEvent) {
    if (
      ev.key === 'Backspace' &&
      !(ev.target instanceof HTMLInputElement) &&
      !(ev.target instanceof HTMLTextAreaElement)
    ) {
      ev.preventDefault();
      stepBack();
    }
  }

  createEffect(
    () => true,
    () => {
      if (typeof window === 'undefined') return undefined;
      window.addEventListener('keydown', handleKeydown);
      return () => window.removeEventListener('keydown', handleKeydown);
    },
  );

  return (
    <Show
      when={data().ready && selectedRecord() ? selectedRecord() : false}
      fallback={
        <section class={`plate ${styles.empty}`}>
          <span class="eyebrow">Tuner unavailable</span>
          <h1>
            Dataset missing from <code>lllab-data/</code>
          </h1>
        </section>
      }
    >
      {(rec) => (
        <div class={styles.tuner}>
          <header class={styles.tunerHead}>
            <h1 class={styles.tunerTitle}>
              Start from a working ruleset, then compare every tested single-rule swap
            </h1>

            <BayesianRunBanner
              epoch={data().epoch}
              availableEpochs={data().availableEpochs}
              bayesianRun={data().bayesianRun}
              model={data().model}
              onSelectEpoch={handleSelectEpoch}
              onSelectTopKey={selectKey}
            />

            <div class={styles.filterStrip} aria-label="Ruleset filters">
              <button
                type="button"
                class={cx('btn', filter().requireCoherent && 'btn-active')}
                onClick={() => setFilter((f) => ({ ...f, requireCoherent: !f.requireCoherent }))}
                title="Hide rule combinations that contradict each other"
              >
                Valid rules
              </button>
              <button
                type="button"
                class={cx('btn', filter().requireGatePass && 'btn-active')}
                onClick={() => setFilter((f) => ({ ...f, requireGatePass: !f.requireGatePass }))}
                title="Hide rulesets that failed minimum balance or pacing checks"
              >
                Passes checks
              </button>
              <select
                id="tuner-board-filter"
                name="boardFilter"
                class={styles.sel}
                aria-label="Filter by board"
                value={filter().boardFilter}
                onChange={(e) => {
                  const val = e.currentTarget.value;
                  setFilter((f) => ({ ...f, boardFilter: val }));
                }}
              >
                <option value="all">All boards</option>
                <option value="open">Open table</option>
                <option value="pm18">Play Mat · 18 loops</option>
                <option value="pm9">Play Mat · 9 loops</option>
                <option value="pm0">Play Mat · 0 loops</option>
              </select>
              <select
                id="tuner-turn-order-filter"
                name="turnOrderFilter"
                class={styles.sel}
                aria-label="Filter by turn order"
                value={filter().turnOrderFilter}
                onChange={(e) => {
                  const val = e.currentTarget.value;
                  setFilter((f) => ({ ...f, turnOrderFilter: val }));
                }}
              >
                <option value="all">All turn orders</option>
                <option value="choice">Choice</option>
                <option value="play-move-power">Play·Move·Power</option>
                <option value="play-then-move">Play·Power·Move</option>
                <option value="move-first">Move-first</option>
              </select>
              <select
                id="tuner-min-n-filter"
                name="minAvgN"
                class={styles.sel}
                aria-label="Minimum games tested"
                value={String(filter().minAvgN)}
                onChange={(e) => {
                  const val = Number(e.currentTarget.value);
                  setFilter((f) => ({ ...f, minAvgN: val }));
                }}
              >
                <option value="0">Any sample</option>
                <option value="24">24+ games</option>
                <option value="36">36+ games</option>
                <option value="84">84+ games</option>
                <option value="180">180+ games</option>
              </select>
              <span class={`mono ${styles.eligCount}`}>
                {eligibleRecords().length.toLocaleString()} shown ·{' '}
                {(data().records.length - eligibleRecords().length).toLocaleString()} filtered out
              </span>
            </div>
          </header>

          <RulesetSentence
            record={rec()}
            baseline={baselineRecord()}
            detail={detailFor(rec().key)}
            ladder={ladder()}
            index={index()}
            metric={deltaMetric()}
            epoch={data().epoch}
            canGoBack={history().length > 0}
            targetOverrides={targetOverrides()}
            onChangeTarget={handleChangeTarget}
            onApplyMonotonic={handleApplyMonotonic}
            onResetTargets={handleResetTargets}
            onFocusTargetCurves={
              detailFor(rec().key)?.targetCurves?.length ? scrollToTargetCurves : undefined
            }
            onSelect={selectKey}
            onBack={stepBack}
            onTogglePin={togglePin}
            onJumpGlobalBest={jumpGlobalBest}
            onJumpPareto={jumpBestPareto}
            onJumpTopPeak={jumpTopPeak}
          />

          <section class="plate">
            <PlateHeader
              number="#01"
              title="Every dot is a tested single-rule swap — click to step there"
              caption={
                detailFor(rec().key)?.targetCurves?.length
                  ? 'Center line = current ruleset · each swap re-optimizes 2P–6P point targets · red ◌ = low confidence · ringed = best swap'
                  : 'Center line = current ruleset · solid dot = confident · red ◌ = low confidence · ringed = best swap'
              }
              controls={
                <For each={DELTA_OPTIONS}>
                  {(opt) => (
                    <button
                      type="button"
                      class={cx('btn', deltaMetric() === opt.key && 'btn-active')}
                      onClick={() => setDeltaMetric(opt.key)}
                    >
                      {opt.label}
                    </button>
                  )}
                </For>
              }
            />
            <DialLadder rows={ladder()} metric={deltaMetric()} onSelect={selectKey} />
          </section>

          <ConfigDossier
            record={effectiveSelected()?.record ?? rec()}
            baseline={baselineRecord()}
            detail={effectiveSelected()?.detail ?? detailFor(rec().key)}
            baselineDetail={detailFor(baselineRecord()?.key)}
            targetOverrideSummary={effectiveSelected()?.overrideSummary ?? null}
            targetOverrides={targetOverrides()}
            onResetTargets={handleResetTargets}
            onPin={togglePin}
            wide
          />

          <TargetCurvesPanel
            record={rec()}
            detail={detailFor(rec().key)}
            overrides={targetOverrides()}
            onChangeTarget={handleChangeTarget}
            onApplyMonotonic={handleApplyMonotonic}
            onResetOverrides={handleResetTargets}
            pendingPriorityKeys={pendingPriorityKeys()}
            requestingCellKey={requestingCellKey()}
            onRequestGpuTest={(p, t) => void handleRequestGpuTest(p, t)}
            plateNumber="#02"
          />

          <section class="plate">
            <PlateHeader
              number={detailFor(rec().key)?.targetCurves?.length ? '#03' : '#02'}
              title="AI playability vs. player appeal (filtered rulesets dimmed)"
              caption={`${eligibleRecords().length.toLocaleString()} passing · ${frontier().length} top trade-offs under active filters`}
              controls={
                <>
                  <select
                    id="tuner-audience-lens"
                    name="audienceLens"
                    class={styles.sel}
                    aria-label="Player metric for Y-axis"
                    value={audienceLens()}
                    onChange={(e) => {
                      const parsed = v.safeParse(AudienceLensSchema, e.currentTarget.value);
                      if (parsed.success) setAudienceLens(parsed.output);
                    }}
                  >
                    <For each={AUDIENCE_LENSES}>
                      {(lens) => <option value={lens.key}>{lens.shortLabel}</option>}
                    </For>
                  </select>
                  <div class={styles.segToggle} role="group" aria-label="AI score mode">
                    <button
                      type="button"
                      class={cx(styles.segOpt, aiMode() === 'eb246' && styles.isOn)}
                      onClick={() => setAiMode('eb246')}
                      title="Sample-size-adjusted AI balance across 2, 4, and 6 players"
                    >
                      2·4·6P
                    </button>
                    <button
                      type="button"
                      class={cx(styles.segOpt, aiMode() === 'eb5' && styles.isOn)}
                      onClick={() => setAiMode('eb5')}
                      title="Sample-size-adjusted AI balance across all five player counts (2P–6P)"
                    >
                      2–6P
                    </button>
                    <button
                      type="button"
                      class={cx(styles.segOpt, aiMode() === 'raw' && styles.isOn)}
                      onClick={() => setAiMode('raw')}
                      title="Unadjusted average AI score"
                    >
                      Raw
                    </button>
                  </div>
                </>
              }
            />
            <ParetoScatter
              records={data().records}
              frontier={frontier()}
              selectedKey={rec().key}
              baselineKey={baselineRecord()?.key ?? null}
              filter={filter()}
              aiMode={aiMode()}
              audienceLens={audienceLens()}
              height="420px"
              onSelect={selectKey}
            />
          </section>

          <section class="plate">
            <PlateHeader
              number={detailFor(rec().key)?.targetCurves?.length ? '#04' : '#03'}
              title={`${neighbors().length} tested single-rule swaps`}
              caption="Click any row to step · press Backspace to go back"
            />
            <NeighborhoodTable edges={neighbors()} originRecord={rec()} onSelect={selectKey} />
          </section>
        </div>
      )}
    </Show>
  );
}
