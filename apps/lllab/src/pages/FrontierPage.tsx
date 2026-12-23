import { useSearchParams } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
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
import { getFrontierQuery } from '~/lib/client/queries';
import { BayesianRunBanner } from '~/lib/components/BayesianRunBanner';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { RulesCalibrationStudies } from '~/lib/components/RulesCalibrationStudies';
import { ShrinkageDumbbell } from '~/lib/components/ShrinkageDumbbell';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  classifyConfidence,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  type AiMetricMode,
  type AudienceLensKey,
} from '~/lib/domain/landscape';
import { BOARD_OPTIONS, formatAxisValue, isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  monotonicDirectionLabel,
  stripTrailingTargetsFromLabel,
} from '~/lib/domain/targetOverrides';
import { paths } from '../router';
import styles from './FrontierPage.module.css';

const STORAGE_KEY = 'lllab-frontier-state-v1';

const BoardFilterSchema = v.picklist(['all', 'open', 'pm18', 'pm9', 'pm0']);
type BoardFilterValue = v.InferOutput<typeof BoardFilterSchema>;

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

const FrontierStorageSchema = v.object({
  boardFilter: v.optional(BoardFilterSchema),
  aiMode: v.optional(v.picklist(['eb246', 'eb5', 'raw'])),
  audienceLens: v.optional(AudienceLensSchema),
  selectedKey: v.optional(v.string()),
});

export default function FrontierPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.top);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getFrontierQuery(requestedEpoch()));

  // URL searchParams are the single source of truth so browser Back/Forward works natively.
  const boardFilter = createMemo<BoardFilterValue>(() => searchParams.board ?? 'open');
  const aiMode = createMemo<AiMetricMode>(() => searchParams.ai ?? 'eb246');
  const audienceLens = createMemo<AudienceLensKey>(() => searchParams.lens ?? 'cqrBgg');
  const urlSelectedKey = createMemo(() => searchParams.key ?? '');
  const [hydrated, setHydrated] = createSignal(false);

  function setBoardFilter(next: BoardFilterValue) {
    setSearchParams(
      { board: next === 'open' ? undefined : next },
      { replace: true, scroll: false },
    );
  }

  function setAiMode(next: AiMetricMode) {
    setSearchParams({ ai: next === 'eb246' ? undefined : next }, { replace: true, scroll: false });
  }

  function setAudienceLens(next: AudienceLensKey) {
    setSearchParams(
      { lens: next === 'cqrBgg' ? undefined : next },
      { replace: true, scroll: false },
    );
  }

  function setSelectedKey(next: string) {
    setSearchParams({ key: next || undefined }, { replace: false, scroll: false });
  }

  onSettled(() => {
    const d = data();
    const saved = readStorage(STORAGE_KEY, v.nullable(FrontierStorageSchema), null);
    if (saved) {
      const patch: {
        board?: BoardFilterValue;
        ai?: AiMetricMode;
        lens?: AudienceLensKey;
        key?: string;
      } = {};
      let hasPatch = false;
      if (!searchParams.board && saved.boardFilter && saved.boardFilter !== 'open') {
        patch.board = saved.boardFilter;
        hasPatch = true;
      }
      if (!searchParams.ai && saved.aiMode && saved.aiMode !== 'eb246') {
        patch.ai = saved.aiMode;
        hasPatch = true;
      }
      if (!searchParams.lens && saved.audienceLens && saved.audienceLens !== 'cqrBgg') {
        patch.lens = saved.audienceLens;
        hasPatch = true;
      }
      if (
        !searchParams.key &&
        saved.selectedKey &&
        d.ready &&
        d.records.some((r) => r.key === saved.selectedKey)
      ) {
        patch.key = saved.selectedKey;
        hasPatch = true;
      }
      if (hasPatch) {
        setSearchParams(patch, { replace: true, scroll: false });
      }
    }
    setHydrated(true);
  });

  createEffect(
    () => ({
      h: hydrated(),
      boardFilter: boardFilter(),
      aiMode: aiMode(),
      audienceLens: audienceLens(),
      selectedKey: urlSelectedKey(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
    },
  );

  const boardLabel = createMemo(() => {
    const bf = boardFilter();
    return bf === 'all' ? 'All Boards' : formatAxisValue('board', bf);
  });

  const initialKey = createMemo(() => {
    const d = data();
    if (!d.ready) return '';
    return d.frontier.at(-2)?.key ?? d.frontier[0]?.key ?? d.records[0]?.key ?? '';
  });

  const activeKey = createMemo(() => urlSelectedKey() || initialKey());

  const filter = createMemo(() => ({
    ...DEFAULT_ELIGIBILITY,
    boardFilter: boardFilter(),
  }));

  const activeFrontier = createMemo(() => {
    const d = data();
    if (!d.ready) return [];
    const bf = boardFilter();
    const pool = d.records.filter(
      (r) =>
        (bf === 'all' || r.axes.board === bf) &&
        r.coherent &&
        r.okAll &&
        !isZeroTensionHazard(r.axes.hazards),
    );
    return computeParetoFrontier(pool, audienceLens(), aiMode());
  });

  const hasDecoupledTargets = createMemo(() =>
    activeFrontier().some((r) => Boolean(r.bayes?.targetOpt)),
  );
  const frontierBoundHitCount = createMemo(
    () =>
      activeFrontier().filter((r) => Boolean(r.bayes?.targetOpt?.atBounds.some(Boolean))).length,
  );

  const selectedRecord = createMemo(() => {
    const d = data();
    if (!d.ready) return null;
    const key = activeKey();
    return d.records.find((r) => r.key === key) ?? d.frontier[0] ?? d.records[0] ?? null;
  });

  const baselineRecord = createMemo(() => {
    const d = data();
    if (!d.ready) return null;
    return (
      d.records.find((r) => r.tags.includes('W3') && r.axes.board === 'open') ??
      d.frontier[0] ??
      null
    );
  });

  const detailFor = useConfigDetails(
    () => {
      const d = data();
      return d.ready ? d.initialDetails : {};
    },
    () => [selectedRecord()?.key, baselineRecord()?.key],
    () => {
      const d = data();
      return d.ready ? d.epoch : requestedEpoch();
    },
    () => {
      const d = data();
      return d.ready ? d.meta.generatedAt : null;
    },
  );

  const gpuQueue = usePriorityGpuQueue(() => {
    const d = data();
    return { ready: d.ready, genAt: d.ready ? d.meta.generatedAt : null };
  });

  function handleSelectEpoch(nextEpoch: DatasetEpoch) {
    setSearchParams({ epoch: nextEpoch, key: undefined }, { replace: false, scroll: false });
  }

  return (
    <Show
      when={(() => {
        const cur = data();
        return cur.ready ? cur : false;
      })()}
      fallback={
        <section class={`plate ${styles.emptyPlate}`}>
          <span class="eyebrow">Awaiting live data</span>
          <h1>
            No ruleset test data found in <code>lllab-data/</code>
          </h1>
          <p class="prose-muted">
            Waiting for the latest ruleset sweep from Labyrinth Life Rules. Check{' '}
            <a href={paths.reports()} class={styles.inlineLink}>
              Reports
            </a>{' '}
            for available files.
          </p>
        </section>
      }
    >
      {(d) => {
        return (
          <div class={styles.deck}>
            <header class={styles.editorialLead}>
              <div class={styles.leadMain}>
                <h1 class={styles.leadTitle}>
                  {formatAxisValue('hazards', d().meta.leadingHazard)} sweeps{' '}
                  {d().meta.leadingHazardTop15Count}/15 top player-rated rulesets and leads the best
                  trade-offs.
                </h1>
              </div>

              <div class={styles.leadLinks}>
                <a href={paths.rules.tuner({ epoch: d().epoch })} class="btn btn-active">
                  <span>Open Rule Tuner</span>
                  <ArrowRight size={13} strokeWidth={1.9} />
                </a>
              </div>
            </header>

            <BayesianRunBanner
              epoch={d().epoch}
              availableEpochs={d().availableEpochs}
              bayesianRun={d().bayesianRun}
              model={d().model}
              selectedKey={selectedRecord()?.key}
              onSelectEpoch={handleSelectEpoch}
              onSelectTopKey={(key) => {
                const topRec = d().records.find((r) => r.key === key);
                const patch: { key: string; board?: BoardFilterValue } = {
                  key,
                };
                if (topRec && boardFilter() !== 'all' && boardFilter() !== topRec.axes.board) {
                  patch.board = 'all';
                }
                setSearchParams(patch, { replace: false, scroll: false });
              }}
            />

            <div class={styles.heroGrid}>
              <section class="plate">
                <PlateHeader
                  number="#01"
                  title={`Top ${activeFrontier().length} ruleset trade-offs (${boardLabel()})`}
                  caption={
                    d().bayesianRun
                      ? `${d().bayesianRun!.measuredConfigs.toLocaleString()} tested of ${d().meta.totalConfigs.toLocaleString()} active rulesets${d().meta.totalConfigs > d().records.length ? ` · plotting top ${d().records.length.toLocaleString()}` : ''} · ${d().meta.minAvgN}–${d().meta.maxAvgN} games each`
                      : `${d().meta.passingCount.toLocaleString()} passing of ${d().meta.totalConfigs.toLocaleString()} tested rulesets · ${d().meta.minAvgN}–${d().meta.maxAvgN} games each`
                  }
                  controls={
                    <>
                      <select
                        id="frontier-board-filter"
                        name="boardFilter"
                        class={styles.sel}
                        aria-label="Filter by board"
                        value={boardFilter()}
                        onChange={(e) => {
                          const parsed = v.safeParse(BoardFilterSchema, e.currentTarget.value);
                          if (parsed.success) setBoardFilter(parsed.output);
                        }}
                      >
                        <For each={BOARD_OPTIONS}>
                          {(b) => <option value={b.value}>{b.label}</option>}
                        </For>
                        <option value="all">All boards</option>
                      </select>
                      <select
                        id="frontier-audience-lens"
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
                          {(lens) => <option value={lens.key}>{lens.label}</option>}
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
                          title="Unadjusted average AI score (can be noisy on low game counts)"
                        >
                          Raw
                        </button>
                      </div>
                    </>
                  }
                />

                <ParetoScatter
                  records={d().records}
                  frontier={activeFrontier()}
                  selectedKey={selectedRecord()?.key ?? ''}
                  baselineKey={baselineRecord()?.key ?? null}
                  filter={filter()}
                  aiMode={aiMode()}
                  audienceLens={audienceLens()}
                  height="460px"
                  onSelect={setSelectedKey}
                />

                <div class={styles.marginNotes}>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Hazard Stakes</span>
                    <p>
                      Wall rules with no real setback (<span class="mono">0/0/0</span> or{' '}
                      <span class="mono">0/0/−1</span>) flatten board tension and are always
                      excluded from passing rulesets and top trade-offs.
                    </p>
                  </div>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Exploit Checks</span>
                    <p>
                      Player ratings automatically penalize rulesets where players repeatedly dodge
                      into dead ends or farm live void loops.
                    </p>
                  </div>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Sample Size</span>
                    <p>
                      Early scout runs (<span class="mono">24–36 games</span>) can spike from luck,
                      while finalists run <span class="mono">180 games</span>. Compare adjusted
                      scores (<span class="mono">2·4·6P</span> / <span class="mono">2–6P</span>)
                      before locking a rule.
                    </p>
                  </div>
                  <Show when={hasDecoupledTargets()}>
                    <div class={styles.noteItem}>
                      <span class="eyebrow">Per-Count Point Targets</span>
                      <p>
                        Every ruleset independently optimizes its <span class="mono">2P–6P</span>{' '}
                        point targets.
                        <Show when={frontierBoundHitCount() > 0}>
                          {' '}
                          <strong>{frontierBoundHitCount()}</strong> top trade-off
                          {frontierBoundHitCount() === 1 ? '' : 's'} hit a search range bound —{' '}
                          <a href={paths.rules.sweep()} class={styles.inlineLink}>
                            widen range in Sweep Designer
                          </a>
                          .
                        </Show>
                      </p>
                    </div>
                  </Show>
                  <Show when={d().cqrCalibrationSummary}>
                    {(cal) => (
                      <div class={styles.noteItem}>
                        <span class="eyebrow">
                          CQR Confidence ({cal().corpusSize.toLocaleString()} BGG Games)
                        </span>
                        <p>
                          De-confounded standalone forecast (
                          <span class="mono">R²={cal().cvRSquared.toFixed(2)}</span>,{' '}
                          <span class="mono">
                            {cal().oofCoverage80Pct.toFixed(0)}%/{cal().oofCoverage90Pct.toFixed(0)}
                            %
                          </span>{' '}
                          out-of-fold CQR coverage +{' '}
                          <span class="mono">{cal().reviewsCount.toLocaleString()}</span> demeaned
                          reviews
                          {(() => {
                            const rho =
                              d().rulesCalibration.rankStability?.meanWorldToNominalSpearmanRho;
                            return typeof rho === 'number' ? (
                              <>
                                ; rank invariance <span class="mono">ρ={rho.toFixed(2)}</span>
                              </>
                            ) : null;
                          })()}
                          ).
                        </p>
                      </div>
                    )}
                  </Show>
                </div>
              </section>

              <Show when={selectedRecord()}>
                {(rec) => (
                  <>
                    <ConfigDossier
                      record={rec()}
                      baseline={baselineRecord()}
                      detail={detailFor(rec().key)}
                      baselineDetail={detailFor(baselineRecord()?.key)}
                      exploreHref={paths.rules.tuner({ key: rec().key, epoch: d().epoch })}
                      wide
                    />
                    <TargetCurvesPanel
                      record={rec()}
                      detail={detailFor(rec().key)}
                      pendingPriorityKeys={gpuQueue.pendingPriorityKeys()}
                      requestingCellKeys={gpuQueue.requestingCellKeys()}
                      gpuQueueError={gpuQueue.queueError()}
                      onRequestGpuTest={(p, t) => void gpuQueue.requestGpuTest(rec().axes, p, t)}
                      onRequestAllGpuTests={(cells) =>
                        void gpuQueue.requestGpuTestsBatch(rec().axes, cells)
                      }
                      plateNumber="#02"
                    />
                  </>
                )}
              </Show>
            </div>

            <section class="plate">
              <PlateHeader
                number={
                  selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length
                    ? '#03'
                    : '#02'
                }
                title={`The ${activeFrontier().length} top trade-off rulesets (${boardLabel()})`}
                caption="Best balance of AI playability and player appeal · click any row to inspect details"
              />
              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>#</th>
                      <th>Ruleset</th>
                      <Show when={hasDecoupledTargets()}>
                        <th
                          class="num"
                          title="Independently optimized 2P–6P point targets for each ruleset"
                        >
                          Targets (2P–6P)
                        </th>
                      </Show>
                      <th
                        class="num"
                        title={
                          aiMode() === 'eb5'
                            ? 'Adjusted AI balance across all five player counts (2P–6P)'
                            : aiMode() === 'raw'
                              ? 'Unadjusted average AI score'
                              : 'Adjusted AI balance across 2, 4, and 6 players'
                        }
                      >
                        {aiMode() === 'eb5'
                          ? 'AI (2–6P)'
                          : aiMode() === 'raw'
                            ? 'AI (Raw)'
                            : 'AI (2·4·6P)'}
                      </th>
                      <th class="num">Games</th>
                      <th
                        class="num"
                        title="Recalibrated coalition BGG score across player cohorts"
                      >
                        BGG
                      </th>
                      <th
                        class="num"
                        title="CQR v3 standalone BGG forecast (sign-constrained Ridge + monotone residual GBDT + per-tail CQR)"
                      >
                        Recal. BGG
                      </th>
                      <th class="num" title="Probability of clearing BGG ≥ 7.50 breakout threshold">
                        P(≥7.5)
                      </th>
                      <th class="num" title="Percentage of turns with a setback">
                        Setbacks
                      </th>
                      <th class="num">Teach</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={activeFrontier()} keyed={(r) => r.key}>
                      {(r, i) => {
                        const rowHref = () =>
                          paths.rules.top({
                            key: r().key,
                            epoch: searchParams.epoch,
                            board: searchParams.board,
                            lens: searchParams.lens,
                            ai: searchParams.ai,
                          });
                        return (
                          <tr
                            class={cx(r().key === selectedRecord()?.key && 'is-selected')}
                            onClick={(ev) => {
                              if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                              if (ev.target instanceof Element && ev.target.closest('a, button')) {
                                return;
                              }
                              setSelectedKey(r().key);
                            }}
                          >
                            <td class="mono">{i() + 1}</td>
                            <td>
                              <a
                                href={rowHref()}
                                class={styles.rowLink}
                                onClick={(ev) => {
                                  if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                                  ev.preventDefault();
                                  setSelectedKey(r().key);
                                }}
                              >
                                {hasDecoupledTargets()
                                  ? stripTrailingTargetsFromLabel(r().label)
                                  : r().label}
                              </a>
                            </td>
                            <Show when={hasDecoupledTargets()}>
                              <td class="num mono">
                                <Show when={r().bayes?.targetOpt} fallback="—">
                                  {(opt) => (
                                    <span
                                      title={`Optimal: ${formatTargetVector(opt().optimal)} · Monotonic (${monotonicDirectionLabel(opt().monotonic)}): ${formatTargetVector(opt().monotonic)} · Range ${opt().range[0]}–${opt().range[1]}`}
                                    >
                                      {formatTargetVector(opt().optimal)}
                                      <Show when={opt().atBounds.some(Boolean)}>
                                        {' '}
                                        <span class="mark-tag mark-tag-caution">bound</span>
                                      </Show>
                                    </span>
                                  )}
                                </Show>
                              </td>
                            </Show>
                            <td class="num">
                              <strong>{aiMetricValue(r(), aiMode()).toFixed(2)}</strong>
                            </td>
                            <td class="num">
                              <Show
                                when={classifyConfidence(r()) !== 'confident'}
                                fallback={r().ai.avgN}
                              >
                                <span
                                  class="low-conf-mark"
                                  title={
                                    classifyConfidence(r()) === 'estimated'
                                      ? 'Low confidence (predicted, 0 games tested)'
                                      : `Low confidence (${r().ai.avgN} games tested)`
                                  }
                                  aria-label="Low confidence"
                                >
                                  ◌
                                </span>{' '}
                                {r().ai.avgN}
                              </Show>
                            </td>
                            <td class="num">{r().audience.coalition.toFixed(3)}</td>
                            <td class="num">
                              <strong>
                                {r().audience.cqrBgg !== undefined
                                  ? r().audience.cqrBgg!.toFixed(3)
                                  : '—'}
                              </strong>
                            </td>
                            <td class="num">
                              {r().audience.probBgg750 !== undefined
                                ? `${(r().audience.probBgg750! * 100).toFixed(0)}%`
                                : '—'}
                            </td>
                            <td class="num">{r().ai.lossPct.toFixed(1)}%</td>
                            <td class="num">{r().audience.teachMin.toFixed(1)}m</td>
                          </tr>
                        );
                      }}
                    </For>
                  </tbody>
                </table>
              </div>
            </section>

            <section class="plate">
              <PlateHeader
                number={
                  selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length
                    ? '#04'
                    : '#03'
                }
                title="Sample-size adjustment separates sturdy 180-game winners from lucky spikes"
                caption="Top local peaks (beating every tested single-rule swap on adjusted AI score)"
              />
              <ShrinkageDumbbell
                peaks={d().peaks}
                selectedKey={selectedRecord()?.key ?? ''}
                onSelect={setSelectedKey}
              />
            </section>

            <RulesCalibrationStudies
              plateStartNumber={
                selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length ? 5 : 4
              }
              modelName={d().model}
              cqrSummary={d().cqrCalibrationSummary}
              studies={d().rulesCalibration}
            />
          </div>
        );
      }}
    </Show>
  );
}
