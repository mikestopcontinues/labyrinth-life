import { createMemo, For, Match, Show, Switch } from 'solid-js';
import { cx } from '$lib/client/cx';
import type { EChartsCoreOption } from 'echarts';
import type { DynamicBlock as DynamicBlockModel } from '$lib/domain/schemas';
import { EChart } from './EChart';
import styles from './DynamicBlock.module.css';

export interface DynamicBlockProps {
  block: DynamicBlockModel;
  index: number;
}

export function DynamicBlock(props: DynamicBlockProps) {
  const figLabel = createMemo(() => `#${String(props.index + 1).padStart(2, '0')}`);

  const barOption = createMemo<EChartsCoreOption | null>(() => {
    const b = props.block;
    if (b.type !== 'bar') return null;
    return {
      animation: false,
      grid: { left: 140, right: 24, top: 18, bottom: 32 },
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'shadow' },
        backgroundColor: '#fff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
      },
      xAxis: {
        type: 'value',
        name: b.xLabel ?? '',
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
      },
      yAxis: {
        type: 'category',
        data: b.data.map((d) => d.label),
        axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
      },
      series: [
        {
          type: 'bar',
          data: b.data.map((d) => d.value),
          barMaxWidth: 18,
          itemStyle: { color: '#1b5e7a' },
        },
      ],
    };
  });

  const scatterOption = createMemo<EChartsCoreOption | null>(() => {
    const b = props.block;
    if (b.type !== 'scatter') return null;
    return {
      animation: false,
      grid: { left: 54, right: 24, top: 18, bottom: 44 },
      tooltip: {
        trigger: 'item',
        backgroundColor: '#fff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
        formatter: (p: unknown) => {
          const item = p as { name?: string; value?: [number, number] };
          return `${item.name ?? ''}<br/>x: ${item.value?.[0]} · y: ${item.value?.[1]}`;
        },
      },
      xAxis: {
        type: 'value',
        name: b.xLabel,
        nameLocation: 'middle',
        nameGap: 28,
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      yAxis: {
        type: 'value',
        name: b.yLabel,
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      series: [
        {
          type: 'scatter',
          data: b.points.map((pt) => ({
            name: pt.label,
            value: [pt.x, pt.y],
            symbolSize: pt.highlight ? 11 : 7,
            itemStyle: { color: pt.highlight ? '#1b5e7a' : '#6b7370' },
          })),
        },
      ],
    };
  });

  return (
    <Switch>
      <Match when={props.block.type === 'prose' ? props.block : false}>
        {(b) => (
          <section class={`plate ${styles.blockPad}`}>
            <Show when={b().title}>{(t) => <h2 class={styles.blkTitle}>{t()}</h2>}</Show>
            <p class={`prose ${styles.blkBody}`}>{b().body}</p>
          </section>
        )}
      </Match>
      <Match when={props.block.type === 'callout' ? props.block : false}>
        {(b) => (
          <aside
            class={cx(
              'plate',
              styles.blockPad,
              b().tone === 'caution' && styles.isCaution,
              b().tone === 'finding' && styles.isFinding,
            )}
          >
            <span class="eyebrow">{b().tone ?? 'note'}</span>
            <h3 class={styles.blkTitle}>{b().title}</h3>
            <p class={`prose ${styles.blkBody}`}>{b().body}</p>
          </aside>
        )}
      </Match>
      <Match when={props.block.type === 'facts' ? props.block : false}>
        {(b) => (
          <section class={`plate ${styles.blockPad}`}>
            <Show when={b().title}>{(t) => <h2 class={styles.blkTitle}>{t()}</h2>}</Show>
            <dl class={styles.factsList}>
              <For each={b().items}>
                {(item) => (
                  <div class={styles.factRow}>
                    <dt class="eyebrow">{item.label}</dt>
                    <dd>
                      <strong class="mono">{item.value}</strong>
                      <Show when={item.note}>
                        {(n) => <span class={styles.factNote}>{n()}</span>}
                      </Show>
                    </dd>
                  </div>
                )}
              </For>
            </dl>
          </section>
        )}
      </Match>
      <Match when={props.block.type === 'table' ? props.block : false}>
        {(b) => (
          <section class="plate">
            <div class={styles.blkHead}>
              <h2 class={styles.blkTitle}>
                <span class={`mono ${styles.blkNum}`}>{figLabel()}</span>
                <span class={styles.blkSep}>·</span>
                {b().title}
              </h2>
              <Show when={b().caption}>
                {(c) => <p class={`${styles.blkCap} mono`}>{c()}</p>}
              </Show>
            </div>
            <div class={styles.tblScroll}>
              <table class="ledger">
                <thead>
                  <tr>
                    <For each={b().columns}>
                      {(col) => <th class={cx(col.numeric && 'num')}>{col.label}</th>}
                    </For>
                  </tr>
                </thead>
                <tbody>
                  <For each={b().rows}>
                    {(row) => (
                      <tr>
                        <For each={b().columns}>
                          {(col) => (
                            <td class={cx(col.numeric && 'num')}>
                              {String(row[col.key] ?? '—')}
                            </td>
                          )}
                        </For>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>
        )}
      </Match>
      <Match when={props.block.type === 'bar' && barOption() ? props.block : false}>
        {(b) => (
          <section class="plate">
            <div class={styles.blkHead}>
              <h2 class={styles.blkTitle}>
                <span class={`mono ${styles.blkNum}`}>{figLabel()}</span>
                <span class={styles.blkSep}>·</span>
                {b().title}
              </h2>
              <Show when={b().caption}>
                {(c) => <p class={`${styles.blkCap} mono`}>{c()}</p>}
              </Show>
            </div>
            <div class={styles.chartPad}>
              <EChart option={barOption()!} height="320px" ariaLabel={b().title} />
            </div>
          </section>
        )}
      </Match>
      <Match when={props.block.type === 'scatter' && scatterOption() ? props.block : false}>
        {(b) => (
          <section class="plate">
            <div class={styles.blkHead}>
              <h2 class={styles.blkTitle}>
                <span class={`mono ${styles.blkNum}`}>{figLabel()}</span>
                <span class={styles.blkSep}>·</span>
                {b().title}
              </h2>
              <Show when={b().caption}>
                {(c) => <p class={`${styles.blkCap} mono`}>{c()}</p>}
              </Show>
            </div>
            <div class={styles.chartPad}>
              <EChart option={scatterOption()!} height="340px" ariaLabel={b().title} />
            </div>
          </section>
        )}
      </Match>
    </Switch>
  );
}
