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
import { LedgerTable } from '~/lib/components/LedgerTable';
import { NeighborhoodTable } from '~/lib/components/NeighborhoodTable';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { RulesetSentence } from '~/lib/components/RulesetSentence';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  buildDialLadder,
  buildLandscapeIndex,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  findEbPeaks,
  getOneEditNeighbors,
  jointScoreForMode,
  type AiMetricMode,
  type AudienceLensKey,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '~/lib/domain/landscape';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import { paths } from '~/router';
import styles from './TunerPage.module.css';

const STORAGE_KEY = 'lllab-tuner-state-v1';

const AudienceLensSchema = v.picklist([
  'coalition',
  'coreBgg',
  'strategy24p',
  'social46p',
  'buyerBgg',
  'negChurn',
]);

const BoardSearchSchema = v.picklist(['open', 'pm18', 'pm9', 'pm0']);
const TurnSearchSchema = v.picklist(['choice', 'play-move-power', 'move-first']);

const TunerStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
  baselineKey: v.optional(v.nullable(v.string())),
  history: v.optional(v.array(v.string())),
  deltaMetric: v.optional(
    v.picklist(['eb246', 'eb5', 'raw', 'coalition', 'lossPct', 'teachMin', 'jointScore']),
  ),
  audienceLens: v.optional(AudienceLensSchema),
  aiMode: v.optional(v.picklist(['eb246', 'eb5', 'raw'])),
  filter: v.optional(
    v.object({
      requireCoherent: v.optional(v.boolean()),
      requireGatePass: v.optional(v.boolean()),
      excludeZeroTension: v.optional(v.boolean()),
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
  { key: 'lossPct', label: 'Δ Setbacks' },
  { key: 'teachMin', label: 'Δ Teach' },
  { key: 'raw', label: 'Δ Raw' },
];

export default function TunerPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.tuner);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getTunerQuery(requestedEpoch()));

  const initialKey = createMemo(() => {
    const k = searchParams.key;
    return typeof k === 'string' && k.length > 0 ? k : null;
  });

  const index = createMemo(() => buildLandscapeIndex(data().records));
  const peaks = createMemo(() => findEbPeaks(data().records, index(), 14));

  const defaultKey = createMemo(() => {
    const ik = initialKey();
    const idx = index();
    if (ik && idx.byKey.has(ik)) return ik;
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
    return w3?.key ?? peaks()[0]?.record.key ?? records[0]?.key ?? '';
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

  onSettled(() => {
    const idx = index();
    const saved = readStorage(STORAGE_KEY, v.nullable(TunerStorageSchema), null);
    if (saved) {
      if (!initialKey() && saved.selectedKey && idx.byKey.has(saved.selectedKey)) {
        setSelectedKey(saved.selectedKey);
      }
      if (saved.baselineKey && idx.byKey.has(saved.baselineKey)) {
        setBaselineKey(saved.baselineKey);
      }
      if (saved.history) {
        setHistory(saved.history.filter((k) => idx.byKey.has(k)));
      }
      if (saved.deltaMetric) setDeltaMetric(saved.deltaMetric);
      if (saved.audienceLens) setAudienceLens(saved.audienceLens);
      if (saved.aiMode) setAiMode(saved.aiMode);
      if (saved.filter) setFilter({ ...DEFAULT_ELIGIBILITY, ...saved.filter });
    }
    if (searchParams.key && idx.byKey.has(searchParams.key)) {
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
    if (searchParams.base && idx.byKey.has(searchParams.base)) {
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

  const detailFor = useConfigDetails(
    () => data().initialDetails,
    () => [selectedRecord()?.key, baselineRecord()?.key],
    () => data().epoch,
  );

  function handleSelectEpoch(nextEpoch: DatasetEpoch) {
    setSelectedKey('');
    setBaselineKey(null);
    setHistory([]);
    setSearchParams(
      { epoch: nextEpoch, key: undefined, base: undefined },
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
    }),
    ({ h, ...state }) => {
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
      const cur = untrack(() => ({
        key: searchParams.key,
        base: searchParams.base,
        lens: searchParams.lens,
        ai: searchParams.ai,
        delta: searchParams.delta,
        board: searchParams.board,
        turn: searchParams.turn,
        minN: searchParams.minN,
      }));
      if (
        cur.key !== nextKey ||
        cur.base !== nextBase ||
        cur.lens !== nextLens ||
        cur.ai !== nextAi ||
        cur.delta !== nextDelta ||
        cur.board !== nextBoard ||
        cur.turn !== nextTurn ||
        cur.minN !== nextMinN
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
    if (!next || next === cur || !index().byKey.has(next)) return;
    setHistory((prev) => [...prev.slice(-30), cur]);
    setSelectedKey(next);
  }

  function stepBack() {
    const h = history();
    if (h.length === 0) return;
    const prev = h.at(-1)!;
    setHistory(h.slice(0, -1));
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
    const top = peaks()[0]?.record;
    if (top) selectKey(top.key);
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
              <button
                type="button"
                class={cx('btn', filter().excludeZeroTension && 'btn-active')}
                onClick={() =>
                  setFilter((f) => ({ ...f, excludeZeroTension: !f.excludeZeroTension }))
                }
                title="Hide rulesets where walls/hazards carry no meaningful penalty"
              >
                Require stakes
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
            ladder={ladder()}
            index={index()}
            metric={deltaMetric()}
            epoch={data().epoch}
            canGoBack={history().length > 0}
            onSelect={selectKey}
            onBack={stepBack}
            onTogglePin={togglePin}
            onJumpGlobalBest={jumpGlobalBest}
            onJumpPareto={jumpBestPareto}
            onJumpTopPeak={jumpTopPeak}
          />

          <div class={styles.upperSplit}>
            <section class="plate">
              <PlateHeader
                number="#01"
                title="Every dot is a tested single-rule swap — click to step there"
                caption="Center line = current ruleset · solid dots = confident · muted hollow dots = low confidence / predicted · ringed = best swap"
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
              record={rec()}
              baseline={baselineRecord()}
              detail={detailFor(rec().key)}
              baselineDetail={detailFor(baselineRecord()?.key)}
              onPin={togglePin}
            />
          </div>

          <div class={styles.midSplit}>
            <section class="plate">
              <PlateHeader
                number="#02"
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
                height="360px"
                onSelect={selectKey}
              />
            </section>

            <section class="plate">
              <PlateHeader
                number="#03"
                title={`${neighbors().length} tested single-rule swaps`}
                caption="Click any row to step · press Backspace to go back"
              />
              <NeighborhoodTable edges={neighbors()} onSelect={selectKey} />
            </section>
          </div>

          <section class="plate">
            <PlateHeader
              number="#04"
              title={`Search and sort all ${eligibleRecords().length.toLocaleString()} passing rulesets`}
              caption={`Sorted by ${aiMode() === 'eb5' ? 'AI (2–6P)' : 'AI (2·4·6P)'} · unadjusted score shown beside games tested`}
            />
            <LedgerTable
              records={eligibleRecords()}
              selectedKey={rec().key}
              baselineKey={baselineRecord()?.key ?? null}
              aiMode={aiMode()}
              onSelect={selectKey}
            />
          </section>
        </div>
      )}
    </Show>
  );
}
