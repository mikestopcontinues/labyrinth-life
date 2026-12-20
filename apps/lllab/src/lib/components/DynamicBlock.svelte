<script lang="ts">
  import type { EChartsCoreOption } from 'echarts';
  import EChart from './EChart.svelte';
  import type { DynamicBlock } from '$lib/domain/schemas';

  interface Props {
    block: DynamicBlock;
    index: number;
  }

  let { block, index }: Props = $props();

  const figLabel = $derived(`#${String(index + 1).padStart(2, '0')}`);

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
        name: block.xLabel,
        nameLocation: 'middle',
        nameGap: 28,
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      yAxis: {
        type: 'value',
        name: block.yLabel,
        splitLine: { lineStyle: { color: '#ecefed' } },
      },
      series: [
        {
          type: 'scatter',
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
  <section class="plate block-pad">
    {#if block.title}
      <h2 class="blk-title">{block.title}</h2>
    {/if}
    <p class="prose blk-body">{block.body}</p>
  </section>
{:else if block.type === 'callout'}
  <aside class="plate block-pad" class:is-caution={block.tone === 'caution'} class:is-finding={block.tone === 'finding'}>
    <span class="eyebrow">{block.tone ?? 'note'}</span>
    <h3 class="blk-title">{block.title}</h3>
    <p class="prose blk-body">{block.body}</p>
  </aside>
{:else if block.type === 'facts'}
  <section class="plate block-pad">
    {#if block.title}
      <h2 class="blk-title">{block.title}</h2>
    {/if}
    <dl class="facts-list">
      {#each block.items as item (item.label)}
        <div class="fact-row">
          <dt class="eyebrow">{item.label}</dt>
          <dd>
            <strong class="mono">{item.value}</strong>
            {#if item.note}
              <span class="fact-note">{item.note}</span>
            {/if}
          </dd>
        </div>
      {/each}
    </dl>
  </section>
{:else if block.type === 'table'}
  <section class="plate">
    <div class="blk-head">
      <h2 class="blk-title"><span class="mono blk-num">{figLabel}</span><span class="blk-sep">·</span>{block.title}</h2>
      {#if block.caption}<p class="blk-cap mono">{block.caption}</p>{/if}
    </div>
    <div class="tbl-scroll">
      <table class="ledger">
        <thead>
          <tr>
            {#each block.columns as col (col.key)}
              <th class:num={col.numeric}>{col.label}</th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each block.rows as row, ri (ri)}
            <tr>
              {#each block.columns as col (col.key)}
                <td class:num={col.numeric}>{String(row[col.key] ?? '—')}</td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>
{:else if block.type === 'bar' && barOption}
  <section class="plate">
    <div class="blk-head">
      <h2 class="blk-title"><span class="mono blk-num">{figLabel}</span><span class="blk-sep">·</span>{block.title}</h2>
      {#if block.caption}<p class="blk-cap mono">{block.caption}</p>{/if}
    </div>
    <div class="chart-pad">
      <EChart option={barOption} height="320px" ariaLabel={block.title} />
    </div>
  </section>
{:else if block.type === 'scatter' && scatterOption}
  <section class="plate">
    <div class="blk-head">
      <h2 class="blk-title"><span class="mono blk-num">{figLabel}</span><span class="blk-sep">·</span>{block.title}</h2>
      {#if block.caption}<p class="blk-cap mono">{block.caption}</p>{/if}
    </div>
    <div class="chart-pad">
      <EChart option={scatterOption} height="340px" ariaLabel={block.title} />
    </div>
  </section>
{/if}

<style>
  .block-pad {
    padding: 16px 18px;
    display: grid;
    gap: 8px;
  }

  .blk-head {
    padding: 14px 16px 10px;
    border-bottom: 1px solid var(--border-subtle);
    display: grid;
    gap: 3px;
  }

  .blk-title {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.015em;
  }

  .blk-num {
    font-size: 12.5px;
    color: var(--ink-muted);
  }

  .blk-sep {
    margin: 0 7px;
    color: var(--border-strong);
    font-weight: 400;
  }

  .blk-body {
    font-size: 13.5px;
    line-height: 1.55;
  }

  .blk-cap {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .is-caution {
    background: var(--accent-caution-soft);
    border-color: var(--accent-caution);
  }

  .is-finding {
    background: var(--accent-select-soft);
    border-color: var(--accent-select);
  }

  .facts-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px 20px;
  }

  .fact-row {
    display: grid;
    gap: 2px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .fact-row strong {
    font-size: 16px;
  }

  .fact-note {
    display: block;
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .tbl-scroll {
    overflow-x: auto;
  }

  .chart-pad {
    padding: 8px 12px;
  }
</style>
