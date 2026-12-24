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
import {
  AudienceLensSchema,
  BoardFilterSchema,
  readRulesViewPrefs,
  writeRulesViewPrefs,
  type BoardFilterValue,
} from '~/lib/client/rulesViewPrefs';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { RulesCalibrationStudies } from '~/lib/components/RulesCalibrationStudies';
import { ShrinkageDumbbell } from '~/lib/components/ShrinkageDumbbell';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import {
  aiMetricValue,
  AUDIENCE_LENSES,
  classifyConfidence,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  type AudienceLensKey,
} from '~/lib/domain/landscape';
import { BOARD_OPTIONS, isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  monotonicDirectionLabel,
  stripTrailingTargetsFromLabel,
} from '~/lib/domain/targetOverrides';
import {
  Badge,
  DataTable,
  EmptyState,
  LinkButton,
  LowConfMark,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
  Select,
  TableScroll,
} from '~/ui';
import { paths } from '../router';
import styles from './FrontierPage.module.css';

const STORAGE_KEY = 'lllab-frontier-state-v1';

const FrontierStorageSchema = v.object({
  selectedKey: v.optional(v.string()),
});

export default function FrontierPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.top);
  const requestedEpoch = createMemo<DatasetEpoch | null>(() => searchParams.epoch ?? null);
  const data = createDeferred(() => getFrontierQuery(requestedEpoch()));

  // URL searchParams are the single source of truth so browser Back/Forward works natively.
  const boardFilter = createMemo<BoardFilterValue>(() => searchParams.board ?? 'all');
  const audienceLens = createMemo<AudienceLensKey>(() => searchParams.lens ?? 'cqrBgg');
  const urlSelectedKey = createMemo(() => searchParams.key ?? '');
  const [hydrated, setHydrated] = createSignal(false);

  function setBoardFilter(next: BoardFilterValue) {
    setSearchParams({ board: next === 'all' ? undefined : next }, { replace: true, scroll: false });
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
    const sharedPrefs = readRulesViewPrefs();
    const saved = readStorage(STORAGE_KEY, v.nullable(FrontierStorageSchema), null);
    const patch: {
      board?: BoardFilterValue;
      lens?: AudienceLensKey;
      key?: string;
    } = {};
    let hasPatch = false;
    if (!searchParams.board && sharedPrefs.boardFilter !== 'all') {
      patch.board = sharedPrefs.boardFilter;
      hasPatch = true;
    }
    if (!searchParams.lens && sharedPrefs.audienceLens !== 'cqrBgg') {
      patch.lens = sharedPrefs.audienceLens;
      hasPatch = true;
    }
    if (
      !searchParams.key &&
      saved?.selectedKey &&
      d.ready &&
      d.records.some((r) => r.key === saved.selectedKey)
    ) {
      patch.key = saved.selectedKey;
      hasPatch = true;
    }
    if (hasPatch) {
      setSearchParams(patch, { replace: true, scroll: false });
    }
    setHydrated(true);
  });

  createEffect(
    () => ({
      h: hydrated(),
      boardFilter: boardFilter(),
      audienceLens: audienceLens(),
      selectedKey: urlSelectedKey(),
    }),
    ({ h, boardFilter: bf, audienceLens: lens, selectedKey }) => {
      if (!h) return;
      writeRulesViewPrefs({ boardFilter: bf, audienceLens: lens });
      writeStorage(STORAGE_KEY, { selectedKey });
    },
  );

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
    return computeParetoFrontier(pool, audienceLens());
  });

  const hasDecoupledTargets = createMemo(() =>
    activeFrontier().some((r) => Boolean(r.bayes?.targetOpt)),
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

  return (
    <Show
      when={(() => {
        const cur = data();
        return cur.ready ? cur : false;
      })()}
      fallback={
        <EmptyState
          eyebrow="Awaiting live data"
          title={
            <>
              No ruleset test data found in <code>lllab-data/</code>
            </>
          }
          description={
            <>
              Waiting for the latest ruleset sweep from Labyrinth Life Rules. Check{' '}
              <a href={paths.reports()} class={styles.inlineLink}>
                Reports
              </a>{' '}
              for available files.
            </>
          }
        />
      }
    >
      {(d) => {
        return (
          <PageShell>
            <PageHeader
              title="Top Rulesets"
              actions={
                <LinkButton href={paths.rules.tuner({ epoch: d().epoch })} variant="primary">
                  <span>Open Rule Tuner</span>
                  <ArrowRight size={13} strokeWidth={1.9} />
                </LinkButton>
              }
            />

            <div class={styles.heroGrid}>
              <Plate>
                <PlateHeader
                  number="#01"
                  title="AI Balance vs. Player Appeal"
                  controls={
                    <>
                      <Select
                        id="frontier-board-filter"
                        name="boardFilter"
                        aria-label="Filter by board"
                        value={boardFilter()}
                        onChange={(e) => {
                          const parsed = v.safeParse(BoardFilterSchema, e.currentTarget.value);
                          if (parsed.success) setBoardFilter(parsed.output);
                        }}
                      >
                        <option value="all">All boards</option>
                        <For each={BOARD_OPTIONS}>
                          {(b) => <option value={b.value}>{b.label}</option>}
                        </For>
                      </Select>
                      <Select
                        id="frontier-audience-lens"
                        name="audienceLens"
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
                      </Select>
                    </>
                  }
                />

                <ParetoScatter
                  records={d().records}
                  frontier={activeFrontier()}
                  selectedKey={selectedRecord()?.key ?? ''}
                  baselineKey={baselineRecord()?.key ?? null}
                  filter={filter()}
                  audienceLens={audienceLens()}
                  height="460px"
                  onSelect={setSelectedKey}
                />
              </Plate>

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

            <Plate>
              <PlateHeader
                number={
                  selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length
                    ? '#03'
                    : '#02'
                }
                title="Top Trade-Off Rulesets"
              />
              <TableScroll>
                <DataTable interactive>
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
                        title="Sample-size-adjusted AI balance across all five player counts (2P–6P)"
                      >
                        AI (2–6P)
                      </th>
                      <th class="num">Games</th>
                      <th
                        class="num"
                        title="Standalone BGG forecast (calibrated CQR sign-constrained Ridge + monotone residual GBDT)"
                      >
                        BGG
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
                              <strong>
                                {(r().audience.cqrBgg ?? r().audience.coalition).toFixed(3)}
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
                </DataTable>
              </TableScroll>
            </Plate>

            <Plate>
              <PlateHeader
                number={
                  selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length
                    ? '#04'
                    : '#03'
                }
                title="Local Peaks (Raw vs. Adjusted AI)"
              />
              <ShrinkageDumbbell
                peaks={d().peaks}
                selectedKey={selectedRecord()?.key ?? ''}
                onSelect={setSelectedKey}
              />
            </Plate>

            <RulesCalibrationStudies
              plateStartNumber={
                selectedRecord() && detailFor(selectedRecord()!.key)?.targetCurves?.length ? 5 : 4
              }
              modelName={d().model}
              cqrSummary={d().cqrCalibrationSummary}
              studies={d().rulesCalibration}
            />
          </PageShell>
        );
      }}
    </Show>
  );
}
