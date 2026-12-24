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

export function Grid(props: GridProps) {
  const cols = () => props.columns ?? 2;
  return (
    <div
      class={cx(
        styles.grid,
        props.gap === 'sm' && styles.gridGapSm,
        props.gap === 'lg' && styles.gridGapLg,
        cols() === 2 && styles.cols2,
        cols() === 3 && styles.cols3,
        cols() === 4 && styles.cols4,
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
    <div
      class={cx(
        styles.stack,
        props.gap === 'xs' && styles.stackXs,
        props.gap === 'sm' && styles.stackSm,
        props.gap === 'md' && styles.stackMd,
        props.gap === 'lg' && styles.stackLg,
        props.class,
      )}
    >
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
        props.gap === 'xs' && styles.clusterXs,
        props.gap === 'md' && styles.clusterMd,
        props.justify === 'between' && styles.justifyBetween,
        props.justify === 'end' && styles.justifyEnd,
        props.class,
      )}
    >
      {props.children}
    </div>
  );
}
