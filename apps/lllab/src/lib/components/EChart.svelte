<script lang="ts">
  import { untrack } from 'svelte';
  import type * as EChartsCore from 'echarts/core';
  import type { ECElementEvent, EChartsCoreOption, EChartsType } from 'echarts/core';
  import styles from './EChart.module.css';

  interface Props {
    readonly option: EChartsCoreOption;
    readonly height?: string;
    readonly ariaLabel: string;
    readonly onPointClick?: (params: ECElementEvent) => void;
    readonly onPointHover?: (params: ECElementEvent) => void;
  }

  let { option, height = '420px', ariaLabel, onPointClick, onPointHover }: Props = $props();

  type EChartsCoreModule = typeof EChartsCore;

  let chartInstance = $state.raw<EChartsType | null>(null);

  function loadEChartsCore(): Promise<EChartsCoreModule> {
    return import('~/lib/client/echartsCore').then((m) => m.echarts);
  }

  function attachChart(el: HTMLDivElement): () => void {
    return untrack(() => {
      if (typeof window === 'undefined') return () => {};
      let disposed = false;
      let instance: EChartsType | null = null;
      let ro: ResizeObserver | null = null;
      let rafId = 0;

      void loadEChartsCore()
        .then((echarts) => {
          if (disposed || !el.isConnected) return;
          instance = echarts.init(el, undefined, { renderer: 'canvas' });
          instance.on('click', (params: ECElementEvent) => {
            onPointClick?.(params);
          });
          instance.on('mouseover', (params: ECElementEvent) => {
            onPointHover?.(params);
          });
          chartInstance = instance;

          ro = new ResizeObserver(() => {
            if (rafId) cancelAnimationFrame(rafId);
            rafId = requestAnimationFrame(() => {
              rafId = 0;
              if (!disposed) instance?.resize();
            });
          });
          ro.observe(el);
        })
        .catch(() => {
          // Swallow chunk-load failures so transient offline/HMR errors never reject unhandled.
        });

      return () => {
        disposed = true;
        if (rafId) cancelAnimationFrame(rafId);
        ro?.disconnect();
        instance?.dispose();
        chartInstance = null;
      };
    });
  }

  $effect(() => {
    const chart = chartInstance;
    const nextOption = option;
    if (!chart) return;
    chart.setOption(nextOption, { notMerge: true });
  });
</script>

<div {@attach attachChart} class={styles.host} style:height role="img" aria-label={ariaLabel}></div>
