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

const GRID_COLS_CLASS: Record<2 | 3 | 4 | 'auto', string | undefined> = {
  2: styles.cols2,
  3: styles.cols3,
  4: styles.cols4,
  auto: styles.colsAuto,
};

const TILE_TONE_CLASS: Record<MetricTileTone, string | undefined> = {
  default: undefined,
  accent: styles.tileAccent,
  caution: styles.tileCaution,
  danger: styles.tileDanger,
};

export function MetricGrid(props: MetricGridProps) {
  return (
    <div
      class={cx(
        styles.grid,
        props.gap === 'sm' && styles.gapSm,
        GRID_COLS_CLASS[props.columns ?? 'auto'],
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
      class={cx(styles.tile, TILE_TONE_CLASS[props.tone ?? 'default'], props.class)}
    >
      <span class={styles.label}>{props.label}</span>
      <strong class={styles.value}>{props.value}</strong>
      <Show when={props.note}>{(n) => <span class={styles.note}>{n()}</span>}</Show>
    </div>
  );
}
