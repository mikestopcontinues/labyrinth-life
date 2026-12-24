import type { EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { getLoopsQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { paths } from '../router';
import {
  Badge,
  DataTable,
  EmptyState,
  LinkButton,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
  TableScroll,
} from '~/ui';
import styles from './LoopsPage.module.css';

export default function LoopsPage() {
  const data = createDeferred(() => getLoopsQuery());

  const sortedLoops = createMemo(() => {
    const loops = data().loops;
    return loops ? loops.loops.toSorted((a, b) => b.loop - a.loop) : [];
  });

  const activeConvergenceLoop = createMemo(
    () =>
      sortedLoops().find((l) => l.convergenceHistory && l.convergenceHistory.length >= 2) ?? null,
  );

  const convergenceOption = createMemo<EChartsCoreOption | null>(() => {
    const loop = activeConvergenceLoop();
    const history = loop?.convergenceHistory;
    if (!history || history.length < 2) return null;
    const xLabels = history.map((pt) => `#${pt.iteration}`);
    return {
      animation: false,
      grid: { left: 54, right: 54, top: 20, bottom: 32 },
      tooltip: {
        trigger: 'axis',
        backgroundColor: '#ffffff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
      },
      xAxis: {
        type: 'category',
        data: xLabels,
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
      },
      yAxis: [
        {
          type: 'value',
          name: 'Coverage',
          splitLine: { lineStyle: { color: '#ecefed' } },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#1b5e7a' },
        },
        {
          type: 'value',
          name: 'Best Combined',
          scale: true,
          splitLine: { show: false },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#8a4f1f' },
        },
      ],
      series: [
        {
          name: 'Frontier Coverage',
          type: 'line',
          yAxisIndex: 0,
          data: history.map((pt) => Number(pt.paretoHypervolume.toFixed(2))),
          symbolSize: 5,
          lineStyle: { color: '#1b5e7a', width: 2 },
          itemStyle: { color: '#1b5e7a' },
        },
        {
          name: 'Best Combined Score',
          type: 'line',
          yAxisIndex: 1,
          data: history.map((pt) => Number(pt.topJoint5.toFixed(2))),
          symbolSize: 5,
          lineStyle: { color: '#8a4f1f', width: 2 },
          itemStyle: { color: '#8a4f1f' },
        },
      ],
    };
  });

  return (
    <PageShell>
      <PageHeader title="Research Progress" />

      <Show when={activeConvergenceLoop() && convergenceOption()}>
        <Plate>
          <PlateHeader
            number="#01"
            title={`Loop ${activeConvergenceLoop()!.loop} Search Convergence — Coverage & Best Combined Score`}
            caption={`${activeConvergenceLoop()!.convergenceHistory!.length} rounds · adaptive simulation search`}
          />
          <div class={styles.chartPad}>
            <EChart
              option={convergenceOption()!}
              height="260px"
              ariaLabel="Search convergence chart showing frontier coverage and best combined score over rounds"
            />
          </div>
        </Plate>
      </Show>

      <Show
        when={data().loops && sortedLoops().length > 0}
        fallback={
          <EmptyState
            eyebrow="Waiting for Loop 0"
            title="No research loops recorded yet"
            description={
              <>
                No <code>loops.json</code> entries found yet in <code>{data().dataDir}</code>.
              </>
            }
          />
        }
      >
        <div class={styles.loopList}>
          <For each={sortedLoops()}>
            {(entry) => (
              <Plate>
                <header class={styles.loopHead}>
                  <div class={styles.loopId}>
                    <Badge tone="accent">Loop {entry.loop}</Badge>
                    <Show when={entry.mode}>
                      {(m) => <Badge>{m() === 'bayesian-streaming' ? 'Live Search' : m()}</Badge>}
                    </Show>
                    <h2>{entry.name}</h2>
                  </div>
                  <div class={`${styles.loopMeta} mono`}>
                    <span>{entry.totalConfigs.toLocaleString()} rulesets</span>
                    <span>·</span>
                    <span>{entry.cumulativeGames.toLocaleString()} total games</span>
                    <span>·</span>
                    <span>{entry.completedAt.slice(0, 10)}</span>
                  </div>
                </header>

                <Show
                  when={
                    entry.paretoHypervolume !== undefined ||
                    entry.topJoint5 !== undefined ||
                    entry.promotedCount !== undefined
                  }
                >
                  <div class={`${styles.bayesStrip} mono`}>
                    <Show when={entry.paretoHypervolume !== undefined}>
                      <span>
                        Coverage <strong>{entry.paretoHypervolume!.toFixed(1)}</strong>
                      </span>
                    </Show>
                    <Show when={entry.topEb5 !== undefined}>
                      <span>
                        Best AI (2–6P) <strong>{entry.topEb5!.toFixed(2)}</strong>
                      </span>
                    </Show>
                    <Show when={entry.topJoint5 !== undefined}>
                      <span>
                        Best Combined <strong>{entry.topJoint5!.toFixed(2)}</strong>
                        <Show when={entry.topJoint5Ci90}>
                          {(ci) => (
                            <>
                              {' '}
                              [{ci()[0].toFixed(1)}–{ci()[1].toFixed(1)}]
                            </>
                          )}
                        </Show>
                      </span>
                    </Show>
                    <Show when={entry.configsEvaluated !== undefined}>
                      <span>
                        Tested <strong>{entry.configsEvaluated}</strong>
                        {entry.activeGridSize ? `/${entry.activeGridSize}` : ''}
                      </span>
                    </Show>
                    <Show
                      when={entry.promotedCount !== undefined || entry.prunedCount !== undefined}
                    >
                      <span>
                        Contenders <strong>{entry.promotedCount ?? 0}</strong> · Ruled out{' '}
                        <strong>{entry.prunedCount ?? 0}</strong>
                      </span>
                    </Show>
                    <Show when={entry.acquisitionStrategy}>
                      {(strat) => <span>{strat()}</span>}
                    </Show>
                  </div>
                </Show>

                <div class={styles.loopBody}>
                  <p class="prose">{entry.summary}</p>

                  <div class={styles.loopCols}>
                    <section class={styles.colBox}>
                      <span class="eyebrow">Key Discoveries ({entry.keyDiscoveries.length})</span>
                      <ul>
                        <For each={entry.keyDiscoveries}>{(item) => <li>{item}</li>}</For>
                      </ul>
                    </section>

                    <section class={`${styles.colBox} ${styles.colNext}`}>
                      <span class="eyebrow">
                        Next Opportunities ({entry.nextOpportunities.length})
                      </span>
                      <ul>
                        <For each={entry.nextOpportunities}>{(item) => <li>{item}</li>}</For>
                      </ul>
                    </section>
                  </div>
                </div>

                <Show when={entry.datasetFile || entry.bestConfigKey}>
                  <footer class={styles.loopFoot}>
                    <span class="mono">
                      {entry.datasetFile ? `Dataset: ${entry.datasetFile}` : ''}
                    </span>
                    <div class={styles.footLinks}>
                      <Show when={entry.bestConfigKey}>
                        {(bk) => (
                          <LinkButton
                            href={paths.rules.tuner({
                              key: bk(),
                              epoch: entry.epoch === 'v9-bayesian' ? 'v9' : 'v7',
                            })}
                            variant="primary"
                          >
                            Inspect Best Ruleset
                          </LinkButton>
                        )}
                      </Show>
                      <LinkButton
                        href={paths.rules.tuner({
                          epoch: entry.epoch === 'v9-bayesian' ? 'v9' : 'v7',
                        })}
                      >
                        Open in Rule Tuner
                      </LinkButton>
                    </div>
                  </footer>
                </Show>
              </Plate>
            )}
          </For>
        </div>
      </Show>

      <Plate>
        <PlateHeader title="Live Data Files" caption={data().dataDir} />
        <TableScroll>
          <DataTable>
            <thead>
              <tr>
                <th>File</th>
                <th>Title</th>
                <th>Owner</th>
                <th class="num">Size</th>
                <th class="num">Updated (UTC)</th>
              </tr>
            </thead>
            <tbody>
              <For each={data().datasets}>
                {(d) => (
                  <tr>
                    <td class="mono">{d.file}</td>
                    <td>{d.title}</td>
                    <td class="mono">{d.owner ?? 'peer'}</td>
                    <td class="num">{d.sizeLabel}</td>
                    <td class="num">
                      {d.mtimeIso ? d.mtimeIso.replace('T', ' ').slice(0, 19) : '—'}
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Plate>
    </PageShell>
  );
}
