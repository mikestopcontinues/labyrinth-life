import type { EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { getLoopsQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { paths } from '../router';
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
          name: 'Pareto HV',
          splitLine: { lineStyle: { color: '#ecefed' } },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#1b5e7a' },
        },
        {
          type: 'value',
          name: 'Top Joint5',
          splitLine: { show: false },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#8a4f1f' },
        },
      ],
      series: [
        {
          name: 'Pareto Hypervolume',
          type: 'line',
          yAxisIndex: 0,
          data: history.map((pt) => Number(pt.paretoHypervolume.toFixed(2))),
          symbolSize: 5,
          lineStyle: { color: '#1b5e7a', width: 2 },
          itemStyle: { color: '#1b5e7a' },
        },
        {
          name: 'Top Joint5',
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
    <div class={styles.loopsPage}>
      <header class={styles.pageHead}>
        <h1 class={styles.pageTitle}>Discovery Loops</h1>
      </header>

      <Show when={activeConvergenceLoop() && convergenceOption()}>
        <section class="plate">
          <PlateHeader
            number="#01"
            title={`Loop ${activeConvergenceLoop()!.loop} Bayesian Convergence — Hypervolume & Top Joint5`}
            caption={`${activeConvergenceLoop()!.convergenceHistory!.length} iterations · ${activeConvergenceLoop()!.acquisitionStrategy ?? 'rate-shrunk MC Pareto-LUCB'}`}
          />
          <div class={styles.chartPad}>
            <EChart
              option={convergenceOption()!}
              height="260px"
              ariaLabel="Bayesian optimization convergence chart showing Pareto hypervolume and top Joint5 over iterations"
            />
          </div>
        </section>
      </Show>

      <Show
        when={data().loops && sortedLoops().length > 0}
        fallback={
          <section class={`plate ${styles.emptyBox}`}>
            <span class="eyebrow">Waiting for Loop 0</span>
            <p class="prose-muted">
              No <code>loops.json</code> entries found yet in <code>{data().dataDir}</code>.
            </p>
          </section>
        }
      >
        <div class={styles.loopList}>
          <For each={sortedLoops()}>
            {(entry) => (
              <article class="plate">
                <header class={styles.loopHead}>
                  <div class={styles.loopId}>
                    <span class="mark-tag mark-tag-select">Loop {entry.loop}</span>
                    <Show when={entry.mode}>{(m) => <span class="mark-tag">{m()}</span>}</Show>
                    <h2>{entry.name}</h2>
                  </div>
                  <div class={`${styles.loopMeta} mono`}>
                    <span>{entry.totalConfigs.toLocaleString()} configs</span>
                    <span>·</span>
                    <span>{entry.cumulativeGames.toLocaleString()} cumulative games</span>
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
                        HV <strong>{entry.paretoHypervolume!.toFixed(1)}</strong>
                      </span>
                    </Show>
                    <Show when={entry.topEb5 !== undefined}>
                      <span>
                        Top EB5 <strong>{entry.topEb5!.toFixed(2)}</strong>
                      </span>
                    </Show>
                    <Show when={entry.topJoint5 !== undefined}>
                      <span>
                        Top Joint5 <strong>{entry.topJoint5!.toFixed(2)}</strong>
                        <Show when={entry.topJoint5Ci90}>
                          {(ci) => ` [${ci()[0].toFixed(1)}–${ci()[1].toFixed(1)}]`}
                        </Show>
                      </span>
                    </Show>
                    <Show when={entry.configsEvaluated !== undefined}>
                      <span>
                        Measured <strong>{entry.configsEvaluated}</strong>
                        {entry.activeGridSize ? `/${entry.activeGridSize}` : ''}
                      </span>
                    </Show>
                    <Show
                      when={entry.promotedCount !== undefined || entry.prunedCount !== undefined}
                    >
                      <span>
                        Frontier <strong>{entry.promotedCount ?? 0}</strong> · Pruned{' '}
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
                          <a
                            href={paths.tuner({
                              key: bk(),
                              epoch: entry.epoch === 'v9-bayesian' ? 'v9' : undefined,
                            })}
                            class="btn btn-active"
                          >
                            Inspect Best Config
                          </a>
                        )}
                      </Show>
                      <a
                        href={paths.tuner({
                          epoch: entry.epoch === 'v9-bayesian' ? 'v9' : undefined,
                        })}
                        class="btn"
                      >
                        Inspect in Tuner
                      </a>
                    </div>
                  </footer>
                </Show>
              </article>
            )}
          </For>
        </div>
      </Show>

      <section class="plate">
        <PlateHeader title="Files currently served from lllab-data/" caption={data().dataDir} />
        <div class={styles.tblScroll}>
          <table class="ledger">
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
          </table>
        </div>
      </section>
    </div>
  );
}
