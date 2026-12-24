import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './DefinitionGrid.module.css';

export interface DefinitionGridProps {
  columns?: 2 | 3 | 4;
  class?: string;
  children: JSX.Element;
}

const DEF_COLS_CLASS: Record<2 | 3 | 4, string | undefined> = {
  2: styles.cols2,
  3: styles.cols3,
  4: styles.cols4,
};

export function DefinitionGrid(props: DefinitionGridProps) {
  return (
    <dl class={cx(styles.grid, DEF_COLS_CLASS[props.columns ?? 2], props.class)}>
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
