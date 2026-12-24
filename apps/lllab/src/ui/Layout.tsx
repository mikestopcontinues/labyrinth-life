import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Layout.module.css';

export interface GridProps {
  columns?: 2 | 3 | 4;
  gap?: 'sm' | 'md' | 'lg';
  align?: 'stretch' | 'start';
  class?: string;
  children: JSX.Element;
}

const GRID_GAP_CLASS: Record<'sm' | 'md' | 'lg', string | undefined> = {
  sm: styles.gridGapSm,
  md: undefined,
  lg: styles.gridGapLg,
};

const GRID_COLS_CLASS: Record<2 | 3 | 4, string | undefined> = {
  2: styles.cols2,
  3: styles.cols3,
  4: styles.cols4,
};

const STACK_GAP_CLASS: Record<'xs' | 'sm' | 'md' | 'lg', string | undefined> = {
  xs: styles.stackXs,
  sm: styles.stackSm,
  md: styles.stackMd,
  lg: styles.stackLg,
};

const CLUSTER_GAP_CLASS: Record<'xs' | 'sm' | 'md', string | undefined> = {
  xs: styles.clusterXs,
  sm: undefined,
  md: styles.clusterMd,
};

const CLUSTER_JUSTIFY_CLASS: Record<'start' | 'between' | 'end', string | undefined> = {
  start: undefined,
  between: styles.justifyBetween,
  end: styles.justifyEnd,
};

export function Grid(props: GridProps) {
  return (
    <div
      class={cx(
        styles.grid,
        GRID_GAP_CLASS[props.gap ?? 'md'],
        GRID_COLS_CLASS[props.columns ?? 2],
        props.align === 'start' && styles.alignStart,
        props.class,
      )}
    >
      {props.children}
    </div>
  );
}

export interface StackProps {
  gap?: 'xs' | 'sm' | 'md' | 'lg';
  class?: string;
  children: JSX.Element;
}

export function Stack(props: StackProps) {
  return (
    <div class={cx(styles.stack, props.gap && STACK_GAP_CLASS[props.gap], props.class)}>
      {props.children}
    </div>
  );
}

export interface ClusterProps {
  gap?: 'xs' | 'sm' | 'md';
  justify?: 'start' | 'between' | 'end';
  class?: string;
  children: JSX.Element;
}

export function Cluster(props: ClusterProps) {
  return (
    <div
      class={cx(
        styles.cluster,
        CLUSTER_GAP_CLASS[props.gap ?? 'sm'],
        CLUSTER_JUSTIFY_CLASS[props.justify ?? 'start'],
        props.class,
      )}
    >
      {props.children}
    </div>
  );
}
