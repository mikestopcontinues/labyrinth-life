import { createEffect, createSignal } from 'solid-js';
import type * as EChartsCore from 'echarts/core';
import type { ECElementEvent, EChartsCoreOption, EChartsType } from 'echarts/core';
import styles from './EChart.module.css';

export interface EChartProps {
  option: EChartsCoreOption;
  height?: string;
  ariaLabel: string;
  onPointClick?: (params: ECElementEvent) => void;
  onPointHover?: (params: ECElementEvent) => void;
}

type EChartsCoreModule = typeof EChartsCore;

let echartsCorePromise: Promise<EChartsCoreModule> | null = null;

function loadEChartsCore(): Promise<EChartsCoreModule> {
  if (!echartsCorePromise) {
    echartsCorePromise = import('~/lib/client/echartsCore')
      .then((m) => m.echarts)
      .catch((err: unknown) => {
        echartsCorePromise = null;
        throw err;
      });
  }
  return echartsCorePromise;
}

export function EChart(props: EChartProps) {
  const [host, setHost] = createSignal<HTMLDivElement | undefined>();
  const [chart, setChart] = createSignal<EChartsType | null>(null);

  createEffect(
    () => host(),
    (el) => {
      if (!el || typeof window === 'undefined') return undefined;
      let disposed = false;
      let instance: EChartsType | null = null;
      let ro: ResizeObserver | null = null;
      let rafId = 0;

      void loadEChartsCore()
        .then((echarts) => {
          if (disposed || !el.isConnected) return;
          instance = echarts.init(el, undefined, { renderer: 'canvas' });
          instance.on('click', (params: ECElementEvent) => {
            props.onPointClick?.(params);
          });
          instance.on('mouseover', (params: ECElementEvent) => {
            props.onPointHover?.(params);
          });
          // Setting the chart signal triggers the option effect below exactly once for initial render.
          setChart(instance);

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
          // Swallow chunk-load failures so transient offline/HMR errors never emit unhandled rejections.
        });

      return () => {
        disposed = true;
        if (rafId) cancelAnimationFrame(rafId);
        ro?.disconnect();
        instance?.dispose();
        setChart(null);
      };
    },
  );

  createEffect(
    () => ({ c: chart(), opt: props.option }),
    ({ c, opt }) => {
      if (!c) return;
      // Replace series cleanly without synchronously tearing down axes/grid/tooltip state on every update.
      c.setOption(opt, { replaceMerge: ['series'], lazyUpdate: true });
    },
  );

  return (
    <div
      ref={setHost}
      class={styles.host}
      style={{ height: props.height ?? '420px' }}
      role="img"
      aria-label={props.ariaLabel}
    />
  );
}
