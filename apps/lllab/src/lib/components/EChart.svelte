<script lang="ts">
  import { untrack } from 'svelte';
  import * as echarts from 'echarts';
  import type { ECharts, EChartsCoreOption, ECElementEvent } from 'echarts';

  interface Props {
    option: EChartsCoreOption;
    height?: string;
    ariaLabel: string;
    onPointClick?: (params: ECElementEvent) => void;
    onPointHover?: (params: ECElementEvent) => void;
  }

  let { option, height = '420px', ariaLabel, onPointClick, onPointHover }: Props = $props();

  let container: HTMLDivElement | undefined = $state();
  let instance: ECharts | null = null;

  $effect(() => {
    const el = container;
    if (!el) return;

    const chart = echarts.init(el, undefined, { renderer: 'canvas' });
    instance = chart;

    chart.on('click', (params: ECElementEvent) => {
      onPointClick?.(params);
    });
    chart.on('mouseover', (params: ECElementEvent) => {
      onPointHover?.(params);
    });

    const initialOpt = untrack(() => option);
    chart.setOption(initialOpt, { notMerge: true, lazyUpdate: false });

    const ro = new ResizeObserver(() => {
      chart.resize();
    });
    ro.observe(el);

    return () => {
      ro.disconnect();
      chart.dispose();
      instance = null;
    };
  });

  $effect(() => {
    const nextOption = option;
    if (!instance) return;
    instance.setOption(nextOption, { notMerge: true, lazyUpdate: false });
  });
</script>

<div
  bind:this={container}
  class="echart-host"
  style:height={height}
  role="img"
  aria-label={ariaLabel}
></div>

<style>
  .echart-host {
    width: 100%;
    min-height: 180px;
  }
</style>
