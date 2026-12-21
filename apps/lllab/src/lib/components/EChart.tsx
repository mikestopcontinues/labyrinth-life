import { createEffect, createSignal, untrack } from 'solid-js';
import type { ECharts, EChartsCoreOption, ECElementEvent } from 'echarts';
import styles from './EChart.module.css';

export interface EChartProps {
  option: EChartsCoreOption;
  height?: string;
  ariaLabel: string;
  onPointClick?: (params: ECElementEvent) => void;
  onPointHover?: (params: ECElementEvent) => void;
}

export function EChart(props: EChartProps) {
  const [host, setHost] = createSignal<HTMLDivElement | undefined>();
  const [chart, setChart] = createSignal<ECharts | null>(null);

  createEffect(
    () => host(),
    (el) => {
      if (!el || typeof window === 'undefined') return undefined;
      let disposed = false;
      let instance: ECharts | null = null;
      let ro: ResizeObserver | null = null;

      void import('echarts').then((echarts) => {
        if (disposed || !el.isConnected) return;
        instance = echarts.init(el, undefined, { renderer: 'canvas' });
        instance.on('click', (params: ECElementEvent) => {
          props.onPointClick?.(params);
        });
        instance.on('mouseover', (params: ECElementEvent) => {
          props.onPointHover?.(params);
        });
        const initialOpt = untrack(() => props.option);
        instance.setOption(initialOpt, { notMerge: true, lazyUpdate: false });
        setChart(instance);

        ro = new ResizeObserver(() => {
          instance?.resize();
        });
        ro.observe(el);
      });

      return () => {
        disposed = true;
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
      c.setOption(opt, { notMerge: true, lazyUpdate: false });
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
