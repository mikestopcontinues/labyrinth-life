import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './PageShell.module.css';

export interface PageShellProps {
  class?: string;
  children: JSX.Element;
}

export function PageShell(props: PageShellProps) {
  return <div class={cx(styles.shell, props.class)}>{props.children}</div>;
}

export interface PageHeaderProps {
  title: JSX.Element;
  subtitle?: JSX.Element;
  actions?: JSX.Element;
  class?: string;
}

export function PageHeader(props: PageHeaderProps) {
  return (
    <header class={cx(styles.header, props.class)}>
      <div class={styles.titleBlock}>
        <h1 class={styles.title}>{props.title}</h1>
        <Show when={props.subtitle}>{(sub) => <p class={styles.subtitle}>{sub()}</p>}</Show>
      </div>
      <Show when={props.actions}>{(act) => <div class={styles.actions}>{act()}</div>}</Show>
    </header>
  );
}
