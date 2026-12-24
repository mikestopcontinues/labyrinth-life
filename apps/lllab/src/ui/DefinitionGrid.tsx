import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './DefinitionGrid.module.css';

export interface DefinitionGridProps {
  columns?: 2 | 3 | 4;
  class?: string;
  children: JSX.Element;
}

export function DefinitionGrid(props: DefinitionGridProps) {
  const cols = () => props.columns ?? 2;
  return (
    <dl
      class={cx(
        styles.grid,
        cols() === 2 && styles.cols2,
        cols() === 3 && styles.cols3,
        cols() === 4 && styles.cols4,
        props.class,
      )}
    >
      {props.children}
    </dl>
  );
}

export interface DefinitionItemProps {
  label: string;
  class?: string;
  children: JSX.Element;
}

export function DefinitionItem(props: DefinitionItemProps) {
  return (
    <div class={cx(styles.item, props.class)}>
      <dt class={styles.term}>{props.label}</dt>
      <dd class={styles.desc}>{props.children}</dd>
    </div>
  );
}
