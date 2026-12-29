import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './DataTable.module.css';

interface TableScrollProps {
  class?: string;
  children: JSX.Element;
}

export function TableScroll(props: TableScrollProps) {
  return <div class={cx(styles.scroll, props.class)}>{props.children}</div>;
}

interface DataTableProps {
  interactive?: boolean;
  class?: string;
  children: JSX.Element;
}

export function DataTable(props: DataTableProps) {
  return (
    <table class={cx(styles.table, props.interactive && styles.interactive, props.class)}>
      {props.children}
    </table>
  );
}
