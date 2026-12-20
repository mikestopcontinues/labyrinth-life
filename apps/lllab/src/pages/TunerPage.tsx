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
import { cx } from '$lib/client/cx';
import { readStorage, writeStorage } from '$lib/client/persisted';
import { getTunerQuery } from '$lib/client/queries';
import { ConfigDossier } from '$lib/components/ConfigDossier';
import { DialLadder } from '$lib/components/DialLadder';
import { LedgerTable } from '$lib/components/LedgerTable';
import { NeighborhoodTable } from '$lib/components/NeighborhoodTable';
import { ParetoScatter } from '$lib/components/ParetoScatter';
import { PlateHeader } from '$lib/components/PlateHeader';
import { RulesetSentence } from '$lib/components/RulesetSentence';
import {
  AUDIENCE_LENSES,
  buildDialLadder,
  buildLandscapeIndex,
  classifyEligibility,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  findEbPeaks,
  getOneEditNeighbors,
  type AudienceLensKey,
  type DeltaMetricKey,
  type EligibilityFilter,
} from '$lib/domain/landscape';
import styles from './TunerPage.module.css';

const STORAGE_KEY = 'lllab-tuner-state-v1';

const DELTA_OPTIONS: readonly { key: DeltaMetricKey; label: string }[] = [
  { key: 'eb246', label: 'ΔEB246' },
  { key: 'coalition', label: 'ΔBGG' },
  { key: 'lossPct', label: 'ΔLoss%' },
  { key: 'teachMin', label: 'ΔTeach' },
  { key: 'raw', label: 'ΔRaw' },
];

export default function TunerPage() {
  const data = createDeferred(() => getTunerQuery());
  const [searchParams] = useSearchParams();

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

  const [selectedKey, setSelectedKey] = createSignal('');
  const [baselineKey, setBaselineKey] = createSignal<string | null>(null);
  const [history, setHistory] = createSignal<string[]>([]);
  const [deltaMetric, setDeltaMetric] = createSignal<DeltaMetricKey>('eb246');
  const [audienceLens, setAudienceLens] = createSignal<AudienceLensKey>('coalition');
  const [useRawAi, setUseRawAi] = createSignal(false);
  const [filter, setFilter] = createSignal<EligibilityFilter>({ ...DEFAULT_ELIGIBILITY });
  const [hydrated, setHydrated] = createSignal(false);

  onSettled(() => {
    const idx = index();
    const saved = readStorage<{
      selectedKey?: string;
      baselineKey?: string | null;
      history?: string[];
      deltaMetric?: DeltaMetricKey;
      audienceLens?: AudienceLensKey;
      useRawAi?: boolean;
      filter?: Partial<EligibilityFilter>;
    } | null>(STORAGE_KEY, null);
    if (saved) {
      if (!initialKey() && saved.selectedKey && idx.byKey.has(saved.selectedKey)) {
        setSelectedKey(saved.selectedKey);
      }
      if (saved.baselineKey && idx.byKey.has(saved.baselineKey)) {
        setBaselineKey(saved.baselineKey);
      }
      if (Array.isArray(saved.history)) {
        setHistory(saved.history.filter((k) => idx.byKey.has(k)));
      }
      if (saved.deltaMetric) setDeltaMetric(saved.deltaMetric);
      if (saved.audienceLens) setAudienceLens(saved.audienceLens);
      if (typeof saved.useRawAi === 'boolean') setUseRawAi(saved.useRawAi);
      if (saved.filter) setFilter({ ...DEFAULT_ELIGIBILITY, ...saved.filter });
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

  createEffect(
    () => ({
      h: hydrated(),
      selectedKey: activeKey(),
      baselineKey: baselineKey(),
      history: history(),
      deltaMetric: deltaMetric(),
      audienceLens: audienceLens(),
      useRawAi: useRawAi(),
      filter: filter(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
    },
  );

  const eligibleRecords = createMemo(() =>
    data().records.filter((r) => !classifyEligibility(r, filter()).excluded),
  );
  const frontier = createMemo(() => computeParetoFrontier(eligibleRecords(), audienceLens()));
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
    const best = [...eligibleRecords()].sort((a, b) => b.ai.eb246 - a.ai.eb246)[0];
    if (best) selectKey(best.key);
  }

  function jumpTopPeak() {
    const top = peaks()[0]?.record;
    if (top) selectKey(top.key);
  }

  function jumpBestPareto() {
    const best = [...frontier()].sort((a, b) => b.jointScore - a.jointScore)[0];
    if (best) selectKey(best.key);
  }

  createEffect(
    () => true,
    () => {
      if (typeof window === 'undefined') return;
      const onKeydown = (ev: KeyboardEvent) => {
        if (
          ev.key === 'Backspace' &&
          !(ev.target instanceof HTMLInputElement) &&
          !(ev.target instanceof HTMLTextAreaElement)
        ) {
          ev.preventDefault();
          stepBack();
        }
      };
      window.addEventListener('keydown', onKeydown);
      return () => window.removeEventListener('keydown', onKeydown);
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
              Start from a working ruleset, then inspect its observed 1-edit neighborhood
            </h1>

            <div class={styles.filterStrip} aria-label="Eligibility filters">
              <button
                type="button"
                class={cx('btn', filter().requireCoherent && 'btn-active')}
                onClick={() =>
                  setFilter((f) => ({ ...f, requireCoherent: !f.requireCoherent }))
                }
              >
                Coherent
              </button>
              <button
                type="button"
                class={cx('btn', filter().requireGatePass && 'btn-active')}
                onClick={() =>
                  setFilter((f) => ({ ...f, requireGatePass: !f.requireGatePass }))
                }
              >
                Gate pass
              </button>
              <button
                type="button"
                class={cx('btn', filter().excludeZeroTension && 'btn-active')}
                onClick={() =>
                  setFilter((f) => ({ ...f, excludeZeroTension: !f.excludeZeroTension }))
                }
              >
                Tension floor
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
                <option value="pm18">PM18</option>
                <option value="pm9">PM9</option>
                <option value="pm0">PM0</option>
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
                aria-label="Minimum sample precision N"
                value={String(filter().minAvgN)}
                onChange={(e) => {
                  const val = Number(e.currentTarget.value);
                  setFilter((f) => ({ ...f, minAvgN: val }));
                }}
              >
                <option value="0">Any N</option>
                <option value="24">N ≥ 24</option>
                <option value="36">N ≥ 36</option>
                <option value="84">N ≥ 84</option>
                <option value="180">N ≥ 180</option>
              </select>
              <span class={`mono ${styles.eligCount}`}>
                {eligibleRecords().length.toLocaleString()} shown ·{' '}
                {(data().records.length - eligibleRecords().length).toLocaleString()} ghosted
              </span>
            </div>
          </header>

          <RulesetSentence
            record={rec()}
            baseline={baselineRecord()}
            ladder={ladder()}
            index={index()}
            metric={deltaMetric()}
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
                title="Every dot is a real observed single-axis edit — click to step"
                caption="Zero line = current config · dot opacity tracks N · ringed dot = best passing edit"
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
              onPin={togglePin}
            />
          </div>

          <div class={styles.midSplit}>
            <section class="plate">
              <PlateHeader
                number="#02"
                title="AI × BGG Audience space with live eligibility ghosts"
                caption={`${eligibleRecords().length.toLocaleString()} eligible · ${frontier().length} non-dominated under active filters`}
                controls={
                  <>
                    <select
                      id="tuner-audience-lens"
                      name="audienceLens"
                      class={styles.sel}
                      aria-label="Audience Y-axis lens"
                      value={audienceLens()}
                      onChange={(e) => setAudienceLens(e.currentTarget.value as AudienceLensKey)}
                    >
                      <For each={AUDIENCE_LENSES}>
                        {(lens) => <option value={lens.key}>{lens.shortLabel}</option>}
                      </For>
                    </select>
                    <button
                      type="button"
                      class={cx('btn', useRawAi() && 'btn-active')}
                      onClick={() => setUseRawAi(!useRawAi())}
                    >
                      {useRawAi() ? 'Raw AI' : 'EB246'}
                    </button>
                  </>
                }
              />
              <ParetoScatter
                records={data().records}
                frontier={frontier()}
                selectedKey={rec().key}
                baselineKey={baselineRecord()?.key ?? null}
                filter={filter()}
                useRawAi={useRawAi()}
                audienceLens={audienceLens()}
                height="360px"
                onSelect={selectKey}
              />
            </section>

            <section class="plate">
              <PlateHeader
                number="#03"
                title={`${neighbors().length} observed single-axis alternatives`}
                caption="Click any row to step · press Backspace to return"
              />
              <NeighborhoodTable edges={neighbors()} onSelect={selectKey} />
            </section>
          </div>

          <section class="plate">
            <PlateHeader
              number="#04"
              title={`Search and sort all ${eligibleRecords().length.toLocaleString()} eligible rulesets`}
              caption="Default order: EB246 descending · raw scores shown beside N"
            />
            <LedgerTable
              records={eligibleRecords()}
              selectedKey={rec().key}
              baselineKey={baselineRecord()?.key ?? null}
              onSelect={selectKey}
            />
          </section>
        </div>
      )}
    </Show>
  );
}
