<script lang="ts">
  import type { EChartsCoreOption } from 'echarts/core';
  import { escapeHtml } from '~/lib/domain/html';
  import { computeNumericFrontierViewport } from '~/lib/domain/landscapeMetrics';
  import type { DynamicBlock as DynamicBlockModel } from '~/lib/domain/schemas';
  import { DataTable, Plate, PlateHeader, TableScroll } from '~/ui';
  import styles from './DynamicBlock.module.css';
  import EChart from './EChart.svelte';

  interface Props {
    readonly block: DynamicBlockModel;
    readonly index: number;
  }

  let { block }: Props = $props();

  const barOption = $derived.by<EChartsCoreOption | null>(() => {
    if (block.type !== 'bar') return null;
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
        name: block.xLabel ?? '',
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
      },
      yAxis: {
        type: 'category',
        data: block.data.map((d) => d.label),
        axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
      },
      series: [
        {
          type: 'bar',
          data: block.data.map((d) => d.value),
          barMaxWidth: 18,
          itemStyle: { color: '#1b5e7a' },
        },
      ],
    };
  });

  const scatterOption = $derived.by<EChartsCoreOption | null>(() => {
    if (block.type !== 'scatter') return null;
    const highlighted = block.points.filter((pt) => pt.highlight);
    const vp =
      highlighted.length > 0 && block.points.length >= 8
        ? computeNumericFrontierViewport({
            anchors: highlighted,
            fallbackPoints: block.points,
          })
        : null;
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
          if (p === null || typeof p !== 'object') return '';
          const name = 'name' in p && typeof p.name === 'string' ? escapeHtml(p.name) : '';
          const vals = 'value' in p && Array.isArray(p.value) ? p.value : [];
          return `${name}<br/>x: ${escapeHtml(String(vals[0] ?? ''))} · y: ${escapeHtml(String(vals[1] ?? ''))}`;
        },
      },
      xAxis: {
        type: 'value',
        name: block.xLabel,
        nameLocation: 'middle',
        nameGap: 28,
        ...(vp ? { min: vp.xLo, max: vp.xHi, interval: vp.xStep } : {}),
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      yAxis: {
        type: 'value',
        name: block.yLabel,
        ...(vp ? { min: vp.yLo, max: vp.yHi, interval: vp.yStep } : {}),
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      series: [
        {
          type: 'scatter',
          clip: true,
          data: block.points.map((pt) => ({
            name: pt.label,
            value: [pt.x, pt.y],
            symbolSize: pt.highlight ? 11 : 7,
            itemStyle: { color: pt.highlight ? '#1b5e7a' : '#6b7370' },
          })),
        },
      ],
    };
  });
</script>

{#if block.type === 'prose'}
  <Plate class={styles.blockPad}>
    {#if block.title}
      <h2 class={styles.blkTitle}>{block.title}</h2>
    {/if}
    <p class={['prose', styles.blkBody]}>{block.body}</p>
  </Plate>
{:else if block.type === 'callout'}
  <Plate
    class={[
      styles.blockPad,
      block.tone === 'caution' && styles.isCaution,
      block.tone === 'finding' && styles.isFinding,
    ]
      .filter(Boolean)
      .join(' ')}
  >
    <span class="eyebrow">{block.tone ?? 'note'}</span>
    <h3 class={styles.blkTitle}>{block.title}</h3>
    <p class={['prose', styles.blkBody]}>{block.body}</p>
  </Plate>
{:else if block.type === 'facts'}
  <Plate class={styles.blockPad}>
    {#if block.title}
      <h2 class={styles.blkTitle}>{block.title}</h2>
    {/if}
    <dl class={styles.factsList}>
      {#each block.items as item (`${item.label}:${item.value}`)}
        <div class={styles.factRow}>
          <dt class="eyebrow">{item.label}</dt>
          <dd>
            <strong class="mono">{item.value}</strong>
            {#if item.note}
              <span class={styles.factNote}>{item.note}</span>
            {/if}
          </dd>
        </div>
      {/each}
    </dl>
  </Plate>
{:else if block.type === 'table'}
  <Plate>
    <PlateHeader title={block.title} />
    <TableScroll>
      <DataTable>
        <thead>
          <tr>
            {#each block.columns as col (col.key)}
              <th class={col.numeric ? 'num' : undefined}>{col.label}</th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each block.rows as row, rowIdx (rowIdx)}
            <tr>
              {#each block.columns as col (col.key)}
                <td class={col.numeric ? 'num' : undefined}>{String(row[col.key] ?? '—')}</td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </DataTable>
    </TableScroll>
  </Plate>
{:else if block.type === 'bar' && barOption}
  <Plate>
    <PlateHeader title={block.title} />
    <div class={styles.chartPad}>
      <EChart option={barOption} height="320px" ariaLabel={block.title} />
    </div>
  </Plate>
{:else if block.type === 'scatter' && scatterOption}
  <Plate>
    <PlateHeader title={block.title} />
    <div class={styles.chartPad}>
      <EChart option={scatterOption} height="340px" ariaLabel={block.title} />
    </div>
  </Plate>
{/if}
