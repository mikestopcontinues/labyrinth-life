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
import { usePriorityGpuQueue } from '~/lib/client/priorityQueue';
import { getRulesQuery } from '~/lib/client/queries';
import {
  BoardFilterSchema,
  readRulesViewPrefs,
  writeRulesViewPrefs,
  type BoardFilterValue,
} from '~/lib/client/rulesViewPrefs';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { DialLadder } from '~/lib/components/DialLadder';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { RulesetSentence, type JumpTargetMeta } from '~/lib/components/RulesetSentence';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import {
  aiMetricValue,
  bggRatingValue,
  buildDialLadder,
  buildLandscapeIndex,
  classifyConfidence,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  jointScoreValue,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import {
  formatAxisValue,
  formatRulesetLines,
  formatRulesetRowLabel,
  type EditableAxisKey,
  type RulesetDisplayToken,
} from '~/lib/domain/ruleset';
import type { DatasetEpoch, JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  applyTargetOverrides,
  formatTargetVector,
  getRecordTargetOpt,
  hasActiveTargetAtBound,
  monotonicDirectionLabel,
  parseTargetsParam,
  serializeTargetsParam,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import { fetchTunerNeighborhood } from '~/lib/client/api';
import { buildPlaytestHref } from '~/lib/domain/playtestLink';
import { paths } from '~/router';
import {
  Badge,
  Button,
  buttonClassName,
  DataTable,
  EmptyState,
  FilterBar,
  LowConfMark,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
  PowerSwatch,
  Select,
  TableScroll,
} from '~/ui';
import styles from './RulesPage.module.css';

const STORAGE_KEY = 'lllab-tuner-state-v1';

const TurnSearchSchema = v.picklist(['all', 'choice', 'play-then-move', 'move-first']);

const RulesStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
  deltaMetric: v.optional(v.picklist(['eb5', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore'])),
  filter: v.optional(
    v.object({
      requireCoherent: v.optional(v.boolean()),
      requireGatePass: v.optional(v.boolean()),
      maxDeadEndDodge: v.optional(v.nullable(v.number())),
      turnOrderFilter: v.optional(v.string()),
      minAvgN: v.optional(v.number()),
    }),
  ),
});

const DELTA_OPTIONS: readonly { key: DeltaMetricKey; label: string }[] = [
  { key: 'eb5', label: 'Δ AI (2P–5P)' },
  { key: 'cqrBgg', label: 'Δ BGG' },
  { key: 'lossPct', label: 'Δ Setbacks' },
  { key: 'teachMin', label: 'Δ Teach' },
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

function RulesetTokenLine(props: { tokens: readonly RulesetDisplayToken[]; primary?: boolean }) {
  return (
    <span data-rule-line="" class={cx(styles.ruleLine, props.primary && styles.ruleLinePrimary)}>
      <For each={props.tokens} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
        {(tok, idx) => (
          <>
            <Show when={idx() > 0}>
              <span class={styles.ruleSep} aria-hidden="true">
                ·
              </span>
            </Show>
            <span class={styles.ruleTok}>
              <Show when={tok().swatch}>{(sw) => <PowerSwatch color={sw()} />}</Show>
              <span>{tok().text}</span>
            </span>
          </>
        )}
      </For>
    </span>
  );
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

export default function RulesPage() {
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

  const sweepExtraDomains = createMemo<Partial<Record<EditableAxisKey, readonly string[]>>>(() => {
    const cfg = data().activeSweepConfig;
    if (!cfg) return {};
    return {
      board: cfg.axes.board,
      turn_order: cfg.axes.turn_order,
      power_use: cfg.axes.power_use,
      fresh_hex: cfg.axes.fresh_hex,
      mid_stride_play: cfg.axes.mid_stride_play,
      two_player_mode: cfg.axes.two_player_mode,
      hazards: cfg.axes.hazards,
      hazard_move: cfg.axes.hazard_move,
      void_rule: cfg.axes.void_rule,
      goal_swap: cfg.axes.goal_swap,
      market_mode: cfg.axes.market_mode,
      luck: cfg.axes.luck,
      sanctuary_slot: cfg.axes.sanctuary_slot,
      sanctuary_mode: cfg.axes.sanctuary_mode,
      know_how_override: cfg.axes.know_how_override,
      command: cfg.axes.command,
      side_hustle_mode: cfg.axes.side_hustle_mode,
      greed_reinvention: cfg.axes.greed_reinvention,
      creativity_mode: cfg.axes.creativity_mode,
      faith_mode: cfg.axes.faith_mode,
      deck_exhaustion: cfg.axes.deck_exhaustion,
      chapters_mode: cfg.axes.chapters_mode,
      last_lap_finale: cfg.axes.last_lap_finale,
      target_offset: ['opt'],
    };
  });

  const baseRecordsByKey = createMemo(() => {
    const map = new Map<string, JointRecord>();
    for (const r of data().records) map.set(r.key, r);
    return map;
  });

  const mergedRecords = createMemo<readonly JointRecord[]>(() => {
    const base = data().records;
    const extra = neighborhoodRecords();
    if (extra.length === 0) return base;
    const byKey = new Map(baseRecordsByKey());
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
    const saved = readStorage(STORAGE_KEY, v.nullable(RulesStorageSchema), null);
    const patch: Parameters<typeof setSearchParams>[0] = {};
    let hasPatch = false;

    if (!searchParams.board && sharedPrefs.boardFilter !== 'all') {
      patch.board = sharedPrefs.boardFilter;
      hasPatch = true;
    }

    if (saved) {
      if (saved.filter?.requireCoherent !== undefined) {
        setRequireCoherent(saved.filter.requireCoherent);
      }
      if (saved.filter?.requireGatePass !== undefined) {
        setRequireGatePass(saved.filter.requireGatePass);
      }

      if (!searchParams.key && saved.selectedKey && isResolvableKey(saved.selectedKey)) {
        patch.key = saved.selectedKey;
        hasPatch = true;
      }
      if (!searchParams.base && saved.baselineKey && isResolvableKey(saved.baselineKey)) {
        patch.base = saved.baselineKey;
        hasPatch = true;
      }
      if (!searchParams.delta && saved.deltaMetric && saved.deltaMetric !== 'eb5') {
        patch.delta = saved.deltaMetric;
        hasPatch = true;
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
    }

    if (hasPatch) {
      setSearchParams(patch, { replace: true, scroll: false });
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
      writeStorage(STORAGE_KEY, {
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

  createEffect(
    () => ({
      ready: data().ready,
      sourceFile: data().sourceFile,
      epoch: data().epoch,
      genAt: data().generatedAt,
      ak: activeKey(),
      bk: baselineKey(),
      retrySeq: detailRetrySeq(),
    }),
    ({ ready, sourceFile, epoch, genAt, ak, bk }) => {
      const datasetSig = `${epoch ?? ''}:${genAt ?? ''}`;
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
                const existing = byKey.get(r.key) ?? baseByKey.get(r.key);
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
    () =>
      detailRetrySeq() > 0
        ? `${data().generatedAt ?? ''}:r${detailRetrySeq()}`
        : data().generatedAt,
  );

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
    for (let i = 0; i < 4; i++) {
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

  const eligibleRecords = createMemo(() =>
    data().records.filter((r) => !classifyEligibility(r, filter()).excluded),
  );

  const frontier = createMemo(() => computeParetoFrontier(eligibleRecords()));
  const hasDecoupledTargets = createMemo(() => frontier().some((r) => Boolean(r.bayes?.targetOpt)));

  const ladder = createMemo(() => {
    const rec = selectedRecord();
    return rec ? buildDialLadder(index(), rec, deltaMetric()) : [];
  });

  const bestAiTarget = createMemo<JumpTargetMeta>(() => {
    const pool = eligibleRecords();
    const best = pool.toSorted((a, b) => {
      const diff = aiMetricValue(b) - aiMetricValue(a);
      if (Math.abs(diff) > 1e-6) return diff;
      return jointScoreValue(b) - jointScoreValue(a);
    })[0];
    if (!best) return { key: null, scoreText: null, label: 'Best AI score' };
    const score = aiMetricValue(best).toFixed(1);
    return {
      key: best.key,
      label: 'Best AI score',
      scoreText: score,
      title: `Highest 2P–5P AI score (${score}): ${formatRulesetRowLabel(best.axes)}`,
    };
  });

  const bestAudienceTarget = createMemo<JumpTargetMeta>(() => {
    const pool = eligibleRecords();
    const best = pool.toSorted((a, b) => {
      const diff = bggRatingValue(b) - bggRatingValue(a);
      if (Math.abs(diff) > 1e-6) return diff;
      return jointScoreValue(b) - jointScoreValue(a);
    })[0];
    const label = 'Best BGG Rating';
    if (!best) return { key: null, scoreText: null, label };
    const score = bggRatingValue(best).toFixed(3);
    return {
      key: best.key,
      label,
      scoreText: score,
      title: `Highest BGG Rating (${score}): ${formatRulesetRowLabel(best.axes)}`,
    };
  });

  const bestTradeoffTarget = createMemo<JumpTargetMeta>(() => {
    const pool = frontier().length > 0 ? frontier() : eligibleRecords();
    const best = pool.toSorted((a, b) => jointScoreValue(b) - jointScoreValue(a))[0];
    if (!best) return { key: null, scoreText: null, label: 'Best overall trade-off' };
    const score = jointScoreValue(best).toFixed(2);
    return {
      key: best.key,
      label: 'Best overall trade-off',
      scoreText: score,
      title: `Highest 2P–5P combined score (${score}): ${formatRulesetRowLabel(best.axes)}`,
    };
  });

  function selectKey(next: string) {
    const cur = activeKey();
    if (!next || next === cur || !isResolvableKey(next)) return;
    setNeighborhoodPending(needsNeighborhoodFetch(next));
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

  return (
    <Show
      when={data().ready && selectedRecord() ? selectedRecord() : false}
      fallback={
        <EmptyState
          eyebrow="Rules unavailable"
          title={
            <>
              Dataset missing from <code>lllab-data/</code>
            </>
          }
        />
      }
    >
      {(rec) => (
        <PageShell class={styles.rulesPage}>
          <PageHeader
            title="Rules"
            actions={
              <>
                <a
                  class={buttonClassName()}
                  href={buildPlaytestHref(rec().axes, effectiveSelected()?.activeTargets)}
                  target="_blank"
                  rel="noopener noreferrer"
                  title="Open this ruleset in the interactive Playtest browser app"
                >
                  Playtest
                </a>
                <Show when={data().bayesianRun?.topConfigKey}>
                  {(topKey) => (
                    <Button
                      active={rec().key === topKey()}
                      aria-pressed={rec().key === topKey() ? 'true' : 'false'}
                      onClick={() => handleInspectGlobalBest(topKey())}
                    >
                      {rec().key === topKey() ? 'Viewing Best' : 'Inspect Best'}
                    </Button>
                  )}
                </Show>
              </>
            }
          />

          <Show when={detailLoadError()}>
            {(err) => (
              <Plate variant="danger" role="alert">
                <div
                  style={{
                    display: 'flex',
                    'align-items': 'center',
                    'justify-content': 'space-between',
                    gap: '0.75rem',
                    'flex-wrap': 'wrap',
                  }}
                >
                  <span>Could not load ruleset details: {err()}</span>
                  <Button size="sm" onClick={handleRetryDetailLoad}>
                    Retry
                  </Button>
                </div>
              </Plate>
            )}
          </Show>

          <FilterBar
            aria-label="Ruleset filters"
            meta={
              <>
                {eligibleRecords().length.toLocaleString()} shown ·{' '}
                {(data().records.length - eligibleRecords().length).toLocaleString()} filtered out
              </>
            }
          >
            <Button
              active={filter().requireCoherent}
              aria-pressed={filter().requireCoherent ? 'true' : 'false'}
              onClick={() => setRequireCoherent((prev) => !prev)}
              title="Hide rule combinations that contradict each other"
            >
              Valid rules
            </Button>
            <Button
              active={filter().requireGatePass}
              aria-pressed={filter().requireGatePass ? 'true' : 'false'}
              onClick={() => setRequireGatePass((prev) => !prev)}
              title="Hide rulesets that failed minimum balance or pacing checks"
            >
              Passes checks
            </Button>
            <Select
              id="rules-board-filter"
              name="boardFilter"
              aria-label="Filter by board"
              value={filter().boardFilter}
              onChange={(e) => {
                const parsed = v.safeParse(BoardFilterSchema, e.currentTarget.value);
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
            </Select>
            <Select
              id="rules-turn-order-filter"
              name="turnOrderFilter"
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
              <option value="choice">{formatAxisValue('turn_order', 'choice')}</option>
              <option value="move-first">{formatAxisValue('turn_order', 'move-first')}</option>
              <option value="play-then-move">
                {formatAxisValue('turn_order', 'play-then-move')}
              </option>
            </Select>
            <Select
              id="rules-min-n-filter"
              name="minAvgN"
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
            </Select>
          </FilterBar>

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

          <Plate>
            <PlateHeader number="#01" title="AI Balance vs. Player Appeal" />
            <ParetoScatter
              records={data().records}
              frontier={frontier()}
              selectedKey={rec().key}
              baselineKey={baselineRecord()?.key ?? null}
              filter={filter()}
              height="440px"
              onSelect={selectKey}
            />
          </Plate>

          <Plate>
            <PlateHeader number="#02" title="Top Trade-Off Rulesets" />
            <TableScroll>
              <DataTable interactive>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Ruleset</th>
                    <Show when={hasDecoupledTargets()}>
                      <th
                        class="num"
                        title="Independently optimized 2P–5P point targets for each ruleset"
                      >
                        Targets (2P–5P)
                      </th>
                    </Show>
                    <th class="num">AI (2P–5P)</th>
                    <th class="num">Games</th>
                    <th class="num">BGG</th>
                    <th class="num">Setbacks</th>
                    <th class="num">Teach</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={frontier()} keyed={(r) => r.key}>
                    {(r, i) => (
                      <tr
                        class={cx(r().key === rec().key && 'is-selected')}
                        onClick={(ev) => {
                          if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                          if (ev.target instanceof Element && ev.target.closest('a, button'))
                            return;
                          selectKey(r().key);
                        }}
                      >
                        <td class="mono">{i() + 1}</td>
                        <td>
                          {(() => {
                            const lines = createMemo(() => formatRulesetLines(r().axes));
                            return (
                              <a
                                href={hrefForKey(r().key)}
                                class={styles.rowLink}
                                onClick={(ev) => {
                                  if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                                  ev.preventDefault();
                                  selectKey(r().key);
                                }}
                              >
                                <span class={styles.ruleLines}>
                                  <RulesetTokenLine tokens={lines().turn} primary />
                                  <RulesetTokenLine tokens={lines().hazardsVoid} />
                                  <RulesetTokenLine tokens={lines().powersEndgame} />
                                </span>
                              </a>
                            );
                          })()}
                        </td>
                        <Show when={hasDecoupledTargets()}>
                          <td class="num mono">
                            <Show when={r().bayes?.targetOpt} fallback="—">
                              {(opt) => (
                                <span
                                  title={`Optimal: ${formatTargetVector(opt().optimal)} · Monotonic (${monotonicDirectionLabel(opt().monotonic)}): ${formatTargetVector(opt().monotonic)}`}
                                >
                                  {formatTargetVector(opt().optimal)}
                                  <Show when={hasActiveTargetAtBound(opt())}>
                                    {' '}
                                    <Badge tone="caution">bound</Badge>
                                  </Show>
                                </span>
                              )}
                            </Show>
                          </td>
                        </Show>
                        <td class="num">
                          <strong>{aiMetricValue(r()).toFixed(2)}</strong>
                        </td>
                        <td class="num">
                          <Show
                            when={classifyConfidence(r()) !== 'confident'}
                            fallback={r().ai.avgN}
                          >
                            <LowConfMark
                              title={
                                classifyConfidence(r()) === 'estimated'
                                  ? 'Low confidence (predicted, 0 games tested)'
                                  : `Low confidence (${r().ai.avgN} games tested)`
                              }
                            />{' '}
                            {r().ai.avgN}
                          </Show>
                        </td>
                        <td class="num">
                          <strong>{bggRatingValue(r()).toFixed(3)}</strong>
                        </td>
                        <td class="num">{r().ai.lossPct.toFixed(1)}%</td>
                        <td class="num">{r().audience.teachMin.toFixed(1)}m</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </DataTable>
            </TableScroll>
          </Plate>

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

          <Plate>
            <PlateHeader
              number="#03"
              title="Single-Rule Swaps"
              controls={
                <For each={DELTA_OPTIONS}>
                  {(opt) => (
                    <Button
                      active={deltaMetric() === opt.key}
                      onClick={() =>
                        setSearchParams(
                          { delta: opt.key === 'eb5' ? undefined : opt.key },
                          { replace: true, scroll: false },
                        )
                      }
                    >
                      {opt.label}
                    </Button>
                  )}
                </For>
              }
            />
            <DialLadder
              rows={ladder()}
              metric={deltaMetric()}
              pending={neighborhoodPending()}
              onSelect={selectKey}
            />
          </Plate>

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
            plateNumber="#04"
          />
        </PageShell>
      )}
    </Show>
  );
}
