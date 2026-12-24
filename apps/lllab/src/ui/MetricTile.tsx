import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './MetricTile.module.css';

export interface MetricGridProps {
  columns?: 2 | 3 | 4 | 'auto';
  gap?: 'sm' | 'md';
  class?: string;
  children: JSX.Element;
}

export function MetricGrid(props: MetricGridProps) {
  const cols = () => props.columns ?? 'auto';
  return (
    <div
      class={cx(
        styles.grid,
        props.gap === 'sm' && styles.gapSm,
        cols() === 2 && styles.cols2,
        cols() === 3 && styles.cols3,
        cols() === 4 && styles.cols4,
        cols() === 'auto' && styles.colsAuto,
        props.class,
      )}
    >
      {props.children}
    </div>
  );
}

export type MetricTileTone = 'default' | 'accent' | 'caution' | 'danger';

export interface MetricTileProps {
  label: string;
  value: JSX.Element;
  note?: JSX.Element;
  tone?: MetricTileTone;
  title?: string;
  class?: string;
}

export function MetricTile(props: MetricTileProps) {
  return (
    <div
      title={props.title}
      class={cx(
        styles.tile,
        props.tone === 'accent' && styles.tileAccent,
        props.tone === 'caution' && styles.tileCaution,
        props.tone === 'danger' && styles.tileDanger,
        props.class,
      )}
    >
      <span class={styles.label}>{props.label}</span>
      <strong class={styles.value}>{props.value}</strong>
      <Show when={props.note}>{(n) => <span class={styles.note}>{n()}</span>}</Show>
    </div>
  );
}
