import { useSearchParams } from '@solidjs/router';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
} from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { usePriorityGpuQueue } from '~/lib/client/priorityQueue';
import { getTunerQuery } from '~/lib/client/queries';
import { BayesianRunBanner } from '~/lib/components/BayesianRunBanner';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { DialLadder } from '~/lib/components/DialLadder';
import { NeighborhoodTable } from '~/lib/components/NeighborhoodTable';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { RulesetSentence, type JumpTargetMeta } from '~/lib/components/RulesetSentence';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  audienceLensValue,
  buildDialLadder,
  buildLandscapeIndex,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  getOneEditNeighbors,
  type AiMetricMode,
  type AudienceLensKey,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import { formatAxisValue, type EditableAxisKey } from '~/lib/domain/ruleset';
import type { DatasetEpoch, JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  applyTargetOverrides,
  getRecordTargetOpt,
  parseTargetsParam,
  serializeTargetsParam,
  stripTrailingTargetsFromLabel,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import { fetchTunerNeighborhood } from '~/lib/server/rpc';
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

const BoardSearchSchema = v.picklist(['all', 'open', 'pm18', 'pm9', 'pm0']);
const TurnSearchSchema = v.picklist([
  'all',
  'choice',
  'play-move-power',
  'play-then-move',
  'move-first',
]);

const TunerStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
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
  const reducedMotion =
    typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  document.getElementById('tuner-target-curves')?.scrollIntoView({
    behavior: reducedMotion ? 'auto' : 'smooth',
    block: 'nearest',
  });
}

function formatLensScore(val: number, lens: AudienceLensKey): string {
  if (lens === 'probBgg750') return `${val.toFixed(0)}%`;
  if (lens === 'negChurn') return `${Math.abs(val).toFixed(1)}%`;
  return val.toFixed(3);
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    target.isContentEditable
  );
}

export default function TunerPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.tuner);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getTunerQuery(requestedEpoch()));

  // URL searchParams are the single source of truth for all shareable/navigable state,
  // so browser Back/Forward and direct links work natively without shadow-signal drift.
  const urlKey = createMemo(() => {
    const k = searchParams.key;
    return typeof k === 'string' && k.length > 0 ? k : '';
  });
  const baselineKey = createMemo<string | null>(() => {
    const b = searchParams.base;
    return typeof b === 'string' && b.length > 0 ? b : null;
  });
  const deltaMetric = createMemo<DeltaMetricKey>(() => searchParams.delta ?? 'eb246');
  const audienceLens = createMemo<AudienceLensKey>(() => searchParams.lens ?? 'coalition');
  const aiMode = createMemo<AiMetricMode>(() => searchParams.ai ?? 'eb246');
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

  const filter = createMemo<EligibilityFilter>(() => {
    const parsedMinN = searchParams.minN ? Number(searchParams.minN) : 0;
    return {
      requireCoherent: requireCoherent(),
      requireGatePass: requireGatePass(),
      maxDeadEndDodge: null,
      boardFilter: searchParams.board ?? 'all',
      turnOrderFilter: searchParams.turn ?? 'all',
      minAvgN: Number.isFinite(parsedMinN) && parsedMinN > 0 ? parsedMinN : 0,
    };
  });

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
      if (!existing || existing.bayes?.source === 'surrogate' || r.bayes?.source === 'measured') {
        byKey.set(r.key, r);
      }
    }
    return [...byKey.values()];
  });

  const index = createMemo(() => buildLandscapeIndex(mergedRecords(), sweepExtraDomains()));

  const defaultKey = createMemo(() => {
    const topBayesKey = data().bayesianRun?.topConfigKey;
    const idx = index();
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

  function isResolvableKey(k: string): boolean {
    if (!k) return false;
    const isSqliteV9 = data().sourceFile === 'v9-sweep.sqlite';
    const segs = k.split('|').length;
    return index().byKey.has(k) || (isSqliteV9 && (segs === 12 || segs === 16));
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

  // Restore saved localStorage preferences once on mount ONLY for params absent from the URL,
  // and register guarded browser keyboard/history listeners.
  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(TunerStorageSchema), null);
    if (saved) {
      if (saved.filter?.requireCoherent !== undefined) {
        setRequireCoherent(saved.filter.requireCoherent);
      }
      if (saved.filter?.requireGatePass !== undefined) {
        setRequireGatePass(saved.filter.requireGatePass);
      }

      const patch: Parameters<typeof setSearchParams>[0] = {};
      let hasPatch = false;

      if (!searchParams.key && saved.selectedKey && isResolvableKey(saved.selectedKey)) {
        patch.key = saved.selectedKey;
        hasPatch = true;
      }
      if (!searchParams.base && saved.baselineKey && isResolvableKey(saved.baselineKey)) {
        patch.base = saved.baselineKey;
        hasPatch = true;
      }
      if (!searchParams.delta && saved.deltaMetric && saved.deltaMetric !== 'eb246') {
        patch.delta = saved.deltaMetric;
        hasPatch = true;
      }
      if (!searchParams.lens && saved.audienceLens && saved.audienceLens !== 'coalition') {
        patch.lens = saved.audienceLens;
        hasPatch = true;
      }
      if (!searchParams.ai && saved.aiMode && saved.aiMode !== 'eb246') {
        patch.ai = saved.aiMode;
        hasPatch = true;
      }
      if (!searchParams.board && saved.filter?.boardFilter && saved.filter.boardFilter !== 'all') {
        const parsedBoard = v.safeParse(BoardSearchSchema, saved.filter.boardFilter);
        if (parsedBoard.success && parsedBoard.output !== 'all') {
          patch.board = parsedBoard.output;
          hasPatch = true;
        }
      }
      if (
        !searchParams.turn &&
        saved.filter?.turnOrderFilter &&
        saved.filter.turnOrderFilter !== 'all'
      ) {
        const parsedTurn = v.safeParse(TurnSearchSchema, saved.filter.turnOrderFilter);
        if (parsedTurn.success && parsedTurn.output !== 'all') {
          patch.turn = parsedTurn.output;
          hasPatch = true;
        }
      }
      if (!searchParams.minN && saved.filter?.minAvgN && saved.filter.minAvgN > 0) {
        patch.minN = String(saved.filter.minAvgN);
        hasPatch = true;
      }

      if (hasPatch) {
        setSearchParams(patch, { replace: true, scroll: false });
      }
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

  // Persist current preferences to localStorage (read-only mirror; never writes back to URL).
  createEffect(
    () => ({
      h: hydrated(),
      selectedKey: activeKey(),
      baselineKey: baselineKey(),
      deltaMetric: deltaMetric(),
      audienceLens: audienceLens(),
      aiMode: aiMode(),
      filter: filter(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
    },
  );

  // Lazily fetch materialized + on-demand ridge-scored 1-edit neighbors AND details for SQLite v9.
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

  // On SQLite v9, `fetchTunerNeighborhood` already returns details for `[activeKey, baselineKey]`.
  // Skipping duplicate `fetchConfigDetails` RPCs cuts click traffic in half while keeping v7 archive support intact.
  const detailFor = useConfigDetails(
    combinedInitialDetails,
    () =>
      data().sourceFile === 'v9-sweep.sqlite' ? [] : [selectedRecord()?.key, baselineRecord()?.key],
    () => data().epoch,
    () => data().generatedAt,
  );

  const gpuQueue = usePriorityGpuQueue(() => ({
    ready: data().ready,
    genAt: data().generatedAt,
  }));

  const effectiveSelected = createMemo(() => {
    const rec = selectedRecord();
    if (!rec) return null;
    return applyTargetOverrides(rec, detailFor(rec.key), targetOverrides());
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
    const next: TargetOverrideMap = {};
    for (let i = 0; i < 5; i++) {
      const p = i + 2;
      const monoT = opt.monotonic[i]!;
      if (monoT !== opt.optimal[i]) next[p] = monoT;
    }
    updateTargetOverrides(next);
  }

  function handleResetTargets() {
    setSearchParams({ targets: undefined }, { replace: true, scroll: false });
  }

  async function handleRequestGpuTest(players: number, target: number) {
    const rec = selectedRecord();
    if (!rec) return;
    await gpuQueue.requestGpuTest(rec.axes, players, target);
  }

  async function handleRequestAllGpuTests(
    cells: readonly { readonly players: number; readonly target: number }[],
  ) {
    const rec = selectedRecord();
    if (!rec) return;
    await gpuQueue.requestGpuTestsBatch(rec.axes, cells);
  }

  function handleSelectEpoch(nextEpoch: DatasetEpoch) {
    setStepBackDepth(0);
    setNeighborhoodRecords([]);
    setNeighborhoodDetails({});
    setSearchParams(
      { epoch: nextEpoch, key: undefined, base: undefined, targets: undefined },
      { replace: false, scroll: false },
    );
  }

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

  const activeLensMeta = createMemo(
    () => AUDIENCE_LENSES.find((l) => l.key === audienceLens()) ?? AUDIENCE_LENSES[0]!,
  );

  // Three genuinely orthogonal, filter-aware jump targets with live scores and tooltips.
  const bestAiTarget = createMemo<JumpTargetMeta>(() => {
    const mode = aiMode();
    const best = eligibleRecords().toSorted(
      (a, b) => aiMetricValue(b, mode) - aiMetricValue(a, mode),
    )[0];
    if (!best) return { key: null, scoreText: null, label: 'Best AI score' };
    return {
      key: best.key,
      label: 'Best AI score',
      scoreText: aiMetricValue(best, mode).toFixed(1),
      title: `Highest AI playability (${aiMetricValue(best, mode).toFixed(2)}) in active filters: ${stripTrailingTargetsFromLabel(best.label)}`,
    };
  });

  const bestAudienceTarget = createMemo<JumpTargetMeta>(() => {
    const lens = audienceLens();
    const meta = activeLensMeta();
    const best = eligibleRecords().toSorted((a, b) => {
      const diff = audienceLensValue(b, lens) - audienceLensValue(a, lens);
      if (Math.abs(diff) > 1e-6) return diff;
      return (b.jointScore5p ?? b.jointScore) - (a.jointScore5p ?? a.jointScore);
    })[0];
    const label = `Best ${meta.shortLabel}`;
    if (!best) return { key: null, scoreText: null, label };
    const score = formatLensScore(audienceLensValue(best, lens), lens);
    return {
      key: best.key,
      label,
      scoreText: score,
      title: `Highest ${meta.shortLabel} (${score}) in active filters: ${stripTrailingTargetsFromLabel(best.label)}`,
    };
  });

  const bestTradeoffTarget = createMemo<JumpTargetMeta>(() => {
    const pool = frontier().length > 0 ? frontier() : eligibleRecords();
    const best = pool.toSorted(
      (a, b) => (b.jointScore5p ?? b.jointScore) - (a.jointScore5p ?? a.jointScore),
    )[0];
    if (!best) return { key: null, scoreText: null, label: 'Best overall trade-off' };
    const score = (best.jointScore5p ?? best.jointScore).toFixed(2);
    return {
      key: best.key,
      label: 'Best overall trade-off',
      scoreText: score,
      title: `Highest 2P–6P combined score (${score}) on the active Pareto frontier: ${stripTrailingTargetsFromLabel(best.label)}`,
    };
  });

  function selectKey(next: string) {
    const cur = activeKey();
    if (!next || next === cur || !isResolvableKey(next)) return;
    setStepBackDepth((d) => d + 1);
    setSearchParams({ key: next, targets: undefined }, { replace: false, scroll: false });
  }

  function handleInspectGlobalBest(topKey: string) {
    if (!topKey || !isResolvableKey(topKey)) return;
    const rec = index().byKey.get(topKey);
    const patch: Parameters<typeof setSearchParams>[0] = {
      key: topKey,
      targets: undefined,
    };
    if (rec) {
      const f = filter();
      if (f.boardFilter !== 'all' && f.boardFilter !== rec.axes.board) {
        patch.board = undefined;
      }
      if (f.turnOrderFilter !== 'all' && f.turnOrderFilter !== rec.axes.turn_order) {
        patch.turn = undefined;
      }
      if (f.minAvgN > 0 && rec.ai.avgN < f.minAvgN) {
        patch.minN = undefined;
      }
    }
    if (topKey !== activeKey()) {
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

  function hrefForNeighborKey(nextKey: string): string {
    return paths.rules.tuner({
      key: nextKey,
      base: searchParams.base,
      epoch: searchParams.epoch,
      lens: searchParams.lens,
      ai: searchParams.ai,
      delta: searchParams.delta,
      board: searchParams.board,
      turn: searchParams.turn,
      minN: searchParams.minN,
    });
  }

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
              selectedKey={rec().key}
              onSelectEpoch={handleSelectEpoch}
              onSelectTopKey={handleInspectGlobalBest}
            />

            <div class={styles.filterStrip} aria-label="Ruleset filters">
              <button
                type="button"
                class={cx('btn', filter().requireCoherent && 'btn-active')}
                aria-pressed={filter().requireCoherent ? 'true' : 'false'}
                onClick={() => setRequireCoherent((prev) => !prev)}
                title="Hide rule combinations that contradict each other"
              >
                Valid rules
              </button>
              <button
                type="button"
                class={cx('btn', filter().requireGatePass && 'btn-active')}
                aria-pressed={filter().requireGatePass ? 'true' : 'false'}
                onClick={() => setRequireGatePass((prev) => !prev)}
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
                  const parsed = v.safeParse(BoardSearchSchema, e.currentTarget.value);
                  if (parsed.success) {
                    setSearchParams(
                      { board: parsed.output === 'all' ? undefined : parsed.output },
                      { replace: true, scroll: false },
                    );
                  }
                }}
              >
                <option value="all">All boards</option>
                <option value="open">{formatAxisValue('board', 'open')}</option>
                <option value="pm18">{formatAxisValue('board', 'pm18')}</option>
                <option value="pm9">{formatAxisValue('board', 'pm9')}</option>
                <option value="pm0">{formatAxisValue('board', 'pm0')}</option>
              </select>
              <select
                id="tuner-turn-order-filter"
                name="turnOrderFilter"
                class={styles.sel}
                aria-label="Filter by turn order"
                value={filter().turnOrderFilter}
                onChange={(e) => {
                  const parsed = v.safeParse(TurnSearchSchema, e.currentTarget.value);
                  if (parsed.success) {
                    setSearchParams(
                      { turn: parsed.output === 'all' ? undefined : parsed.output },
                      { replace: true, scroll: false },
                    );
                  }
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
                  setSearchParams(
                    { minN: Number.isFinite(val) && val > 0 ? String(val) : undefined },
                    { replace: true, scroll: false },
                  );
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
            canGoBack={stepBackDepth() > 0}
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
            bestAiTarget={bestAiTarget()}
            bestAudienceTarget={bestAudienceTarget()}
            bestTradeoffTarget={bestTradeoffTarget()}
            onJumpGlobalBest={jumpGlobalBest}
            onJumpBestAudience={jumpBestAudience}
            onJumpPareto={jumpBestPareto}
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
                      onClick={() =>
                        setSearchParams(
                          { delta: opt.key === 'eb246' ? undefined : opt.key },
                          { replace: true, scroll: false },
                        )
                      }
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
            pendingPriorityKeys={gpuQueue.pendingPriorityKeys()}
            requestingCellKeys={gpuQueue.requestingCellKeys()}
            gpuQueueError={gpuQueue.queueError()}
            onRequestGpuTest={(p, t) => void handleRequestGpuTest(p, t)}
            onRequestAllGpuTests={(cells) => void handleRequestAllGpuTests(cells)}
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
                      if (parsed.success) {
                        setSearchParams(
                          { lens: parsed.output === 'coalition' ? undefined : parsed.output },
                          { replace: true, scroll: false },
                        );
                      }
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
                      onClick={() =>
                        setSearchParams({ ai: undefined }, { replace: true, scroll: false })
                      }
                      title="Sample-size-adjusted AI balance across 2, 4, and 6 players"
                    >
                      2·4·6P
                    </button>
                    <button
                      type="button"
                      class={cx(styles.segOpt, aiMode() === 'eb5' && styles.isOn)}
                      onClick={() =>
                        setSearchParams({ ai: 'eb5' }, { replace: true, scroll: false })
                      }
                      title="Sample-size-adjusted AI balance across all five player counts (2P–6P)"
                    >
                      2–6P
                    </button>
                    <button
                      type="button"
                      class={cx(styles.segOpt, aiMode() === 'raw' && styles.isOn)}
                      onClick={() =>
                        setSearchParams({ ai: 'raw' }, { replace: true, scroll: false })
                      }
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
              caption="Click any row to step · press Backspace or Browser Back to go back"
            />
            <NeighborhoodTable
              edges={neighbors()}
              originRecord={rec()}
              hrefForKey={hrefForNeighborKey}
              onSelect={selectKey}
            />
          </section>
        </div>
      )}
    </Show>
  );
}
